import { randomUUID } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';
import { parseArgs } from 'node:util';
import { DOMParser } from 'linkedom';
import remarkGfm from 'remark-gfm';
import remarkParse from 'remark-parse';
import { unified } from 'unified';
import { visit } from 'unist-util-visit';
import { base, markdownPath, pageUrl, site, slugs } from '../site.config.mjs';

const markdown = unified().use(remarkParse).use(remarkGfm);
const noindex = /\b(?:noindex|none)\b/i;
const requestTimeout = 12_000;

function check(condition, message) {
  if (!condition) throw new Error(message);
}

function options() {
  const { values } = parseArgs({
    options: {
      url: { type: 'string', default: pageUrl().href },
      attempts: { type: 'string', default: '4' },
    },
  });
  const deployment = new URL(values.url);
  check(
    ['http:', 'https:'].includes(deployment.protocol) &&
      deployment.pathname.replace(/\/$/, '') === base &&
      !deployment.search && !deployment.hash && !deployment.username && !deployment.password,
    'Expected an HTTP(S) deployment URL with the configured project path ' + base,
  );
  check(/^[1-6]$/.test(values.attempts), '--attempts must be an integer from 1 to 6');
  return { origin: deployment.origin, attempts: Number(values.attempts) };
}

async function get(url, status = 200) {
  const response = await fetch(url, { redirect: 'manual', signal: AbortSignal.timeout(requestTimeout) });
  if (response.status !== status) {
    await response.body?.cancel();
    const location = response.headers.get('location');
    throw new Error(`Expected HTTP ${status} at ${url.href}, received ${response.status}${location ? ' redirecting to ' + location : ''}`);
  }
  return response;
}

async function checkDoc(slug, origin) {
  const canonical = pageUrl(slug);
  const url = new URL(canonical.pathname, origin);
  const md = new URL(markdownPath(slug), origin);
  const response = await get(url);
  const doc = new DOMParser().parseFromString(await response.text(), 'text/html');
  const headings = doc.querySelectorAll('main h1');
  check(!doc.querySelector('main code a[href^="/cdn-cgi/l/email-protection"]'),
    'Cloudflare rewrote a code example as an email address on ' + url.href);
  const canonicals = doc.querySelectorAll('head link[rel~=canonical]');
  const robots = [...doc.querySelectorAll('head meta[name]')]
    .filter((node) => /^(?:robots|googlebot|bingbot)$/i.test(node.getAttribute('name')));
  check(headings.length === 1 && headings[0].textContent.trim(), 'Expected a public documentation heading on ' + url.href);
  check(canonicals.length === 1 && canonicals[0].getAttribute('href') === canonical.href, 'Unexpected canonical URL on ' + url.href);
  check(!noindex.test(response.headers.get('x-robots-tag') ?? '') &&
    !robots.some((node) => noindex.test(node.getAttribute('content') ?? '')), 'Unexpected noindex on ' + url.href);
  check(doc.querySelector('docs-markdown-actions a').getAttribute('href') === md.pathname, 'Missing Markdown download link on ' + url.href);
  const text = await (await get(md)).text();
  check(text.startsWith('# ' + headings[0].textContent.trim() + '\n') &&
    text.includes('Canonical documentation: <' + canonical.href + '>') &&
    !text.includes('docs-test:'), 'Unexpected Markdown content at ' + md.href);
  return [canonical.href, new Set([...doc.querySelectorAll('[id]')].map((node) => node.getAttribute('id')))];
}

async function allDocs(origin) {
  // Check deployment readiness before requesting the rest of the sidebar.
  const entries = [await checkDoc('', origin)];
  const remaining = slugs.filter(Boolean);
  const failures = [];
  for (let offset = 0; offset < remaining.length; offset += 6) {
    const batch = remaining.slice(offset, offset + 6);
    const results = await Promise.allSettled(batch.map((slug) => checkDoc(slug, origin)));
    for (const [index, result] of results.entries()) {
      if (result.status === 'fulfilled') entries.push(result.value);
      else failures.push(pageUrl(batch[index]).pathname + ' — ' + result.reason.message);
    }
  }
  check(failures.length === 0, failures.join('\n'));
  return new Map(entries);
}

async function checkSitemap(origin, pages) {
  const indexUrl = new URL(base + '/sitemap-index.xml', origin);
  const index = new DOMParser().parseFromString(await (await get(indexUrl)).text(), 'text/xml');
  const locations = [...index.querySelectorAll('sitemapindex > sitemap > loc')].map((node) => node.textContent.trim());
  check(locations.length > 0, 'Missing sitemap links in ' + indexUrl.href);
  const inventory = [];
  for (const location of locations) {
    const canonical = new URL(location);
    check(canonical.origin === site && canonical.pathname.startsWith(base + '/'),
      'Unexpected sitemap URL ' + canonical.href);
    const sitemap = new DOMParser().parseFromString(await (await get(new URL(canonical.pathname, origin))).text(), 'text/xml');
    const entries = [...sitemap.querySelectorAll('urlset > url > loc')].map((node) => node.textContent.trim());
    check(entries.length > 0, 'Missing page URLs in ' + canonical.href);
    inventory.push(...entries);
  }
  const urls = new Set(inventory);
  const missing = [...pages.keys()].filter((url) => !urls.has(url));
  const extra = [...urls].filter((url) => !pages.has(url));
  check(inventory.length === urls.size && !missing.length && !extra.length,
    `Sitemap inventory differs from the sidebar (missing ${missing.join(', ') || 'none'}, extra ${extra.join(', ') || 'none'}, duplicate URLs ${inventory.length - urls.size})`);
  return locations.length;
}

function links(text) {
  const urls = new Set();
  visit(markdown.parse(text), 'link', ({ url }) => urls.add(url));
  return urls;
}

async function checkDiscovery(origin, pages) {
  const llmsUrl = new URL(base + '/llms.txt', origin);
  const mapUrl = new URL(base + '/docs_map.md', origin);
  const llms = await (await get(llmsUrl)).text();
  const map = await (await get(mapUrl)).text();
  check(llms.startsWith('# Sonjoo documentation\n\n> '), 'Unexpected content at ' + llmsUrl.href);
  check(map.startsWith('# Sonjoo documentation map\n'), 'Unexpected content at ' + mapUrl.href);
  const llmsLinks = links(llms);
  const mapLinks = links(map);
  check(llmsLinks.has(new URL(mapUrl.pathname, site).href), 'Missing documentation map link in llms.txt');
  for (const slug of slugs) {
    const canonical = pageUrl(slug).href;
    const copy = new URL(markdownPath(slug), site).href;
    check(llmsLinks.has(copy), 'Missing Markdown link in llms.txt for ' + canonical);
    check(mapLinks.has(canonical) && mapLinks.has(copy), 'Missing page or Markdown link in docs_map.md for ' + canonical);
  }
  let headings = 0;
  for (const link of mapLinks) {
    const url = new URL(link, pageUrl());
    if (!url.hash) continue;
    const id = decodeURIComponent(url.hash.slice(1));
    url.hash = '';
    check(pages.get(url.href)?.has(id), 'Missing published heading for ' + link);
    headings++;
  }
  check(headings > 0, 'No heading links found in ' + mapUrl.href);
  return headings;
}

async function checkSearch(origin) {
  const bundle = new URL(base + '/pagefind/', origin);
  for (const asset of ['pagefind.js', 'pagefind-worker.js', 'pagefind-ui.js', 'pagefind-ui.css']) {
    const url = new URL(asset, bundle);
    const response = await get(url);
    const body = await response.text();
    check(body.trim() && !/^\s*</.test(body), 'Missing Pagefind asset content at ' + url.href);
  }
  const entry = await (await get(new URL('pagefind-entry.json', bundle))).json();
  const english = entry.languages?.en;
  check(/^[a-z0-9_]+$/i.test(english?.hash ?? '') && english.wasm === 'en' &&
    english.page_count === slugs.length, 'Unexpected English Pagefind index in ' + bundle.href);
  for (const asset of [`pagefind.${english.hash}.pf_meta`, `wasm.${english.wasm}.pagefind`]) {
    const url = new URL(asset, bundle);
    const response = await get(url);
    check(!(response.headers.get('content-type') ?? '').includes('text/html') &&
      (await response.arrayBuffer()).byteLength > 0, 'Missing Pagefind index asset at ' + url.href);
  }
  return english.page_count;
}

async function checkNotFound(origin) {
  const url = new URL(base + '/missing-page-' + randomUUID() + '/', origin);
  const doc = new DOMParser().parseFromString(await (await get(url, 404)).text(), 'text/html');
  check(doc.querySelector('main h1').textContent.trim() === 'Page not found' &&
    [...doc.querySelectorAll('main a[href]')].some((node) => node.getAttribute('href') === base + '/'),
    'Expected the Sonjoo custom 404 with a link to the docs home at ' + url.href);
  check(noindex.test(doc.querySelector('head meta[name=robots]').getAttribute('content') ?? '') &&
    !doc.querySelectorAll('head link[rel~=canonical], head meta[property="og:url"]').length,
    'Unexpected indexing signals on the Sonjoo 404');
}

async function reportRobots(origin) {
  const url = new URL('/robots.txt', origin);
  try {
    const result = await fetch(url, { signal: AbortSignal.timeout(requestTimeout) });
    console.log(`Origin crawler policy at ${result.url} returned HTTP ${result.status}`);
    if (!result.ok || (result.headers.get('content-type') ?? '').includes('text/html')) {
      await result.body?.cancel();
      return;
    }
    const directives = (await result.text()).split(/\r?\n/).filter((line) =>
      /^\s*(?:user-agent|allow|disallow|sitemap|crawl-delay|content-signal)\s*:/i.test(line));
    console.log(directives.length ? directives.map((line) => '  ' + line).join('\n') : '  No crawler directives found');
  } catch (error) {
    console.warn('Could not inspect origin crawler policy — ' + error.message);
  }
}

async function main() {
  const { origin, attempts } = options();
  try {
    for (let attempt = 1; attempt <= attempts; attempt++) {
      try {
        const pages = await allDocs(origin);
        const sitemaps = await checkSitemap(origin, pages);
        const headings = await checkDiscovery(origin, pages);
        const indexed = await checkSearch(origin);
        await checkNotFound(origin);
        console.log(`Verified ${pages.size} HTML pages and Markdown copies, ${sitemaps} sitemap files, ${headings} linked headings, Pagefind (${indexed} English pages), and the custom HTTP 404.`);
        return;
      } catch (error) {
        if (attempt === attempts) throw error;
        console.warn(`Pages verification attempt ${attempt}/${attempts} failed — ${error.message}`);
        await delay(15_000);
      }
    }
  } finally {
    await reportRobots(origin);
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
