import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { relative, resolve } from 'node:path';
import { test } from 'node:test';
import { DOMParser } from 'linkedom';
import { unified } from 'unified';
import remarkParse from 'remark-parse';
import remarkGfm from 'remark-gfm';
import { visit } from 'unist-util-visit';
import { base, markdownPath, pageUrl, repo, ruleCategories, sidebar, site, slugs } from '../site.config.mjs';
import { builtFile, dist } from './artifacts.mjs';

const parseMarkdown = unified().use(remarkParse).use(remarkGfm);
const pages = new Map();

function htmlFile(file) {
  if (!pages.has(file)) {
    pages.set(file, new DOMParser().parseFromString(readFileSync(file, 'utf8'), 'text/html'));
  }
  return pages.get(file);
}

function page(slug) {
  const { pathname } = pageUrl(slug);
  const file = builtFile(pathname);
  assert.ok(file, 'Missing built page ' + pathname);
  return htmlFile(file);
}

function structuredData(doc) {
  const scripts = doc.querySelectorAll('script[type="application/ld+json"]');
  assert.equal(scripts.length, 1);
  return JSON.parse(scripts[0].textContent);
}

function readBuilt(pathname) {
  const file = builtFile(pathname);
  assert.ok(file, 'Missing built file ' + pathname);
  return readFileSync(file, 'utf8');
}

function checkLink(href, from) {
  const url = new URL(href, from);
  if (url.origin !== site) return;
  const label = from.pathname + ' → ' + href;
  const file = builtFile(url.pathname);
  assert.ok(file, label);
  if (!url.hash || !file.endsWith('.html')) return;
  const id = decodeURIComponent(url.hash.slice(1));
  assert.ok(htmlFile(file).getElementById(id), label);
}

function sectionText(heading) {
  let text = '';
  let node = heading.parentElement.nextElementSibling;
  while (node && !node.matches('.sl-heading-wrapper')) {
    text += node.textContent;
    node = node.nextElementSibling;
  }
  return text;
}

function checkMarkdownLinks(body, from) {
  visit(parseMarkdown.parse(body), ['link', 'image', 'definition'], ({ url }) => checkLink(url, from));
}

test('every public page has unique metadata, working resources and real HTML navigation', () => {
  const titles = new Set();
  const descriptions = new Set();
  for (const slug of slugs) {
    const url = pageUrl(slug);
    const doc = page(slug);
    const title = doc.querySelector('title').textContent.trim();
    const description = doc.querySelector('meta[name=description]').getAttribute('content');
    assert.ok(title && !titles.has(title), 'Duplicate or empty title for ' + slug);
    assert.ok(description && !descriptions.has(description), 'Duplicate or empty description for ' + slug);
    assert.ok(title.length >= 30 && title.length <= 60, 'Title length for ' + url.pathname);
    assert.ok(description.length >= 120 && description.length <= 160, 'Description length for ' + url.pathname);
    titles.add(title);
    descriptions.add(description);
    assert.equal(doc.querySelector('html').getAttribute('lang'), 'en', slug);
    assert.equal(doc.querySelectorAll('main h1').length, 1, slug);
    assert.equal(doc.querySelector('h1,h2,h3,h4,h5,h6'), doc.querySelector('main h1'), slug);
    assert.equal(doc.querySelectorAll('head link[rel=canonical]').length, 1, slug);
    assert.equal(doc.querySelector('head link[rel=canonical]').getAttribute('href'), url.href, slug);
    assert.doesNotMatch(doc.querySelector('meta[name=robots]')?.getAttribute('content') ?? '', /noindex/i, slug);
    assert.equal(doc.querySelector('docs-markdown-actions a').getAttribute('href'), markdownPath(slug), slug);
    assert.equal(doc.querySelector('link[rel=alternate][type="text/markdown"]').getAttribute('href'), markdownPath(slug), slug);
    assert.equal(doc.querySelectorAll('meta[property="og:image"]').length, 1, slug);
    const preview = doc.querySelector('meta[property="og:image"]').getAttribute('content');
    assert.equal(new URL(preview).origin, site, slug);
    checkLink(preview, url);
    assert.ok(doc.querySelector('meta[property="og:image:alt"]').getAttribute('content').trim(), slug);
    assert.equal(doc.querySelector('meta[name="twitter:card"]').getAttribute('content'), 'summary_large_image', slug);
    assert.ok([...doc.querySelectorAll('nav a[href]')].some((node) => new URL(node.getAttribute('href'), url).href === pageUrl('ai').href),
      'Missing Build with AI link on ' + url.pathname);
    assert.ok(doc.querySelectorAll('link[rel~=icon]').length, 'Missing favicon on ' + url.pathname);

    for (const node of doc.querySelectorAll('a[href], link[href], script[src], img[src]')) {
      checkLink(node.getAttribute('href') ?? node.getAttribute('src'), url);
    }
    if (slug) {
      const breadcrumbs = structuredData(doc);
      assert.equal(breadcrumbs['@type'], 'BreadcrumbList');
      assert.deepEqual(breadcrumbs.itemListElement.map(({ name }) => name),
        [...doc.querySelectorAll('nav[aria-label=Breadcrumb] li')].map((item) => item.textContent.trim()));
      assert.equal(breadcrumbs.itemListElement.at(-1).item, url.href);
    }
  }
});

test('documentation stays within the Sonjoo DOM limit and preserves code examples', () => {
  for (const slug of slugs) {
    const doc = page(slug);
    const nodes = doc.querySelectorAll('body *').length;
    assert.ok(nodes <= 1500, `${slug} has ${nodes} body elements`);

    const expected = [];
    visit(parseMarkdown.parse(readBuilt(markdownPath(slug))), 'code', ({ value }) => {
      expected.push(value);
    });
    const blocks = doc.querySelectorAll('.sl-markdown-content .expressive-code pre code');
    const displayed = [...blocks].map((block) =>
      [...block.querySelectorAll('.ec-line .code')]
        .map((line) => line.textContent.replace(/^\n$/, ''))
        .join('\n'));
    assert.deepEqual(displayed, expected, slug);
  }
});

test('existing reference fragments lead to the corresponding detailed sections', () => {
  for (const [source, destination, fragments] of [
    ['api/reference', 'api/evidence-and-exports', [
      'scoring-model-fields', 'local-url-evidence', 'google-search-console',
      'match-inventory-columns-across-json-csv-and-excel', 'professional-downloads',
    ]],
    ['features/log-import', 'features/log-activity', [
      'crawler-activity', 'url-response-history', 'frequency-and-coverage', 'ai-traffic',
      'crawler-names-and-groups', 'http-outcomes-and-separate-observations',
      'crawl-budget-and-request-cost', 'interpret-range-checks', 'local-verification-sources',
      'url-datasets-and-coverage',
    ]],
  ]) {
    for (const id of fragments) {
      const heading = page(source).getElementById(id);
      assert.ok(heading, `${source}#${id}`);
      const links = heading.parentElement.nextElementSibling.querySelectorAll('a[href]');
      assert.ok([...links].some((link) =>
        new URL(link.getAttribute('href'), pageUrl(source)).href === pageUrl(destination).href + '#' + id
      ), `${source}#${id} → ${destination}`);
    }
  }
});

test('public pages name data tables and reserve image space before scripts run', () => {
  for (const slug of slugs) {
    const doc = page(slug);
    const captions = new Set();
    for (const table of doc.querySelectorAll('main table')) {
      const caption = table.querySelector('caption')?.textContent.trim();
      assert.ok(caption && !captions.has(caption), 'Missing or repeated table caption on ' + slug);
      captions.add(caption);
      for (const cell of table.querySelectorAll('th')) {
        assert.equal(cell.getAttribute('scope'), cell.closest('thead') ? 'col' : 'row', slug);
      }
    }
    for (const img of doc.querySelectorAll('img')) {
      assert.ok(Number(img.getAttribute('width')) > 0 && Number(img.getAttribute('height')) > 0, slug);
    }
    assert.ok(doc.querySelector('.site-title img[srcset]'), slug);
  }
});

test('pinned packages remain readable without the Cloudflare email decoder', () => {
  for (const [slug, command] of [
    ['ai/agent-skills', /skills@\d+\.\d+\.\d+/],
    ['ai/mcp', /@modelcontextprotocol\/client@\d+\.\d+\.\d+/],
    ['cli/configuration', /playwright@\d+\.\d+\.\d+/],
    ['contribute/development', /impeccable@\d+\.\d+\.\d+/],
  ]) {
    const html = readBuilt(pageUrl(slug).pathname);
    const start = html.indexOf('<!--email_off-->');
    const end = html.indexOf('<!--/email_off-->');
    assert.ok(start >= 0 && end > start, slug);
    assert.match(html.slice(start, end), command, slug);
    assert.doesNotMatch(html.slice(0, start) + html.slice(end), command, slug);
  }
});

test('the homepage publishes product metadata and uses only saved sample findings', () => {
  const doc = page('');
  const home = pageUrl().href;
  const social = doc.querySelector('meta[property="og:image"]').getAttribute('content');
  const app = structuredData(doc);
  assert.match(doc.querySelector('main h1').textContent, /free.*open-source SEO audit tool/i);
  assert.equal(doc.querySelector('meta[property="og:type"]').getAttribute('content'), 'website');
  assert.equal(doc.querySelector('meta[property="og:url"]').getAttribute('content'), home);
  assert.equal(doc.querySelector('meta[name="twitter:card"]').getAttribute('content'), 'summary_large_image');
  assert.ok(doc.querySelector('meta[property="og:image:alt"]').getAttribute('content'));
  checkLink(social, pageUrl());
  assert.equal(app['@type'], 'SoftwareApplication');
  assert.equal(app.name, 'Sonjoo');
  assert.equal(app.url, home);
  assert.equal(app.image, social);
  assert.equal(app.license, repo + '/blob/main/LICENSE');
  assert.equal(app.isAccessibleForFree, true);
  assert.equal(app.offers.price, 0);
  assert.equal(app.offers.url, app.downloadUrl);
  assert.equal(doc.querySelectorAll('a[href="' + app.downloadUrl + '"]').length, 1);
  assert.ok(doc.querySelectorAll('a[href="' + pageUrl('contribute/support').pathname + '"]').length);

  const { result } = JSON.parse(readFileSync(new URL('../../examples/crawl-report.json', import.meta.url), 'utf8'));
  const rows = [...doc.querySelectorAll('details[data-finding]')];
  const queue = result.reportSummary.repairQueue;
  assert.equal(rows.length, queue.length);
  for (const entry of queue) {
    const row = rows.find((element) => element.querySelector('.finding-title code').textContent === entry.ruleId);
    assert.ok(row, entry.ruleId);
    assert.ok(row.querySelector('a.report-link').textContent.includes(entry.ruleId));
    assert.equal(row.getAttribute('data-status'), entry.status);
    assert.equal(row.getAttribute('data-category'), entry.categoryName);
    assert.ok(row.textContent.includes(entry.recommendation));
    const urls = result.categoryResults.flatMap(({ results }) => results)
      .filter(({ ruleId, status }) => ruleId === entry.ruleId && (status === 'fail' || status === 'warn'))
      .map(({ details }) => details.pageUrl);
    assert.deepEqual([...row.querySelectorAll('.evidence-url')].map((node) => node.textContent), urls);
  }
});

test('homepage links directly to the published portable packages, MCP bundle and checksums', () => {
  const { tag, assets, publishedAt } = JSON.parse(readFileSync(new URL('../src/lib/release.json', import.meta.url), 'utf8'));
  const doc = page('');
  const prefix = `${repo}/releases/download/${tag}/`;
  const files = assets.filter((name) => /\.(zip|AppImage|mcpb)$/.test(name) || name === 'SHA256SUMS');
  if (assets.some((name) => name.startsWith('Sonjoo-'))) {
    assert.equal(doc.querySelectorAll('.package-files a').length, 5);
  } else {
    assert.equal(doc.querySelector('.download-panel p a').getAttribute('href'), repo + '/releases/latest');
  }
  const links = [...doc.querySelectorAll('.product-intro a[href*="/releases/download/"]')].map((node) => node.getAttribute('href'));
  assert.deepEqual(links.sort(), files.map((name) => prefix + name).sort());
  const markdown = readBuilt(markdownPath(''));
  const notes = `${repo}/releases/tag/${tag}`;
  assert.equal(doc.querySelector('.download-panel time').getAttribute('datetime'), publishedAt);
  assert.ok(doc.querySelector('.download-panel').textContent.includes('Latest stable release ' + tag));
  assert.equal(doc.querySelector('.download-heading a').getAttribute('href'), notes);
  assert.ok(markdown.includes(notes) && markdown.includes(doc.querySelector('.download-panel time').textContent));
  assert.doesNotMatch(markdown, /x86_64-apple-darwin/);
  for (const url of links) assert.ok(markdown.includes(url), url);
  assert.equal(structuredData(doc).softwareVersion, tag.slice(1));
});

test('the external grade stays tied to the tested release without archived performance trials', () => {
  for (const text of [
    readBuilt(pageUrl('').pathname),
    readBuilt(pageUrl('guides/methodology').pathname),
    readBuilt(markdownPath('guides/methodology')),
    readBuilt(markdownPath('')),
    readBuilt(base + '/docs_map.md'),
  ]) {
    assert.match(text, /v1\.5\.0/);
    assert.doesNotMatch(text, /benchmark-results\/current\.md|26\.031 seconds/);
  }
  const evaluation = page('').querySelector('.research');
  assert.match(evaluation.textContent, /Independent evaluation of v1\.5\.0/);
  assert.match(evaluation.querySelector('.research-number').textContent, /42\.5 \/ 73/);
  assert.ok(evaluation.querySelector('a[href$="#evidence-by-release"]'));
  assert.ok(evaluation.querySelector('a[href^="https://crawlcheck.io/"][href$="/sonjoo.json"]'));
  const validation = page('guides/methodology')
    .querySelector('.sl-heading-wrapper:has(> #evidence-by-release) ~ table');
  assert.match(validation.textContent, /1\.9\.0 pre-release.*Project benchmark.*50,000 pages.*resource use and throughput only/s);
  assert.match(validation.textContent, /v1\.5\.0.*Independent CrawlCheck/s);
  assert.ok(validation.querySelector('a[href$="#http-benchmark-on-linux"]'));
  assert.ok(validation.querySelector('a[href$="/docs/crawl-benchmark.csv"]'));
  assert.ok(validation.querySelector('a[href*="/commit/"]'));
});

test('the crawl benchmark links to the inventory measurements and raw timings', () => {
  const slug = 'contribute/inventory-benchmark';
  assert.ok(page('contribute/crawl-benchmark').querySelector(`a[href="${pageUrl(slug).pathname}"]`));
  const csv = `${repo}/blob/main/docs/inventory-benchmark.csv`;
  assert.ok(page(slug).querySelector(`a[href="${csv}"]`));
  assert.ok(readBuilt(markdownPath(slug)).includes(csv));
});

test('the sitemap and output contain exactly the intended indexable HTML pages', () => {
  const index = new DOMParser().parseFromString(readBuilt(base + '/sitemap-index.xml'), 'text/xml');
  const urls = [...index.querySelectorAll('loc')].flatMap((node) => {
    const location = new URL(node.textContent);
    assert.equal(location.origin, site);
    const sitemap = new DOMParser().parseFromString(readBuilt(location.pathname), 'text/xml');
    return [...sitemap.querySelectorAll('url > loc')].map((item) => item.textContent);
  });
  assert.deepEqual(urls.sort(), slugs.map((slug) => pageUrl(slug).href).sort());
  const html = readdirSync(dist, { recursive: true, withFileTypes: true })
    .filter((dirent) => dirent.isFile() && dirent.name.endsWith('.html'))
    .map((dirent) => relative(dist, resolve(dirent.parentPath, dirent.name)).replaceAll('\\', '/'));
  assert.deepEqual(html.sort(), [
    '404.html', 'features/cli-configuration/index.html', ...slugs.map((slug) => (slug ? slug + '/' : '') + 'index.html'),
  ].sort());
  const redirect = page('features/cli-configuration');
  const target = pageUrl('cli/configuration');
  assert.equal(redirect.querySelector('meta[name=robots]').getAttribute('content'), 'noindex');
  assert.equal(redirect.querySelector('meta[http-equiv=refresh]').getAttribute('content'), '0;url=' + target.pathname);
  assert.equal(redirect.querySelector('link[rel=canonical]').getAttribute('href'), target.href);
  assert.equal(builtFile(base + '/todo.md'), undefined);
  assert.equal(builtFile(base + '/robots.txt'), undefined);
  const notFound = new DOMParser().parseFromString(readBuilt(base + '/404.html'), 'text/html');
  assert.equal(notFound.querySelector('meta[name=robots]').getAttribute('content'), 'noindex');
  assert.equal(notFound.querySelectorAll('link[rel=canonical], meta[property="og:url"]').length, 0);
  assert.equal(notFound.querySelectorAll('link[type="text/markdown"], meta[property="og:image"]').length, 0);
});

test('AI discovery files cover all public Markdown copies and resolve to rendered headings', () => {
  const llms = readBuilt(base + '/llms.txt');
  const map = readBuilt(base + '/docs_map.md');
  assert.match(llms, /^# Sonjoo documentation\n\n> /);
  assert.match(llms, /## Build with AI/);
  assert.match(map, /^# Sonjoo documentation map/);
  checkMarkdownLinks(llms, pageUrl());
  checkMarkdownLinks(map, pageUrl());
  for (const slug of slugs) {
    const url = pageUrl(slug);
    const markdownUrl = new URL(markdownPath(slug), site);
    const markdown = readBuilt(markdownUrl.pathname);
    const doc = page(slug);
    assert.ok(markdown.startsWith('# ' + doc.querySelector('main h1').textContent.trim() + '\n'), slug);
    assert.ok(markdown.includes('Canonical documentation: <' + url.href + '>'), slug);
    assert.ok(llms.includes(markdownUrl.href), slug);
    assert.ok(map.includes(markdownUrl.href), slug);
    assert.ok(map.includes(url.href), slug);
    assert.doesNotMatch(markdown, /docs-test:/, slug);
    checkMarkdownLinks(markdown, markdownUrl);
  }
});

test('the final Features section publishes every runtime rule with a stable heading', () => {
  assert.equal(sidebar.at(-1).label, 'Features');
  const registry = readFileSync(new URL('../../../assets/audit/checks.tsv', import.meta.url), 'utf8')
    .trimEnd().split(/\r?\n/).map((row) => row.split('\t'));
  const map = readBuilt(base + '/docs_map.md');
  const catalogPage = page('features/rules');
  const found = new Set();
  for (const { id, slug } of ruleCategories) {
    const url = pageUrl(slug);
    const expected = registry.filter(([, category]) => category === id).map(([ruleId]) => ruleId);
    const markdown = readBuilt(markdownPath(slug));
    const doc = page(slug);
    assert.doesNotMatch(markdown, /Base scoring weight|normalizes category weights/i, slug);
    const headings = [...doc.querySelectorAll('.sl-markdown-content h2[id]')].map((heading) => heading.id);
    assert.ok(catalogPage.querySelectorAll(`.sl-markdown-content a[href="./${id}/"]`).length, slug);
    assert.deepEqual(headings, expected);
    assert.deepEqual([...markdown.matchAll(/^## (.+)$/gm)].map((match) => match[1]), expected);
    for (const ruleId of headings) {
      assert.ok(!found.has(ruleId), ruleId);
      found.add(ruleId);
      assert.ok(map.includes(url.href + '#' + ruleId + ')'), ruleId);
      const details = sectionText(doc.getElementById(ruleId));
      assert.match(details, /Inputs\.[\s\S]+Evidence\./, ruleId);
    }
  }
  assert.equal(found.size, registry.length);
});

test('the scoring methodology is generated from the repository guide', () => {
  const slug = 'guides/scoring-methodology';
  const markdown = readBuilt(markdownPath(slug));
  assert.match(markdown, /## Model 11/);
  assert.match(markdown, /provisional scores/i);
  assert.match(markdown, /SCORING_RULE_EVIDENCE\.md/);
  const doc = page('features/rules');
  assert.equal(doc.querySelectorAll(`main a[href="../../${slug}/"]`).length, 1);
});

const answers = [
  ['Can a failed CI gate still produce a report?', 'cli/exit-codes', 'what-does-exit-code-1-mean', /report|output/i],
  ['Where does the local API token come from?', 'api/authentication', 'where-to-find-the-port-and-token', /serve\.json/i],
  ['How do I continue an interrupted crawl?', 'guides/audit-and-crawl', 'resume-a-crawl', /crawl --resume/i],
  ['How are attempted and measured pages reported?', 'guides/reports-and-coverage', 'what-does-coverage-mean', /measured.*attempted/i],
  ['Does an unmeasured rule count as a pass?', 'resources/faq', 'does-an-unmeasured-check-count-as-a-pass', /lacks the evidence/i],
  ['What does a local answer check actually find?', 'ai/review-reports', 'check-a-potential-answer-passage', /extras\.aeo/i],
  ['What crawler access evidence can Sonjoo show?', 'resources/best-practices', 'interpret-aeo-and-geo-results', /geo-ai-bot-access/i],
  ['Where can I get plain Markdown for my assistant?', 'ai/ai-friendly-documentation', 'choose-a-machine-readable-source', /llms\.txt/i],
  ['Which MCP tool starts the audit?', 'ai/mcp', 'run-an-audit-and-get-its-findings', /audit_url/i],
  ['How do I install the Sonjoo agent skill?', 'ai/agent-skills', 'install-with-npx', /npx.*sonjoo-audit/i],
  ['How should a script follow an HTTP audit run?', 'api/runs-and-findings', 'follow-a-run-to-completion', /runId/i],
  ['Can Rust run Sonjoo in the current process?', 'rust/embedding', 'run-an-audit-and-read-a-finding', /AuditOptions/i],
];

test('twelve common reader and agent questions have a linkable answer in HTML and Markdown', () => {
  for (const [question, slug, anchor, expected] of answers) {
    const doc = page(slug);
    const headings = doc.querySelectorAll('#' + anchor);
    assert.equal(headings.length, 1, question);
    const [heading] = headings;
    const text = sectionText(heading).replace(/\s+/g, ' ');
    assert.match(text, expected, question);
    const markdown = readBuilt(markdownPath(slug));
    const sections = markdown.split(/^## /m);
    const headingText = heading.textContent.trim();
    const answer = sections.find((section) => section.startsWith(headingText + '\n'));
    assert.ok(answer, question + ' (Markdown heading)');
    assert.match(answer.replace(/\s+/g, ' '), expected, question + ' (Markdown answer)');
  }
});

test('Support publishes the same recipient text, copy values and QR files as SUPPORT.md', () => {
  const guide = readFileSync(new URL('../../../SUPPORT.md', import.meta.url), 'utf8');
  const wallets = [...guide.matchAll(/```text\n(\S+)\n```\n\n!\[.+?\]\(docs\/site\/public(\/donations\/.+?\.svg)\)/g)];
  const doc = page('contribute/support');
  assert.equal(wallets.length, 3);
  assert.equal(doc.querySelectorAll('button[data-code]').length, wallets.length);
  wallets.forEach(([, address, qr], index) => {
    assert.equal(doc.querySelectorAll('pre code')[index].textContent, address);
    assert.equal(doc.querySelectorAll('button[data-code]')[index].getAttribute('data-code'), address);
    assert.equal(doc.querySelectorAll('img[alt$="recipient QR"]')[index].getAttribute('src'), base + qr);
    assert.equal(readBuilt(base + qr), readFileSync(new URL('../public' + qr, import.meta.url), 'utf8'));
  });
});

test('the README and homepage shortlists match the published comparison', () => {
  const guide = 'compare/seo-audit-tools';
  const home = page('').querySelector('.comparison');
  assert.equal(home.querySelector('a').getAttribute('href'), pageUrl(guide).pathname);
  function rows(table) {
    return Array.from(table.querySelectorAll('tbody tr'), row =>
      Array.from(row.children, cell => cell.textContent.trim()));
  }
  const tables = [...page(guide).querySelectorAll('.comparison table')];
  const homeTables = [...home.querySelectorAll('table')];
  assert.equal(tables.length, 11);
  const full = tables.slice(0, 10).flatMap(rows);
  const short = rows(homeTables[0]);
  assert.equal(full.length, 68);
  assert.ok(full.every(row => row.length === 5 && row.every(Boolean)));
  assert.equal(new Set(full.map(([feature]) => feature)).size, full.length);
  const capabilities = new Map(full);
  assert.match(capabilities.get('Google Sheets'), /audit or log/i);
  assert.match(capabilities.get('Data Studio (Looker Studio)'), /via Sheets/);
  assert.equal(short.length, 10);
  const summary = new Map(short);
  assert.match(summary.get('Website speed'), /Lighthouse.*PageSpeed.*CrUX/);
  assert.match(summary.get('Google Analytics 4'), /organic landing pages/i);
  assert.equal(full[0][0], 'Server log analysis');
  assert.deepEqual(short[0], full[0]);
  for (const row of short) assert.deepEqual(row, full.find(([label]) => label === row[0]));
  const readme = readFileSync(new URL('../../../README.md', import.meta.url), 'utf8');
  const highlights = short.filter(([label]) =>
    !['Website speed', 'Indexability checks', 'Google Analytics 4'].includes(label));
  assert.equal(highlights.length, 7);
  for (const [label, sonjoo, ...others] of highlights) {
    const row = `| ${label} | **${sonjoo}** | ${others.join(' | ')} |`;
    assert.ok(readme.includes(row), 'Update the README comparison row: ' + row);
  }
  const picks = rows(tables.at(-1));
  assert.equal(picks.length, 8);
  assert.deepEqual(rows(homeTables.at(-1)), picks);
  assert.ok(picks.every(([, pick]) => pick === 'Sonjoo'));
  for (const slug of ['', guide]) {
    const markdown = readBuilt(markdownPath(slug));
    assert.match(markdown, /Server log analysis/);
    assert.match(markdown, /Crawler log analysis/);
  }
});
