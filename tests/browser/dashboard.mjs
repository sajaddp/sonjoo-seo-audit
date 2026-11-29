import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const target = process.env.TARGET_URL;
assert(base && target, 'Start the dashboard and a test website first');
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.CHROMIUM_PATH,
  args: ['--no-sandbox'],
});

let context;
try {
  context = await browser.newContext({ acceptDownloads: true, viewport: { width: 320, height: 790 }, colorScheme: 'light' });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.setDefaultTimeout(15000);
  const auditSupport = page.locator('#report-support');

  async function checkAuditSupport() {
    await auditSupport.waitFor();
    assert(await page.getByRole('complementary', { name: 'Voluntary support' }).isVisible());
    const invitation = auditSupport.getByRole('link', { name: 'Make a voluntary donation' });
    assert.equal(await invitation.getAttribute('href'), '/donate');
    const message = await auditSupport.innerText();
    assert.match(message, /\btime\b/i);
    assert.match(message, /\b(?:teams?|clients?|work|business)\b/i);
    assert(await auditSupport.evaluate((element) => {
      const score = document.getElementById('score');
      return (score.compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING)
        && ['static', 'relative'].includes(getComputedStyle(element).position)
        && !element.closest('dialog, [role="dialog"], [aria-modal="true"], [aria-live]')
        && !element.contains(document.activeElement);
    }));
    assert(await page.getByRole('link', { name: 'Audit again' }).isVisible());
    assert(await page.getByText('Export report', { exact: true }).isVisible());
  }

  async function audit(save, address = target, question = '', limit = 1) {
    await page.getByRole('link', { name: 'New audit' }).click();
    await page.getByLabel('Website URL').fill(address);
    if (question) {
      await page.locator('#answer-check > summary').click();
      await page.getByLabel('Visitor question').fill(question);
    }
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
  assert(await auditSupport.isHidden());
  assert.equal(await page.title(), 'Sonjoo — Free SEO Audit');
  assert.equal(await page.locator('.brand img').evaluate(async (mark) => {
    await mark.decode();
    return mark.naturalWidth;
  }), 160);
  assert(!await page.getByLabel('Visitor question').isVisible());
  const crawl = page.getByRole('checkbox', { name: 'Crawl linked pages' });
  assert(await crawl.isChecked());
  assert.equal(await page.locator('#scope-mode').innerText(), 'Linked pages');

  const websiteAddressField = page.getByLabel('Website URL');
  const startAudit = page.getByRole('button', { name: 'Run audit' });
  const feedback = page.locator('#audit-feedback');
  const advanced = page.locator('#advanced');
  const timeout = page.getByLabel('Request timeout (ms)');
  await page.setViewportSize({ width: 320, height: 465 });
  await websiteAddressField.fill('ftp://example.com');
  await startAudit.click();
  await feedback.waitFor();
  assert.match(await feedback.innerText(), /Enter a website address/);
  assert.equal(await websiteAddressField.getAttribute('aria-invalid'), 'true');
  assert(await websiteAddressField.evaluate((element) => element === document.activeElement));

  // Verify normalization at the dashboard boundary without crawling an external site.
  await page.route('**/api/runs', async (route) => {
    if (route.request().method() !== 'POST') return route.fallback();
    assert.equal(route.request().postDataJSON().url, 'https://example.com/guide?next=https://example.org/');
    await route.fulfill({ status: 400, json: { error: { message: 'The example website could not be reached.' } } });
  }, { times: 1 });
  await websiteAddressField.fill('example.com/guide?next=https://example.org/');
  await websiteAddressField.press('Enter');
  await feedback.filter({ hasText: 'The example website could not be reached.' }).waitFor();
  assert.equal(await websiteAddressField.getAttribute('aria-invalid'), null);
  assert(await auditSupport.isHidden());

  await websiteAddressField.fill(new URL('/novice-missing-page', target).href);
  await advanced.locator('summary').click();
  await timeout.fill('999');
  await advanced.locator('summary').click();
  await startAudit.click();
  assert(await advanced.evaluate((element) => element.open));
  assert(await timeout.evaluate((element) => element === document.activeElement));
  await timeout.fill('30000');
  await advanced.locator('summary').click();
  await startAudit.click();
  await feedback.filter({ hasText: 'HTTP 404' }).waitFor();
  assert.match(await feedback.innerText(), /Check the address/);
  assert(await feedback.evaluate((element) => {
    const bounds = element.getBoundingClientRect();
    return element === document.activeElement && bounds.top >= 0 && bounds.bottom <= innerHeight;
  }));

  await websiteAddressField.fill(new URL('/cancel-slow', target).href);
  await startAudit.click();
  await page.getByRole('button', { name: 'Cancel audit' }).click();
  await page.getByRole('status').filter({ hasText: 'Audit cancelled. You can run another audit.' }).waitFor();
  assert(await startAudit.isEnabled());
  assert(await startAudit.evaluate((element) => element === document.activeElement));
  assert(await auditSupport.isHidden());
  await page.setViewportSize({ width: 320, height: 790 });

  const crawlTarget = new URL('/crawl-redirect', target).href;
  await page.getByLabel('Website URL').fill(crawlTarget);
  await page.getByRole('spinbutton', { name: 'Page limit' }).fill('3');
  assert.equal(await page.locator('#scope-limit').innerText(), '3');
  await page.getByRole('checkbox', { name: 'Save to history' }).uncheck();
  assert.equal(await page.locator('#scope-save').innerText(), 'Temporary unless you save it.');
  await page.getByRole('button', { name: 'Run audit' }).click();
  await page.getByRole('status').filter({ hasText: 'Crawling · 1 page collected' }).waitFor();
  assert(await auditSupport.isHidden());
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
  await checkAuditSupport();
  await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true })));
  assert(await auditSupport.isHidden());
  const exportToggle = page.getByText('Export report', { exact: true });
  await exportToggle.click();
  await page.getByRole('link', { name: 'Offline HTML', exact: true }).focus();
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('#exports').evaluate((menu) => menu.open), false);
  assert(await exportToggle.evaluate((toggle) => toggle === document.activeElement));
  await exportToggle.click();
  await page.getByRole('heading', { name: 'Audit report' }).click();
  assert.equal(await page.locator('#exports').evaluate((menu) => menu.open), false);
  await exportToggle.click();
  for (const type of ['Offline HTML', 'JSON', 'Markdown', 'AI-readable text']) {
    const next = page.waitForEvent('download');
    await page.getByRole('link', { name: type, exact: true }).click();
    const download = await next;
    assert.equal(await download.failure(), null);
    const body = await readFile(await download.path(), 'utf8');
    if (type === 'Offline HTML') {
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
  assert(await auditSupport.isHidden());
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
  await checkAuditSupport();
  const saveRoute = base + '/api' + new URL(page.url()).pathname + '/save';
  await page.route(saveRoute, (route) => route.fulfill({
    status: 500, json: { error: { message: 'Storage is temporarily unavailable.' } },
  }), { times: 1 });
  const saveReport = page.getByRole('button', { name: 'Save report' });
  await saveReport.click();
  await page.locator('#report-save-error').filter({ hasText: 'Try again or export a copy' }).waitFor();
  assert(await saveReport.evaluate((button) => button === document.activeElement));
  await saveReport.click();
  await page.waitForURL('**/audits/*');
  const savedLater = new URL(page.url()).pathname;

  await page.getByRole('link', { name: 'Reports', exact: true }).click();
  await page.getByRole('heading', { name: 'Audit history' }).waitFor();
  for (const path of [new URL(first).pathname, new URL(second).pathname, savedLater]) {
    await page.locator(`#history-items a[href="${path}"]`).waitFor();
  }
  await page.goto(base);
  await page.getByRole('link', { name: 'Open latest report' }).click();
  await page.waitForURL(`**${savedLater}`);
  await page.getByRole('heading', { name: 'Audit report' }).waitFor();
  assert.equal(new URL(page.url()).pathname, savedLater);
  assert(await auditSupport.isHidden());
  await page.goto(`${base}/runs/2026-01-01-404404`);
  await page.getByRole('heading', { name: 'Report unavailable' }).waitFor();
  assert(await auditSupport.isHidden());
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
  assert.equal(aeo.method, 'Local text matching on the audited page');
  assert.equal(aeo.evidenceUrl, article);
  assert.match(aeo.passage, /^The return window is 30 days from delivery\./);
  assert.equal(aeo.sources[0].url, article + '#returns-policy');
  assert.equal(await page.locator('#aeo-result blockquote').innerText(), aeo.passage);
  assert.deepEqual(dashboard.ruleCoverage, raw.ruleCoverage);
  assert.deepEqual(dashboard.reportSummary, raw.reportSummary);
  await page.locator('#measurement-details > summary').click();
  assert.match(await page.locator('#rule-coverage').innerText(), /398 catalog rules · 398 selected/);
  assert.match(await page.locator('#unmeasured-reasons [data-reason="manual-review"]').innerText(), /Manual review required/);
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
  const jump = page.getByRole('navigation', { name: 'Report sections' });
  await jump.getByRole('link', { name: 'Fixes', exact: true }).click();
  await page.waitForURL(/#fix-queue$/);
  await jump.locator('a[href="#fix-queue"][aria-current="location"]').waitFor();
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
  const visibleFixes = page.locator('#fix-items > li:visible');
  assert.equal(await visibleFixes.count(), Math.min(6, queue.length));
  if (queue.length > 6) {
    await page.getByRole('button', { name: 'Next fixes' }).click();
    assert.equal(await visibleFixes.first().getAttribute('data-rule-id'), queue[6].ruleId);
    await page.getByRole('button', { name: 'Previous fixes' }).click();
    assert.equal(await visibleFixes.first().getAttribute('data-rule-id'), queue[0].ruleId);
  }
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
  assert.equal(await offline.locator('.report-brand img').evaluate(async (mark) => {
    await mark.decode();
    return mark.naturalWidth;
  }), 160);
  await offline.getByRole('heading', { name: 'Local answer check (AEO)' }).waitFor();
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

  const inventoryUrl = new URL('/inventory', target).href;
  const address = (path) => new URL('/inventory/' + path, target).href;
  const missing = address('missing');
  const baseline = new URL(await audit(true, inventoryUrl, '', 4)).pathname;
  const inventoryApi = base + '/api' + baseline + '/crawl';
  const explorer = page.locator('#crawl-explorer');
  await page.getByRole('link', { name: 'Crawl', exact: true }).click();
  await page.getByText(/1–25 of \d+ URLs/).waitFor();
  const filterPanel = explorer.locator('#crawl-filter-panel');
  const filterToggle = filterPanel.locator('summary');
  assert.equal(await filterPanel.evaluate((panel) => panel.open), false);
  assert(await explorer.locator('#crawl-table tbody tr').first().evaluate((row) => row.getBoundingClientRect().bottom < innerHeight));
  const inventoryList = (url) => url.origin + url.pathname === inventoryApi && url.searchParams.has('offset');
  const pageOffsets = [];
  await page.route(inventoryList, async (route) => {
    pageOffsets.push(new URL(route.request().url()).searchParams.get('offset'));
    await new Promise((resolve) => setTimeout(resolve, 250));
    await route.continue();
  });
  await page.getByRole('button', { name: 'Next URLs' }).dblclick();
  await page.getByText(/26–\d+ of \d+ URLs/).waitFor();
  assert.deepEqual(pageOffsets, ['25']);
  await page.unroute(inventoryList);
  await page.getByRole('button', { name: 'Previous URLs' }).click();
  await page.getByText(/1–25 of \d+ URLs/).waitFor();

  await filterToggle.press('Enter');
  await explorer.getByRole('textbox', { name: 'HTTP status', exact: true }).fill('404');
  await explorer.getByLabel('URL path').fill('/inventory');
  await explorer.getByLabel('Discovery source').selectOption('link');
  await explorer.getByRole('button', { name: 'Apply filters' }).click();
  await explorer.getByText(/1–1 of 1 URL ·/).waitFor();
  await filterToggle.press('Enter');
  assert.match(await filterToggle.innerText(), /3 applied/);
  const urlRows = await page.request.get(base + await explorer.getByRole('link', { name: 'URL rows CSV' }).getAttribute('href'));
  assert(urlRows.ok());
  assert.match(urlRows.headers()['content-type'], /^text\/csv/);
  assert.match(await urlRows.text(), new RegExp(missing + ',404'));
  assert.equal((await urlRows.text()).trim().split('\n').length, 2);
  const brokenLinks = await page.request.get(base + await explorer.getByRole('link', { name: 'Broken-link inlinks CSV' }).getAttribute('href'));
  assert(brokenLinks.ok());
  const links = await brokenLinks.text();
  assert(links.includes(`${address('a')},${missing},"'=SUM(1,2) فارسی ""guide""",follow`));
  assert(links.includes(`${address('b')},${missing},Second reference,nofollow`));
  const brokenUrl = explorer.getByRole('button', { name: missing, exact: true });
  await brokenUrl.click();
  await explorer.getByRole('heading', { name: 'Internal inlinks (2)' }).waitFor();
  assert.equal(await explorer.locator('#crawl-url-title').innerText(), missing);
  let listRequests = 0;
  await page.route(inventoryList, (route) => { listRequests++; return route.abort(); });
  await explorer.getByRole('button', { name: 'Back to URL list' }).click();
  assert.equal(await brokenUrl.evaluate((button) => button === document.activeElement), true);
  await explorer.getByText(/1–1 of 1 URL ·/).waitFor();
  assert.equal(listRequests, 0);
  await page.unroute(inventoryList);
  await filterToggle.press('Enter');
  assert.equal(await explorer.getByRole('textbox', { name: 'HTTP status', exact: true }).inputValue(), '404');
  assert.equal(await explorer.getByLabel('Discovery source').inputValue(), 'link');
  const canonicals = await (await page.request.get(inventoryApi + '?canonical=' + encodeURIComponent(address('a')) + '&indexability=indexable')).json();
  assert.deepEqual(canonicals.rows.map((row) => row.url), [address('a')]);
  const orphans = await (await page.request.get(inventoryApi + '?orphans=true&source=sitemap')).json();
  assert(orphans.rows.some((row) => row.url === target && row.orphanCandidate && row.indexability === 'not-fetched'));
  await explorer.getByRole('button', { name: 'Clear', exact: true }).click();
  await explorer.getByText(/1–25 of \d+ URLs/).waitFor();
  await explorer.getByLabel('Discovery source').selectOption('sitemap');
  await explorer.getByLabel('Orphan candidates').check();
  await explorer.getByRole('button', { name: 'Apply filters' }).click();
  await explorer.getByRole('button', { name: target, exact: true }).click();
  await explorer.getByText(/Orphan candidate\. No inlinks found in 4 of 4/).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

  const stored = await (await page.request.get(base + '/api' + baseline + '/export?format=json')).json();
  assert.deepEqual(stored.result.extras.crawlIndex.links.filter((link) => link.targetUrl === missing).map((link) => link.sourceUrl).sort(), [address('a'), address('b')]);
  const inventoryHtml = await (await page.request.get(base + '/api' + baseline + '/export?format=html')).text();
  const inventoryOffline = await context.newPage();
  await inventoryOffline.setContent(inventoryHtml);
  await inventoryOffline.getByText(/Crawl Explorer · \d+ URLs/).click();
  assert.match(await inventoryOffline.getByRole('row').filter({ hasText: missing }).innerText(), /404/);
  assert(await inventoryOffline.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await inventoryOffline.close();

  await page.getByRole('link', { name: 'New audit' }).click();
  await page.getByRole('radio', { name: 'URL list', exact: true }).check();
  assert(!await page.getByLabel('Website URL', { exact: true }).isVisible());
  assert.equal(await page.locator('#scope-mode').innerText(), 'Submitted pages');
  assert(await page.getByLabel('Website URL').isHidden());
  await page.getByLabel('Or import a CSV').setInputFiles({
    name: 'urls.csv', mimeType: 'text/csv',
    buffer: Buffer.from(`Label,URL\nFirst,${address('a')}\nRedirect,${address('redirect')}\nDuplicate,${address('a')}#same\nInvalid,not-a-url\nMissing,${missing}\n`),
  });
  await page.getByText('Advanced settings', { exact: true }).click();
  await page.getByLabel('Crawl concurrency').fill('2');
  await page.getByLabel('Request timeout').fill('5000');
  await page.getByLabel('Crawl time limit').fill('30');
  await page.getByRole('button', { name: 'Run audit' }).click();
  await page.waitForURL('**/audits/*');
  const listPath = new URL(page.url()).pathname;
  const listApi = base + '/api' + listPath;
  const listReport = (await (await page.request.get(listApi + '/export?format=json')).json()).result;
  assert.equal(listReport.completionState, 'completed-with-gaps');
  assert(await auditSupport.isHidden());
  assert.deepEqual(new Set(listReport.coverage.pages), new Set([address('a'), address('redirect'), missing]));
  assert.deepEqual(listReport.extras.crawlIndex.invalidRows.map((row) => row.row), [5]);
  const redirectRow = listReport.extras.crawlIndex.rows.find((row) => row.url === address('redirect'));
  assert.equal(redirectRow.status, 302);
  assert.equal(redirectRow.finalStatus, 200);
  assert.equal(redirectRow.finalUrl, address('landing'));
  assert.equal(redirectRow.indexability, 'redirect');
  assert.equal(listReport.run.timeout, 5000);
  assert.equal(listReport.run.concurrency, 2);
  assert.equal(listReport.run.maxDuration, 30);
  await page.getByText('Crawl Explorer', { exact: true }).click();
  await page.getByText('Invalid input rows', { exact: true }).click();
  await page.getByText(/Row 5 · not-a-url/).waitFor();
  await page.getByText('Compare crawls', { exact: true }).click();
  await page.getByLabel('Baseline crawl').selectOption(baseline.split('/').at(-1));
  await page.getByText(/Crawl scope differs/).waitFor();
  const changed = await (await page.request.get(listApi + '/crawl?against=' + baseline.split('/').at(-1))).json();
  const changedMissing = changed.changed.find((row) => row.url === missing);
  assert.equal(changedMissing.fields.inlinks.before.length, 2);
  assert.equal(changedMissing.fields.inlinks.after.length, 1);
  assert(changed.added.includes(address('redirect')));
  assert(changed.removed.includes(address('b')));
  await page.getByText('Compare audits', { exact: true }).click();
  await page.getByLabel('Baseline audit').selectOption(baseline.split('/').at(-1));
  await page.getByText(/Score change/).waitFor();
  await page.locator('#audit-changes').getByRole('columnheader', { name: 'Previous' }).waitFor();
  await page.getByRole('heading', { name: 'Measurement differences' }).waitFor();

  await page.goto(base + listPath + '#finding-core-title-present');
  const finding = page.locator('#finding-core-title-present');
  await finding.getByRole('link', { name: 'Link to this finding' }).waitFor();
  assert.equal(await finding.evaluate((element) => element.open && document.activeElement === element.querySelector('summary')), true);
  await page.getByLabel('Status', { exact: true }).selectOption('all');
  await page.getByLabel('Search findings').fill('core-title-present');
  assert.match(await page.locator('#findings-count').innerText(), /^1 of \d+ rules shown$/);
  await finding.locator('summary').waitFor();
  await page.getByRole('link', { name: 'Audit again' }).click();
  await page.getByLabel('URLs, one per line').waitFor();
  assert.equal(await page.getByLabel('URLs, one per line').inputValue(), [address('a'), address('redirect'), missing].join('\n'));
  await page.getByText('Advanced settings', { exact: true }).click();
  assert.equal(await page.getByLabel('Crawl concurrency').inputValue(), '2');
  assert.equal(await page.getByLabel('Request timeout').inputValue(), '5000');
  assert.equal(await page.getByLabel('Crawl time limit').inputValue(), '30');

  await page.getByRole('link', { name: 'Reports' }).click();
  await page.getByRole('heading', { name: 'Domain score history' }).waitFor();
  await page.locator('#trend-points a').first().waitFor();
  assert.match(await page.locator('#trend-value').innerText(), /^\d+ \/ 100$/);
  await page.getByText('View all scores', { exact: true }).click();
  await page.locator('#history-chart a').first().waitFor();
  await page.setViewportSize({ width: 1280, height: 850 });
  await page.goto(base + baseline);
  await page.getByText('Crawl Explorer', { exact: true }).click();
  await page.getByText(/1–25 of \d+ URLs/).waitFor();
  assert.equal(await filterPanel.evaluate((panel) => panel.open), true);
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

  await page.setViewportSize({ width: 320, height: 790 });
  await page.locator('#report-schedule summary').press('Enter');
  await page.getByLabel('Repeat', { exact: true }).selectOption('168');
  await page.getByRole('button', { name: 'Create schedule' }).press('Enter');
  await page.getByText('The first crawl is scheduled for one week from now.').waitFor();
  await page.getByRole('link', { name: 'Manage schedules' }).click();
  const schedule = page.locator('#schedule-items article').first();
  const pause = schedule.getByRole('button', { name: /^Pause schedule/ });
  await pause.waitFor();
  await page.waitForFunction(() => document.activeElement.id === 'crawl-schedules-title');
  assert.match(await schedule.innerText(), /Weekly · Next run/);
  await schedule.getByRole('button', { name: /^Switch to daily schedule/ }).press('Enter');
  await schedule.getByText(/Daily · Next run/).waitFor();
  await pause.press('Enter');
  await schedule.getByText('Daily · Paused').waitFor();
  const resume = schedule.getByRole('button', { name: /^Resume schedule/ });
  assert(await resume.evaluate((button) => button === document.activeElement));
  await resume.press('Enter');
  await schedule.getByText(/Daily · Next run/).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

  const donateLink = page.getByRole('navigation', { name: 'Main navigation' })
    .getByRole('link', { name: 'Donate', exact: true });
  assert.equal(await donateLink.getAttribute('href'), '/donate');
  await donateLink.click();
  await page.waitForURL('**/donate');
  await page.getByRole('heading', { name: 'Support Sonjoo', exact: true }).waitFor();
  assert.equal(await donateLink.getAttribute('aria-current'), 'page');
  await page.getByRole('heading', { name: 'Send from your wallet', exact: true }).waitFor();
  await page.evaluate(await readFile(new URL('../../assets/browser/axe.min.js', import.meta.url), 'utf8'));
  const accessibilityViolations = await page.evaluate(async () => {
    const { violations } = await window.axe.run({
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] },
      resultTypes: ['violations'],
    });
    return violations.map(({ id, nodes }) => ({ id, targets: nodes.map(({ target }) => target) }));
  });
  assert.deepEqual(accessibilityViolations, []);
  const removedSupportRoute = await page.request.get(base + '/support', { maxRedirects: 0 });
  assert.equal(removedSupportRoute.status(), 404);
  const donation = page.getByRole('main');
  assert.match(await donation.innerText(), /free for everyone.*MIT License.*Donations are always optional/i);
  assert.match(await donation.innerText(), /Ethereum Mainnet/);
  assert.match(await donation.innerText(), /ERC-20/);
  assert.match(await donation.innerText(), /Check the network and address/);
  const suggestedDonation = donation.getByRole('region', { name: 'Send from your wallet' })
    .locator(':scope > .donation-note');
  assert(await suggestedDonation.isVisible());
  assert.equal(await suggestedDonation.innerText(), 'Consider giving the equivalent of $5 in USDT or BTC. Even $1 matters.');
  assert.deepEqual(await suggestedDonation.locator('strong').allTextContents(), ['$5', 'Even $1 matters.']);
  assert.equal(await donation.locator('form, input, [href^="ethereum:"]').count(), 0);
  assert.equal(await donation.getByRole('button').count(), 2);
  assert.doesNotMatch(await donation.innerText(), /per project|payment purpose|business project payment|license key/i);
  const recipient = '0xe933564191F41129993582d52E932b4d14FD60E1';
  const bitcoinRecipient = 'bc1q3c5zzarjthpd48zplnn552eaykflepjgfw90eg';
  const tokenContract = '0xdAC17F958D2ee523a2206206994597C13D831ec7';
  const usdt = donation.getByRole('region', { name: 'Tether (USDT)' });
  const bitcoin = donation.getByRole('region', { name: 'Bitcoin (BTC)' });
  assert(await usdt.getByText('Ethereum Mainnet (ERC-20)', { exact: true }).isVisible());
  assert(await bitcoin.getByText('Bitcoin Mainnet', { exact: true }).isVisible());
  assert(await usdt.getByText('Fee in ETH', { exact: true }).isVisible());
  assert(await bitcoin.getByText('Fee in BTC', { exact: true }).isVisible());
  const wallets = [
    { region: usdt, asset: 'USDT', address: recipient },
    { region: bitcoin, asset: 'BTC', address: bitcoinRecipient },
  ];
  for (const { region, address } of wallets) {
    assert(await region.getByText(address, { exact: true }).isVisible());
  }

  const keyboardSkip = page.getByRole('link', { name: 'Skip to content' });
  await keyboardSkip.press('Enter');
  assert(await donation.evaluate((element) => element === document.activeElement));
  const tokenDetails = donation.getByText('USDT token contract', { exact: true });
  await tokenDetails.press('Enter');
  assert(await donation.getByText(tokenContract, { exact: true }).isVisible());
  await tokenDetails.press('Enter');
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: new URL(base).origin });
  for (const { region, asset, address } of wallets) {
    await region.getByRole('button', { name: `Copy ${asset} address`, exact: true }).press('Enter');
    await region.getByRole('status').filter({ hasText: `${asset} address copied.` }).waitFor();
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), address);
  }

  await page.evaluate(() => {
    Object.defineProperty(navigator.clipboard, 'writeText', {
      value: () => Promise.reject(new DOMException('Clipboard unavailable', 'NotAllowedError')),
    });
  });
  for (const { region, asset, address } of wallets) {
    await region.getByRole('button', { name: `Copy ${asset} address`, exact: true }).press('Enter');
    await region.getByRole('status').filter({ hasText: 'Use your browser to copy the selected address.' }).waitFor();
    assert.equal(await page.evaluate(() => window.getSelection().toString()), address);
  }

  for (const width of [320, 768, 1280]) {
    await page.setViewportSize({ width, height: 850 });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `Donation page overflows at ${width}px`);
    const controlsFit = await donation.locator('button, summary, .donation-address code').evaluateAll((controls) =>
      controls.filter((control) => control.getClientRects().length).every((control) => {
        const bounds = control.getBoundingClientRect();
        return bounds.left >= 0 && bounds.right <= innerWidth;
      }));
    assert(controlsFit, `Donation controls fit at ${width}px`);
  }

  const layoutRoutes = [
    ['/run', '#start-title'],
    ['/history', '#history-title'],
    [baseline, '#report-title'],
    ['/runs/2026-01-01-404404', '#unavailable-title'],
    ['/donate', 'main h1'],
    ['/license', 'main h1'],
  ];
  for (const width of [320, 370, 371, 375, 390, 415, 416, 650, 820, 821, 900, 901, 1440]) {
    await page.setViewportSize({ width, height: 850 });
    let expectedHeader;
    for (const [path, heading] of layoutRoutes) {
      await page.goto(base + path);
      await page.locator(heading).waitFor();
      const nav = page.getByRole('navigation', { name: 'Main navigation' });
      const tools = page.locator('.header-tools');
      const repositoryLink = tools.getByRole('link', { name: 'Sonjoo on GitHub', exact: true });
      assert.deepEqual(await nav.getByRole('link').allTextContents(), ['New audit', 'Reports', 'Donate', 'Documentation']);
      const documentationLink = nav.getByRole('link', { name: 'Documentation', exact: true });
      assert.equal(await documentationLink.getAttribute('href'), 'https://sajaddehshiri.ir/sonjoo-seo-audit/');
      assert.equal(await nav.getByRole('radio').count(), 0);
      assert.equal(await repositoryLink.getAttribute('href'), 'https://github.com/sajaddp/sonjoo-seo-audit');
      assert.equal((await tools.innerText()).trim(), '');
      await page.waitForFunction(() => document.querySelector('.theme-trigger svg').getBBox().width > 0);
      assert(await repositoryLink.locator('img').evaluate(async (icon) => {
        await icon.decode();
        return icon.naturalWidth === 24;
      }));
      const layout = await page.evaluate(async () => {
        await document.fonts.ready;
        const bounds = (selector) => document.querySelector(selector).getBoundingClientRect();
        const header = bounds('.topbar > .shell');
        const tools = bounds('.header-tools');
        const navigation = bounds('.bar > nav');
        const brand = bounds('.brand');
        const main = bounds('main.shell');
        const footer = bounds('footer.shell');
        return {
          header: [header.left, header.right, header.height],
          main: [main.left, main.right],
          footer: [footer.left, footer.right],
          toolsFit: tools.left >= brand.right && tools.right <= header.right
            && Math.abs(tools.top + tools.height / 2 - brand.top - brand.height / 2) <= 1,
          toolsSeparate: navigation.right <= tools.left || navigation.top >= tools.bottom,
          brandSeparate: brand.right <= navigation.left || brand.bottom <= navigation.top,
          navFits: [...document.querySelectorAll('.topbar nav a')].every((link) => {
            const { left, right } = link.getBoundingClientRect();
            return left >= header.left && right <= header.right;
          }),
          pageFits: document.documentElement.scrollWidth <= innerWidth,
        };
      });
      const location = `${path} at ${width}px`;
      expectedHeader ??= layout.header;
      assert.deepEqual(layout.header, expectedHeader, `Header alignment on ${location}`);
      assert.deepEqual(layout.main, expectedHeader.slice(0, 2), `Main alignment on ${location}`);
      assert.deepEqual(layout.footer, expectedHeader.slice(0, 2), `Footer alignment on ${location}`);
      assert(layout.toolsFit, `Utilities fit beside the brand on ${location}`);
      assert(layout.toolsSeparate, `Utilities are separate from navigation on ${location}`);
      assert(layout.brandSeparate, `The brand is separate from navigation on ${location}`);
      assert(layout.navFits, `Navigation fits on ${location}`);
      assert(layout.pageFits, `Page fits on ${location}`);
    }
  }

  const themes = await browser.newContext({ colorScheme: 'dark', viewport: { width: 320, height: 790 } });
  try {
    await themes.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
    const appearance = await themes.newPage();
    const theme = appearance.locator('#theme-preference');
    const trigger = appearance.locator('.theme-trigger');
    const selectedTheme = () => theme.locator('input:checked').inputValue();
    const activeIcon = () => trigger.locator('use').getAttribute('href');
    const chooseTheme = async (value) => {
      await trigger.click();
      assert(await theme.isVisible());
      await theme.locator(`label:has(input[value="${value}"])`).click();
      assert(await theme.isHidden(), `Selecting ${value} closes the theme menu`);
      assert(await trigger.evaluate((element) => element === document.activeElement));
      assert.match(await activeIcon(), new RegExp(`#${value}$`));
    };
    const surface = () => appearance.locator('body').evaluate((body) => getComputedStyle(body).backgroundColor);
    const light = 'rgb(255, 255, 255)';
    const dark = 'rgb(22, 35, 53)';

    function luminance(rgb) {
      const [red, green, blue] = rgb.match(/\d+/g).map(Number).map((channel) => {
        const value = channel / 255;
        return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
      });
      return red * 0.2126 + green * 0.7152 + blue * 0.0722;
    }

    function contrast(first, second) {
      const [darker, lighter] = [luminance(first), luminance(second)].sort((a, b) => a - b);
      return (lighter + 0.05) / (darker + 0.05);
    }

    await appearance.goto(`${base}/run`);
    await appearance.locator('#start-title').waitFor();
    assert.equal(await selectedTheme(), 'system');
    assert.match(await activeIcon(), /#system$/);
    assert(await theme.isHidden());
    assert.equal(await surface(), dark);
    await appearance.emulateMedia({ colorScheme: 'light' });
    assert.equal(await surface(), light);
    await appearance.emulateMedia({ colorScheme: 'dark' });
    assert.equal(await surface(), dark);

    const anotherTab = await themes.newPage();
    await anotherTab.goto(`${base}/license`);

    for (const [value, background, preference] of [
      ['light', light, 'dark'],
      ['dark', dark, 'light'],
    ]) {
      await chooseTheme(value);
      await anotherTab.waitForFunction((value) => document.querySelector('#theme-preference input:checked').value === value, value);
      assert.match(await anotherTab.locator('.theme-trigger use').getAttribute('href'), new RegExp(`#${value}$`));
      await appearance.emulateMedia({ colorScheme: preference });
      for (const [path, heading] of layoutRoutes) {
        await appearance.goto(base + path);
        await appearance.locator(heading).waitFor();
        assert.equal(await surface(), background, `Manual ${value} theme on ${path}`);
        assert.equal(await selectedTheme(), value);
        assert.match(await activeIcon(), new RegExp(`#${value}$`));
        if (path === baseline) {
          await appearance.locator('#report-schedule summary').press('Enter');
          const createSchedule = appearance.getByRole('button', { name: 'Create schedule' });
          assert(await createSchedule.isVisible());
          const boundary = await createSchedule.evaluate((button) => getComputedStyle(button).borderTopColor);
          assert(contrast(boundary, background) >= 3, `Schedule button boundary in ${value} mode`);
        }
        const violations = await appearance.evaluate(async () => {
          const result = await axe.run(document, { runOnly: ['color-contrast'] });
          return result.violations.flatMap((violation) => violation.nodes.map((node) => node.target));
        });
        assert.deepEqual(violations, [], `Text contrast on ${path} in ${value} mode`);
      }

      await appearance.goto(`${base}/run`);
      for (const selector of [
        '.skip-link', '.brand', '.bar > nav a:nth-child(1)', '.bar > nav a:nth-child(2)',
        '.bar > nav a:nth-child(3)', '.bar > nav a:nth-child(4)', '.theme-trigger', '.github-link',
      ]) {
        await appearance.keyboard.press('Tab');
        const focused = appearance.locator(selector).first();
        const focus = await focused.evaluate((element) => {
          const style = getComputedStyle(element.closest('.theme-option') ?? element);
          return {
            visible: element === document.activeElement && element.matches(':focus-visible')
              && style.outlineStyle === 'solid' && parseFloat(style.outlineWidth) >= 2,
            ring: style.outlineColor,
            backdrop: getComputedStyle(document.querySelector('.topbar')).backgroundColor,
          };
        });
        assert(focus.visible, `Keyboard focus on ${selector} in ${value} mode`);
        assert(contrast(focus.ring, focus.backdrop) >= 3, `Focus contrast on ${selector} in ${value} mode`);
      }
    }

    await chooseTheme('dark');
    await trigger.press('Enter');
    await appearance.keyboard.press('Tab');
    assert(await theme.getByRole('radio', { name: 'Dark theme' }).evaluate((radio) => radio === document.activeElement));
    await appearance.keyboard.press('ArrowRight');
    assert(await theme.isVisible(), 'Arrow-key navigation keeps the theme menu open');
    assert(await theme.getByRole('radio', { name: 'System theme' }).isChecked());
    assert.match(await activeIcon(), /#system$/);
    await appearance.keyboard.press('Escape');
    assert(await theme.isHidden());
    assert(await trigger.evaluate((element) => element === document.activeElement));
    await trigger.click();
    await appearance.locator('#start-title').click();
    assert(await theme.isHidden());
    await anotherTab.waitForFunction(() => document.querySelector('#theme-preference input:checked').value === 'system');
    assert.equal(await surface(), light);
    await appearance.reload();
    assert.equal(await selectedTheme(), 'system');
    await appearance.emulateMedia({ colorScheme: 'dark' });
    await appearance.locator('#start-title').waitFor();
    assert.equal(await surface(), dark);
  } finally {
    await themes.close();
  }

  const noScript = await browser.newContext({ javaScriptEnabled: false, colorScheme: 'dark', viewport: { width: 320, height: 790 } });
  try {
    const manual = await noScript.newPage();
    await manual.goto(`${base}/donate`);
    assert(await manual.locator('#theme-preference').isHidden());
    assert.equal(await manual.locator('body').evaluate((body) => getComputedStyle(body).backgroundColor), 'rgb(22, 35, 53)');
    assert.equal((await manual.locator('#recipient').innerText()).trim(), recipient);
    assert(await manual.getByText(bitcoinRecipient, { exact: true }).isVisible());
    assert.match(await manual.getByRole('main').innerText(), /Ethereum Mainnet/);
    assert(await manual.getByText('Bitcoin Mainnet', { exact: true }).isVisible());
    assert(await manual.getByRole('heading', { name: 'Send from your wallet' }).isVisible());
    assert.equal(await manual.getByRole('main').getByRole('button').count(), 0);
  } finally {
    await noScript.close();
  }
  assert.deepEqual(errors, []);
  console.log('Dashboard reports, crawl workflows, themes, and voluntary donation checks passed.');
} finally {
  try {
    await context?.close();
  } finally {
    await browser.close();
  }
}
