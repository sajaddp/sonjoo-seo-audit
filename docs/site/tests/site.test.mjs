import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { relative, resolve } from 'node:path';
import { test } from 'node:test';
import { load } from 'cheerio';
import { unified } from 'unified';
import remarkParse from 'remark-parse';
import remarkGfm from 'remark-gfm';
import { visit } from 'unist-util-visit';
import { base, markdownPath, pageUrl, repo, ruleCategories, sidebar, site, slugs } from '../site.config.mjs';
import { builtFile, dist } from './artifacts.mjs';

const parseMarkdown = unified().use(remarkParse).use(remarkGfm);
const pages = new Map();

function page(slug) {
  const url = pageUrl(slug);
  if (!pages.has(slug)) {
    const file = builtFile(url.pathname);
    assert.ok(file, 'Missing built page ' + url.pathname);
    pages.set(slug, load(readFileSync(file, 'utf8')));
  }
  return pages.get(slug);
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
  const target = load(readFileSync(file, 'utf8'));
  const id = decodeURIComponent(url.hash.slice(1));
  assert.ok(target('[id]').toArray().some((node) => node.attribs.id === id), label);
}

function checkMarkdownLinks(body, from) {
  visit(parseMarkdown.parse(body), ['link', 'image', 'definition'], ({ url }) => checkLink(url, from));
}

test('every public page has unique metadata, working resources and real HTML navigation', () => {
  const titles = new Set();
  const descriptions = new Set();
  for (const slug of slugs) {
    const url = pageUrl(slug);
    const $ = page(slug);
    const title = $('title').text().trim();
    const description = $('meta[name=description]').attr('content');
    assert.ok(title && !titles.has(title), 'Duplicate or empty title for ' + slug);
    assert.ok(description && !descriptions.has(description), 'Duplicate or empty description for ' + slug);
    titles.add(title);
    descriptions.add(description);
    assert.equal($('html').attr('lang'), 'en', slug);
    assert.equal($('main h1').length, 1, slug);
    assert.equal($('head link[rel=canonical]').length, 1, slug);
    assert.equal($('head link[rel=canonical]').attr('href'), url.href, slug);
    assert.doesNotMatch($('meta[name=robots]').attr('content') ?? '', /noindex/i, slug);
    assert.equal($('docs-markdown-actions a').attr('href'), markdownPath(slug), slug);
    assert.ok($('nav a[href]').toArray().some((node) => new URL(node.attribs.href, url).href === pageUrl('ai').href),
      'Missing Build with AI link on ' + url.pathname);
    assert.ok($('link[rel~=icon]').length, 'Missing favicon on ' + url.pathname);

    for (const node of $('a[href], link[href], script[src], img[src]').toArray()) {
      checkLink(node.attribs.href ?? node.attribs.src, url);
    }
    if (slug) {
      const breadcrumbs = JSON.parse($('script[type="application/ld+json"]').text());
      assert.equal(breadcrumbs['@type'], 'BreadcrumbList');
      assert.deepEqual(breadcrumbs.itemListElement.map(({ name }) => name),
        $('nav[aria-label=Breadcrumb] li').toArray().map((item) => $(item).text().trim()));
      assert.equal(breadcrumbs.itemListElement.at(-1).item, url.href);
    }
  }
});

test('the homepage publishes product metadata and uses only saved sample findings', () => {
  const $ = page('');
  const home = pageUrl().href;
  const social = $('meta[property="og:image"]').attr('content');
  const app = JSON.parse($('script[type="application/ld+json"]').text());
  assert.match($('main h1').text(), /free.*open-source SEO audit tool/i);
  assert.equal($('meta[property="og:type"]').attr('content'), 'website');
  assert.equal($('meta[property="og:url"]').attr('content'), home);
  assert.equal($('meta[name="twitter:card"]').attr('content'), 'summary_large_image');
  assert.ok($('meta[property="og:image:alt"]').attr('content'));
  checkLink(social, pageUrl());
  assert.equal(app['@type'], 'SoftwareApplication');
  assert.equal(app.name, 'Sonjoo');
  assert.equal(app.url, home);
  assert.equal(app.image, social);
  assert.equal(app.license, repo + '/blob/main/LICENSE');
  assert.equal(app.isAccessibleForFree, true);
  assert.equal($('a[href="' + app.downloadUrl + '"]').length, 1);
  assert.ok($('a[href="' + pageUrl('contribute/support').pathname + '"]').length);

  const { result } = JSON.parse(readFileSync(new URL('../../examples/crawl-report.json', import.meta.url), 'utf8'));
  const rows = $('details[data-finding]').toArray();
  const queue = result.reportSummary.repairQueue;
  assert.equal(rows.length, queue.length);
  for (const entry of queue) {
    const row = rows.find((element) => $(element).find('.finding-title code').text() === entry.ruleId);
    assert.ok(row, entry.ruleId);
    assert.equal($(row).attr('data-status'), entry.status);
    assert.equal($(row).attr('data-category'), entry.categoryName);
    assert.ok($(row).text().includes(entry.recommendation));
    const urls = result.categoryResults.flatMap(({ results }) => results)
      .filter(({ ruleId, status }) => ruleId === entry.ruleId && (status === 'fail' || status === 'warn'))
      .map(({ details }) => details.pageUrl);
    assert.deepEqual($(row).find('.evidence-url').toArray().map((node) => $(node).text()), urls);
  }
});

test('homepage links directly to the published installers, archives, MCP bundle and checksums', () => {
  const { tag, assets, publishedAt } = JSON.parse(readFileSync(new URL('../src/lib/release.json', import.meta.url), 'utf8'));
  const $ = page('');
  const prefix = `${repo}/releases/download/${tag}/`;
  const files = assets.filter((name) => /\.(dmg|msi|deb|tar\.gz|mcpb)$/.test(name) || name === 'SHA256SUMS');
  const links = $('.product-intro a[href*="/releases/download/"]').toArray().map((node) => $(node).attr('href'));
  assert.deepEqual(links.sort(), files.map((name) => prefix + name).sort());
  const markdown = readBuilt(markdownPath(''));
  const notes = `${repo}/releases/tag/${tag}`;
  assert.equal($('.download-panel time').attr('datetime'), publishedAt);
  assert.ok($('.download-panel').text().includes('Latest stable release ' + tag));
  assert.equal($('.download-heading a').attr('href'), notes);
  assert.ok(markdown.includes(notes) && markdown.includes($('.download-panel time').text()));
  for (const url of links) assert.ok(markdown.includes(url), url);
  assert.equal(JSON.parse($('script[type="application/ld+json"]').text()).softwareVersion, tag.slice(1));
});

test('historical results link to the tested builds and their evidence', () => {
  const section = page('')('.research');
  assert.match(section.text(), /Independent evaluation of v1\.5\.0/);
  assert.ok(section.find('a[href$="#evidence-by-release"]').length);
  const evidence = page('guides/methodology')('#evidence-by-release').parent().nextAll('table').first().text();
  assert.match(evidence, /v1\.6\.3.*Project validation.*No independent/s);
  assert.match(evidence, /v1\.6\.0.*Project performance/s);
  assert.match(evidence, /v1\.5\.0.*Independent CrawlCheck/s);
});

test('the sitemap and output contain exactly the intended indexable HTML pages', () => {
  const index = load(readBuilt(base + '/sitemap-index.xml'), { xml: true });
  const urls = index('loc').toArray().flatMap((node) => {
    const location = new URL(index(node).text());
    assert.equal(location.origin, site);
    const sitemap = load(readBuilt(location.pathname), { xml: true });
    return sitemap('url > loc').toArray().map((item) => sitemap(item).text());
  });
  assert.deepEqual(urls.sort(), slugs.map((slug) => pageUrl(slug).href).sort());
  const html = readdirSync(dist, { recursive: true, withFileTypes: true })
    .filter((dirent) => dirent.isFile() && dirent.name.endsWith('.html'))
    .map((dirent) => relative(dist, resolve(dirent.parentPath, dirent.name)).replaceAll('\\', '/'));
  assert.deepEqual(html.sort(), [
    '404.html', ...slugs.map((slug) => (slug ? slug + '/' : '') + 'index.html'),
  ].sort());
  assert.equal(builtFile(base + '/todo.md'), undefined);
  assert.equal(builtFile(base + '/robots.txt'), undefined);
  const notFound = load(readBuilt(base + '/404.html'));
  assert.equal(notFound('meta[name=robots]').attr('content'), 'noindex');
  assert.equal(notFound('link[rel=canonical], meta[property="og:url"]').length, 0);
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
    const $ = page(slug);
    assert.ok(markdown.startsWith('# ' + $('main h1').text().trim() + '\n'), slug);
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
    const $ = page(slug);
    assert.doesNotMatch(markdown, /Base scoring weight|normalizes category weights/i, slug);
    const headings = $('.sl-markdown-content h2[id]').toArray().map((heading) => heading.attribs.id);
    assert.ok(catalogPage(`.sl-markdown-content a[href="./${id}/"]`).length, slug);
    assert.deepEqual(headings, expected);
    assert.deepEqual([...markdown.matchAll(/^## (.+)$/gm)].map((match) => match[1]), expected);
    for (const ruleId of headings) {
      assert.ok(!found.has(ruleId), ruleId);
      found.add(ruleId);
      assert.ok(map.includes(url.href + '#' + ruleId + ')'), ruleId);
      const details = $('#' + ruleId).parent().nextUntil('.sl-heading-wrapper').text();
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
  const $ = page('features/rules');
  assert.equal($(`main a[href="../../${slug}/"]`).length, 1);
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
    const $ = page(slug);
    const heading = $('#' + anchor);
    assert.equal(heading.length, 1, question);
    const text = heading.parent().nextUntil('.sl-heading-wrapper').text().replace(/\s+/g, ' ');
    assert.match(text, expected, question);
    const markdown = readBuilt(markdownPath(slug));
    const sections = markdown.split(/^## /m);
    const headingText = heading.text().trim();
    const answer = sections.find((section) => section.startsWith(headingText + '\n'));
    assert.ok(answer, question + ' (Markdown heading)');
    assert.match(answer.replace(/\s+/g, ' '), expected, question + ' (Markdown answer)');
  }
});

test('Support publishes the same recipient text, copy values and QR files as SUPPORT.md', () => {
  const guide = readFileSync(new URL('../../../SUPPORT.md', import.meta.url), 'utf8');
  const wallets = [...guide.matchAll(/```text\n(\S+)\n```\n\n!\[.+?\]\(docs\/site\/public(\/donations\/.+?\.svg)\)/g)];
  const $ = page('contribute/support');
  assert.equal(wallets.length, 3);
  assert.equal($('button[data-code]').length, wallets.length);
  wallets.forEach(([, address, qr], index) => {
    assert.equal($('pre code').eq(index).text(), address);
    assert.equal($('button[data-code]').eq(index).attr('data-code'), address);
    assert.equal($('img[alt$="recipient QR"]').eq(index).attr('src'), base + qr);
    assert.equal(readBuilt(base + qr), readFileSync(new URL('../public' + qr, import.meta.url), 'utf8'));
  });
});

test('the homepage shortlist and recommendations match the published comparison', () => {
  const guide = 'compare/seo-audit-tools';
  const home = page('')('.comparison');
  assert.equal(home.find('a').first().attr('href'), pageUrl(guide).pathname);
  function rows(table) {
    return table.find('tbody tr').toArray().map(row =>
      Array.from(row.children).filter(cell => cell.type === 'tag')
        .map(cell => load(cell).text().trim()));
  }
  const tables = page(guide)('.comparison table');
  assert.equal(tables.length, 11);
  const full = rows(tables.slice(0, 10));
  const short = rows(home.find('table').first());
  assert.equal(full.length, 62);
  assert.equal(short.length, 10);
  assert.equal(full[0][0], 'Server log analysis');
  assert.deepEqual(short[0], full[0]);
  for (const row of short) assert.deepEqual(row, full.find(([label]) => label === row[0]));
  const picks = rows(tables.last());
  assert.equal(picks.length, 8);
  assert.deepEqual(rows(home.find('table').last()), picks);
  assert.ok(picks.every(([, pick]) => pick === 'Sonjoo'));
  for (const slug of ['', guide]) {
    const markdown = readBuilt(markdownPath(slug));
    assert.match(markdown, /Server log analysis/);
    assert.match(markdown, /Crawler log analysis/);
  }
});
