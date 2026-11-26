import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const target = process.env.TARGET_URL;
assert(base && target, 'Start the dashboard and a test website first');
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.CHROMIUM_PATH,
  args: ['--no-sandbox'],
});

try {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 320, height: 790 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.setDefaultTimeout(15000);

  async function audit(save, address = target, question = '', limit = 1) {
    await page.getByRole('link', { name: 'New audit' }).click();
    await page.getByLabel('Website URL').fill(address);
    await page.getByLabel('AEO question').fill(question);
    await page.getByRole('checkbox', { name: 'Crawl linked pages' }).setChecked(limit > 1);
    if (limit > 1) await page.getByRole('spinbutton', { name: 'Page limit' }).fill(String(limit));
    await page.getByRole('checkbox', { name: 'Save to history' }).setChecked(save);
    await page.getByRole('button', { name: 'Run audit' }).click();
    await page.waitForURL(save ? '**/audits/*' : '**/runs/*', { timeout: 30000 });
    await page.getByRole('heading', { name: 'Audit report' }).waitFor();
    assert.equal(await page.locator('#report-url').innerText(), address);
    assert.match(await page.locator('#score').innerText(), /^\d+ \/ 100$/);
    const credit = page.getByRole('link', { name: 'Created by Sajad Dehshiri' });
    assert.equal(await credit.getAttribute('href'), 'https://sajaddehshiri.ir/');
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    return page.url();
  }

  await page.goto(base);
  assert.equal(await page.title(), 'Sonjoo — Free SEO Audit');
  const crawl = page.getByRole('checkbox', { name: 'Crawl linked pages' });
  assert(await crawl.isChecked());
  const crawlTarget = new URL('/crawl-redirect', target).href;
  await page.getByLabel('Website URL').fill(crawlTarget);
  await page.getByRole('spinbutton', { name: 'Page limit' }).fill('3');
  await page.getByRole('checkbox', { name: 'Save to history' }).uncheck();
  await page.getByRole('button', { name: 'Run audit' }).click();
  await page.getByRole('status').filter({ hasText: 'Crawling · 1 page collected' }).waitFor();
  await page.getByRole('status').filter({ hasText: 'Checking pages · 0 of 3 completed' }).waitFor();
  await page.waitForURL('**/runs/*');
  await page.getByRole('heading', { name: 'Audit report' }).waitFor();
  assert.equal(await page.locator('#pages').innerText(), '3');
  const crawlResult = await page.request.get(`${base}/api${new URL(page.url()).pathname}/result`);
  assert(crawlResult.ok());
  const { result: crawled } = await crawlResult.json();
  assert.deepEqual(new Set(crawled.coverage.pages), new Set([
    crawlTarget,
    new URL('/crawl-branch/first', target).href,
    new URL('/crawl-branch/second', target).href,
  ]));
  const runPath = new URL(page.url()).pathname;
  const pageResults = await page.request.get(`${base}/api${runPath}/rules/core-title-present/pages?limit=1`);
  assert(pageResults.ok());
  const evidence = await pageResults.json();
  assert.equal(evidence.total, 3);
  assert.equal(evidence.pages.length, 1);
  const reportDownload = await page.request.get(`${base}/api${runPath}/export?format=html`);
  const downloadedReport = await reportDownload.text();
  const failures = await page.locator('#failures').innerText();
  assert(downloadedReport.includes(`<dt>Failed rules</dt><dd>${failures}</dd>`));
  await page.getByRole('link', { name: 'Audit again' }).click();
  assert(await crawl.isChecked());
  assert.equal(await page.getByRole('spinbutton', { name: 'Page limit' }).inputValue(), '3');
  assert.equal(await page.getByRole('checkbox', { name: 'Save to history' }).isChecked(), false);

  const first = await audit(true);
  await page.getByText('Export report', { exact: true }).click();
  for (const type of ['HTML', 'JSON', 'Markdown', 'LLM']) {
    const next = page.waitForEvent('download');
    await page.getByRole('link', { name: type, exact: true }).click();
    const download = await next;
    assert.equal(await download.failure(), null);
    const body = await readFile(await download.path(), 'utf8');
    if (type === 'HTML') {
      assert.match(body, /<h1>SEO Audit Report<\/h1>/);
      assert.match(body, /<p>Sonjoo<\/p>/);
      assert.match(body, /href="https:\/\/sajaddehshiri\.ir\/">Created by Sajad Dehshiri<\/a>/);
    } else if (type === 'JSON') {
      const { result } = JSON.parse(body);
      assert.equal(result.url, target);
      assert(result.categoryResults.flatMap((category) => category.results).length > 0);
    } else if (type === 'Markdown') {
      assert.match(body, /^# Sonjoo SEO Audit Report/);
      assert.match(body, /\*Generated by Sonjoo\.\*\s*$/);
    } else {
      assert.match(body, /^<seo-audit\b/);
    }
  }

  const second = await audit(true);
  assert.notEqual(second, first);
  await page.reload();
  await page.getByRole('heading', { name: 'Audit report' }).waitFor();
  assert.equal(page.url(), second);
  await page.getByLabel('Status', { exact: true }).selectOption('not-measured');
  assert(await page.locator('.finding').count() > 0);
  assert.equal(await page.locator('.finding .tag:not(.not-measured)').count(), 0);
  await page.getByLabel('Search findings').fill('no finding has this exact text');
  await page.getByText('No findings match these filters.').waitFor();
  await page.getByRole('button', { name: 'Show all findings' }).click();
  await page.getByLabel('Category', { exact: true }).selectOption('core');
  assert.equal(await page.locator('.category').count(), 1);
  await page.getByRole('link', { name: 'Audit again' }).click();
  assert.equal(await crawl.isChecked(), false);

  await audit(false);
  await page.getByRole('button', { name: 'Save report' }).click();
  await page.waitForURL('**/audits/*');
  const savedLater = new URL(page.url()).pathname;

  await page.getByRole('link', { name: 'Reports', exact: true }).click();
  await page.getByRole('heading', { name: 'Audit history' }).waitFor();
  for (const path of [new URL(first).pathname, new URL(second).pathname, savedLater]) {
    await page.locator(`a[href="${path}"]`).waitFor();
  }
  await page.goto(base);
  await page.getByRole('link', { name: 'Open latest report' }).click();
  await page.waitForURL(`**${savedLater}`);
  assert.equal(new URL(page.url()).pathname, savedLater);
  await page.goto(`${base}/runs/2026-01-01-404404`);
  await page.getByRole('heading', { name: 'Report unavailable' }).waitFor();
  await page.getByRole('link', { name: 'Open saved reports' }).click();
  await page.getByRole('heading', { name: 'Audit history' }).waitFor();

  const article = new URL('/answers', target).href;
  const product = new URL('/answers/plan', target).href;
  const question = 'What is the return window?';
  const auditUrl = await audit(true, article, question, 2);
  const auditPath = '/api' + new URL(auditUrl).pathname;
  const dashboard = (await (await page.request.get(base + auditPath)).json()).result;
  const raw = (await (await page.request.get(base + auditPath + '/export?format=json')).json()).result;
  const aeo = raw.extras.aeo;
  assert.equal(aeo.state, 'answer-found');
  assert.equal(aeo.question, question);
  assert.equal(aeo.evidenceUrl, article);
  assert.match(aeo.passage, /^The return window is 30 days from delivery\./);
  assert.equal(aeo.sources[0].url, article + '#returns-policy');
  assert.equal(await page.locator('#aeo-result blockquote').innerText(), aeo.passage);
  assert.deepEqual(dashboard.ruleCoverage, raw.ruleCoverage);
  assert.deepEqual(dashboard.reportSummary, raw.reportSummary);
  assert.match(await page.locator('#rule-coverage').innerText(), /398 catalog rules · 398 selected/);
  assert.match(await page.locator('#unmeasured-reasons').innerText(), /manual-review/);
  await page.getByLabel('Search findings').fill('EEAT');
  assert.match(await page.locator('#findings').innerText(), /E-E-A-T Signals/);
  await page.getByLabel('Search findings').fill('AI Search Readiness (GEO)');
  assert.match(await page.locator('#findings').innerText(), /AI Search Readiness \(GEO\)/);
  await page.getByLabel('Search findings').fill('');

  const rules = raw.categoryResults.flatMap((category) => category.results);
  const rule = (id, url) => rules.find((row) => row.ruleId === id && row.details?.pageUrl === url);
  assert.equal(rule('eeat-author-byline', article).status, 'pass');
  assert.match(rule('eeat-author-byline', article).details.signals.join(), /Rana Example/);
  assert.equal(rule('eeat-author-byline', product).reason, 'not-applicable');
  assert.equal(rule('eeat-author-expertise', article).reason, 'manual-review');
  assert.equal(rule('eeat-citations', article).reason, 'manual-review');
  assert.equal(rule('eeat-content-dates', article).details.signals[0].value, '2026-01-01');
  await page.getByLabel('Category', { exact: true }).selectOption('eeat');
  await page.getByLabel('Status', { exact: true }).selectOption('all');
  for (const [term, evidence] of [
    ['author expertise', 'Manual review'],
    ['author byline', 'Rana Example'],
    ['content dates', '2026-01-01'],
  ]) {
    await page.getByLabel('Search findings').fill(term);
    await page.locator('.finding > summary').first().click();
    await page.locator('.finding-content').getByText(evidence, { exact: false }).first().waitFor();
  }
  const access = (url, token) => rule('geo-ai-bot-access', url).details.access.find((row) => row.token === token);
  assert.equal(access(article, 'OAI-SearchBot').directive, 'Allow: /%61nswers$');
  assert.equal(access(article, 'OAI-SearchBot').state, 'allowed');
  assert.equal(access(article, 'GPTBot').directive, 'Disallow: /answers$');
  assert.equal(access(article, 'GPTBot').purpose, 'training');
  assert.equal(access(article, 'Googlebot').state, 'allowed');
  assert.equal(access(article, 'Google-Extended').state, 'blocked');
  assert.equal(access(product, 'Googlebot').directive, 'Disallow: /answers/plan');
  const geoPages = await (await page.request.get(base + auditPath + '/rules/geo-ai-bot-access/pages')).json();
  for (const row of geoPages.pages) {
    assert.deepEqual(row.details.access, rule('geo-ai-bot-access', row.pageUrl).details.access);
  }
  assert.equal(rule('geo-llms-txt', article).details.direct.state, 'valid');
  assert.equal(rule('geo-llms-txt', article).details.referenceCount, 0);
  assert.equal(rule('geo-llms-txt', article).advisory, true);
  assert.deepEqual(rule('geo-llms-txt', product).details.references.map((ref) => ref.state), ['missing', 'html-fallback']);
  await page.locator('#fix-queue > summary').click();
  assert.equal(await page.locator('#fix-cap').isVisible(), true);
  const queue = raw.reportSummary.fixQueue;
  assert(queue.length > 0);
  assert(queue.every((fix) => fix.ruleId !== 'geo-llms-txt' && fix.recommendation));
  const priority = (row) => [row.status === 'fail' ? 1 : 0, row.affectedUrls, row.estimatedPoints];
  const sorted = [...queue].sort((a, b) => {
    const left = priority(a);
    const right = priority(b);
    return right[0] - left[0] || right[1] - left[1] || right[2] - left[2];
  });
  assert.deepEqual(queue, sorted);
  const geoFix = queue.find((fix) => fix.ruleId === 'geo-ai-bot-access');
  assert.equal(geoFix.status, 'warn');
  assert.equal(geoFix.affectedUrls, 1);
  assert.deepEqual(
    await page.locator('#fix-items > li').evaluateAll((items) => items.map((item) => item.dataset.ruleId)),
    queue.map((fix) => fix.ruleId),
  );
  await page.locator('#fix-items li').first().locator('summary').click();
  await page.getByRole('button', { name: 'Copy developer brief' }).first().click();
  await page.locator('#fix-items li').first().locator('pre').waitFor();
  assert.match(await page.locator('#fix-items li').first().locator('pre').innerText(), /Affected URLs and evidence\nhttps?:\/\//);
  await page.getByLabel('Category', { exact: true }).selectOption('geo');
  await page.getByLabel('Search findings').fill('AI bot access');
  await page.locator('.finding > summary').first().click();
  await page.getByText('Crawler access by provider', { exact: true }).first().click();
  await page.getByText('Disallow: /answers/plan', { exact: false }).first().waitFor();

  const html = await (await page.request.get(base + auditPath + '/export?format=html')).text();
  const offline = await context.newPage();
  await offline.setContent(html);
  await offline.getByRole('heading', { name: 'AEO assessment' }).waitFor();
  assert.match(await offline.locator('body').innerText(), /398 catalog rules · 398 selected/);
  const counts = await page.locator('#rule-coverage').innerText();
  assert((await offline.locator('body').innerText()).includes(counts));
  assert.match(await offline.locator('body').innerText(), /The return window is 30 days from delivery\./);
  const htmlGeo = offline.locator(`[data-rule-id="geo-ai-bot-access"][data-page-url="${product}"]`);
  assert.match(await htmlGeo.textContent(), /Warning/);
  assert.match(await htmlGeo.textContent(), /Googlebot \(google-search-crawl\) · blocked · Disallow: \/answers\/plan/);
  const htmlAuthor = offline.locator(`[data-rule-id="eeat-author-expertise"][data-page-url="${article}"]`);
  assert.match(await htmlAuthor.textContent(), /Manual review/);
  assert.match(await offline.locator('body').innerText(), /A score cap is active/);
  assert(await offline.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await offline.close();

  await audit(false, article, 'What is the lunar weather schedule?');
  assert.match(await page.locator('#aeo-result').innerText(), /Inconclusive/);
  assert.match(await page.locator('#aeo-result').innerText(), /Missing terms/);
  await audit(false, new URL('/empty', target).href, question);
  assert.match(await page.locator('#aeo-result').innerText(), /Unavailable/);
  await audit(false, article.replace('127.0.0.1', 'localhost'), question);
  const fallbackPath = '/api' + new URL(page.url()).pathname + '/export?format=json';
  const fallback = await (await page.request.get(base + fallbackPath)).json();
  const llms = fallback.categoryResults.flatMap((category) => category.results)
    .find((row) => row.ruleId === 'geo-llms-txt');
  assert.equal(llms.details.direct.state, 'html-fallback');
  assert.deepEqual(errors, []);
  console.log('Dashboard: crawl, filters, history, download and P0 E-E-A-T/AEO/GEO, coverage and evidence parity passed at 320 px.');
} finally {
  await browser.close();
}
