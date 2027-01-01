import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const target = process.env.TARGET_URL;
assert(base && target, 'Start an isolated dashboard and its fixture site first');
const domain = new URL(target).hostname;
const alternate = new URL(target);
alternate.hostname = 'localhost';
const fixture = (path) => new URL(path, target).href;
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH,
  headless: true,
  args: ['--no-sandbox'],
});

try {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1360, height: 900 }, colorScheme: 'light' });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.setDefaultTimeout(15000);
  const main = page.locator('main');
  const tabs = page.getByRole('navigation', { name: 'Report sections' });
  const tab = (name) => tabs.getByRole('link', { name, exact: true });
  const api = async (path) => {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()}`);
    return response.json();
  };
  const open = async (path, title) => {
    await page.goto(base + path);
    await main.getByRole('heading', { name: title, level: 1 }).waitFor();
  };

  await open('/tools', 'SEO tools');
  await main.getByRole('link', { name: 'Draft content analysis' }).click();
  await page.waitForURL(base + '/tools/draft');
  await main.getByRole('combobox', { name: 'Language' }).selectOption('fa');
  await main.getByLabel('Draft text').fill('می‌روم خانه می‌روم خانه');
  await main.getByText('Analyze draft').click();
  await main.getByText('Bigrams · 3').click();
  await main.getByRole('button', { name: /می‌روم خانه · 2/ }).click();
  await main.getByRole('link', { name: 'SEO tools' }).click();
  await main.getByRole('link', { name: 'Competitor keyword gaps' }).click();
  await main.getByLabel('Reference domain').fill('example.org');
  await main.getByLabel('Competitors (comma separated)').fill('example.net');
  await main.getByLabel('Ranking observations').setInputFiles({
    name: 'sample.json', mimeType: 'application/json', buffer: Buffer.from(await main.locator('pre').textContent()),
  });
  await main.getByText('seo · Confirmed gap').waitFor();
  assert.doesNotMatch(await main.innerText(), /\[object HTML/);

  // Evaluate archived markup in an inert template. Never submit the form or
  // request the image embedded in the capture.
  const requests = [];
  const monitor = request => { if (request.url().startsWith('https://archive.invalid/')) requests.push(request.url()); };
  page.on('request', monitor);
  await page.evaluate(async () => {
    const { taskCheck } = await import('/workbench/replay.js');
    const html = `<base href="/en/"><p>Contact us</p><form action="/send"><label for="mail">Email</label>
      <input id="mail"><label>Company<input></label><span id="label">Topic</span>
      <select aria-labelledby="label"></select><input value="No label">
      <button aria-label="Send"><img src="https://archive.invalid/logo"></button>
      <button hidden>Disabled</button><a href="book">Book</a></form>`;
    document.querySelector('main').append(taskCheck(html, 'https://archive.invalid/', false));
  });
  await main.getByText('Check task requirements').click();
  await main.getByLabel('Task name').fill('Contact');
  await main.getByLabel('Requirements', { exact: true }).fill([
    'Text: Contact us', 'Link: Book | /en/book', 'Field: Email', 'Field: Company',
    'Field: Topic', 'Button: Send', 'Field: No label', 'Link: Book | /wrong', 'Button: Disabled',
  ].join('\n'));
  await main.getByText('Check captured page').click();
  await main.getByText('Contact · 6 of 9 present').waitFor();
  assert.equal(await main.getByText(/Missing in capture/).count(), 3);
  assert.deepEqual(requests, []);
  page.off('request', monitor);

  async function submit() {
    const sent = page.waitForResponse((response) => response.url() === base + '/api/runs' && response.request().method() === 'POST');
    await main.getByRole('button', { name: 'Run audit', exact: true }).click();
    const response = await sent;
    assert.equal(response.status(), 202, 'The fixture audit started');
    await page.waitForURL(/\/(?:activity\?run=|(?:audits|runs)\/)/);
    return response.request().postDataJSON();
  }

  async function report(retained = false) {
    await page.waitForURL(retained ? '**/runs/*' : '**/audits/*', { timeout: 35000 });
    await main.getByRole('heading', { name: 'Audit report', level: 1 }).waitFor();
    return new URL(page.url()).pathname;
  }

  async function audit({ website = target, crawl = false, save = true, limit = 4, recordText = false, question } = {}) {
    const params = new URLSearchParams({ url: website, crawl: String(crawl), maxPages: String(limit), save: String(save) });
    if (crawl) params.set('discoverSitemaps', 'false');
    if (question) params.set('question', question);
    await open('/run?' + params, 'New audit');
    if (recordText) {
      await main.getByText('Checks and collection', { exact: true }).click();
      await main.locator('#audit-text').check();
    }
    await submit();
    return report(!save);
  }

  // A link from another site must start a usable local dashboard session.
  await page.goto(alternate.href);
  await page.setContent(`<a href="${base}/">Open Sonjoo</a>`);
  const dashboard = page.waitForResponse(base + '/');
  await page.getByRole('link', { name: 'Open Sonjoo' }).click();
  const entry = await dashboard;
  assert.equal(await entry.request().headerValue('sec-fetch-site'), 'cross-site');
  assert.equal(entry.status(), 200);
  await main.getByRole('heading', { name: 'What would you like to audit?', level: 1 }).waitFor();
  assert.match(await page.locator('.sidebar-foot').innerText(), /Local workspace/);
  await main.getByRole('heading', { name: 'Audit scope' }).waitFor();
  await main.getByRole('heading', { name: 'Run plan' }).waitFor();
  assert(await main.getByRole('radio', { name: 'Without Search Console' }).isChecked());
  assert(!await main.locator('.overview-counts').isVisible());
  assert(!await main.locator('.overview-reports').isVisible());
  assert(!await main.locator('.overview-operations').isVisible());
  assert(!await main.locator('#audit-capture').isVisible());
  await main.getByText('Checks and collection', { exact: true }).click();
  const findSetting = main.getByRole('searchbox', { name: 'Find a setting' });
  await findSetting.fill('Request timeout');
  await main.getByRole('button', { name: 'Fetch and crawl settings', exact: true }).click();
  assert(await main.locator('#audit-timeout').evaluate(input => input === document.activeElement));
  await findSetting.clear();
  await main.locator('#audit-capture').check();
  await main.locator('#audit-warc').check();
  await main.locator('#audit-text').check();
  await main.locator('.run-review').getByText('Page text, Private captures, WARC').waitFor();
  await page.route('**/api/measurements', route => {
    assert.equal(route.request().postDataJSON().action, 'prompt-status');
    return route.fulfill({ json: { provider: 'gemini', model: 'review-test', connectionId: 'session', ratePerMillion: 5 } });
  }, { times: 1 });
  await main.getByText('Review matching pages with AI').click();
  await main.getByLabel('Review text from this crawl').check();
  await main.getByLabel('URL path starts with').fill('/guide');
  await main.getByLabel(/For this crawl only/).check();
  await main.locator('.run-options > summary').click();
  const reviewPlan = main.locator('.run-review').getByText(/Gemini.*review-test.*guide.*20 requests.*100000 tokens.*0[.]50.*Authorized/);
  await reviewPlan.waitFor();
  await main.locator('.run-options > summary').click();
  await main.locator('#audit-capture').uncheck();
  await main.locator('.run-review').getByText(/Approval required/).waitFor();
  await main.getByLabel('Review text from this crawl').uncheck();
  await main.locator('#audit-text').uncheck();
  await main.locator('.run-review .run-plan > div').filter({ hasText: 'Keep evidence' }).getByText('Off', { exact: true }).waitFor();
  await main.getByLabel('Website URL').fill('ftp://example.com');
  await main.getByRole('button', { name: 'Run audit' }).click();
  await main.locator('#audit-input-error').waitFor();
  assert.equal(page.url(), base + '/');
  const websiteField = main.getByLabel('Website URL');
  assert.equal(await websiteField.inputValue(), 'ftp://example.com');
  const limit = main.getByRole('spinbutton', { name: 'Page limit', exact: true });
  await page.waitForFunction(() => document.getElementById('audit-page-limit')?.value === '50');
  await main.getByRole('button', { name: 'Increase page limit', exact: true }).click();
  assert.equal(await limit.inputValue(), '51');
  assert.equal(await websiteField.getAttribute('aria-invalid'), 'true');
  assert(await main.locator('#audit-input-error').isVisible());
  await main.getByRole('button', { name: 'Decrease page limit', exact: true }).click();
  assert.equal(await limit.inputValue(), '50');
  await websiteField.fill('/relative-path');
  await main.getByRole('button', { name: 'Run audit' }).click();
  await page.waitForFunction(() => document.getElementById('audit-input-error')?.getClientRects().length > 0);
  assert(await websiteField.evaluate((input) => document.activeElement === input));

  await websiteField.fill(fixture('/healthy'));
  await main.locator('#audit-input-error').waitFor({ state: 'hidden' });
  await limit.fill('0');
  await main.getByRole('button', { name: 'Run audit' }).click();
  await main.getByText('Enter a whole number of pages, at least 1.').waitFor();
  assert.equal(await limit.getAttribute('aria-invalid'), 'true');
  await limit.fill('1');
  await main.locator('#audit-input-error').waitFor({ state: 'hidden' });

  const singlePage = new URLSearchParams({ url: fixture('/healthy?remove-title=1'), crawl: 'false', timeout: '' });
  await open('/run?' + singlePage, 'New audit');
  await main.locator('.run-plan-target bdi').getByText(singlePage.get('url'), { exact: true }).waitFor();
  await main.getByRole('link', { name: 'Edit starting address' }).click();
  assert(await websiteField.evaluate(input => input === document.activeElement));
  assert(await main.getByRole('radio', { name: 'Single page', exact: true }).isChecked());
  await main.getByText('Advanced settings', { exact: true }).click();
  const memoryMode = main.locator('#audit-memory-mode');
  const memory = main.locator('#audit-memory');
  assert.equal(await memoryMode.inputValue(), 'auto');
  assert(!await memory.isVisible());
  await memoryMode.selectOption('custom');
  for (const belowMinimum of ['2.49', '2.4999999999999999']) {
    await memory.fill(belowMinimum);
    await main.getByRole('button', { name: 'Run audit', exact: true }).click();
    assert.equal(await memory.getAttribute('aria-invalid'), 'true');
  }
  await memory.fill('2.5');
  const firstOptions = await submit();
  assert.equal(firstOptions.memoryGiB, 2.5);
  assert.equal(firstOptions.timeout, 30000);
  assert.equal(firstOptions.crawl, false);
  assert.equal(firstOptions.categories, undefined);
  const first = await report();
  const support = main.locator('.report-snapshot + .report-summary-block + .report-ask + .report-support');
  await support.getByRole('heading', { name: 'You just audited 1 page for free!' }).waitFor();
  assert.equal(await support.getByRole('link', { name: 'Donate to Sonjoo' }).getAttribute('href'), '/donate');
  await support.getByRole('button', { name: 'Maybe later' }).press('Enter');
  assert.equal(await support.count(), 0);
  assert(await main.locator('.report-summary-block h3:focus').count());
  const cooldown = await page.evaluate(() => Number(localStorage.getItem('sonjoo-donation-prompt')) - Date.now());
  assert(Math.abs(cooldown - 30 * 86400000) < 60000);
  const evidence = await api('/api' + first);
  const priorities = await api('/api' + first + '?view=priorities');
  assert.deepEqual(priorities.map(fix => fix.ruleId),
    evidence.result.reportSummary.repairQueue.slice(0, 3).map(fix => fix.ruleId));
  await main.locator('.report-metrics').getByText(/measured · .*diagnostic/).first().waitFor();
  await tab('Compare').click();
  await main.getByText('Save another audit to compare.', { exact: true }).waitFor();
  await page.waitForFunction(() => !document.body.textContent.includes('Finding the preceding audit'));
  assert.equal(await main.getByText(/Choose a baseline from your saved reports/).count(), 0);
  await open('/', 'Audit overview');
  const firstFix = main.locator('.overview-priorities .primary').first();
  await firstFix.waitFor();
  assert.equal(await firstFix.getAttribute('href'), first + '#fix-' + priorities[0].ruleId);
  await firstFix.click();
  await main.locator('.report-issue-details').waitFor();
  await page.goto(base + first);
  await main.getByRole('heading', { name: 'Audit report', level: 1 }).waitFor();
  assert.equal(evidence.audit.run.effectiveConfig.crawler.memory_budget_bytes, 2684354560);
  assert(evidence.result.categoryResults.some(({ categoryId }) => categoryId === 'core'));
  await page.goto(`${base}${first}#finding-core-title-present`);
  await page.waitForFunction(() => document.activeElement.textContent.toLowerCase().includes('title'));
  assert(await main.getByRole('navigation', { name: 'Issue views' }).getByRole('link', { name: 'All checks' }).getAttribute('aria-current'));
  await page.getByRole('link', { name: 'Skip to content' }).focus();
  await page.keyboard.press('Enter');
  assert.equal(new URL(page.url()).hash, '#finding-core-title-present');
  assert(await main.evaluate((element) => document.activeElement === element));
  await main.getByRole('link', { name: 'Audit again' }).click();
  await main.getByRole('heading', { name: 'New audit', level: 1 }).waitFor();
  await main.locator('#audit-address:enabled').waitFor();
  assert(await main.getByRole('radio', { name: 'Single page', exact: true }).isChecked());
  assert.equal(await main.getByLabel('Website URL').inputValue(), fixture('/healthy?remove-title=1'));

  const otherReport = await audit({ website: alternate.href });
  assert.equal(await support.count(), 0, 'Another completed audit respects the cooldown');
  await page.evaluate(() => localStorage.setItem('sonjoo-donation-prompt', '0'));
  await open(first, 'Audit report');
  assert.equal(await support.count(), 0, 'Reopening a saved report does not ask for support');
  await page.evaluate(() => sessionStorage.setItem('sonjoo-completed-report', location.pathname));
  await page.reload();
  await support.getByRole('button', { name: 'Don’t show again' }).press('Enter');
  assert.equal(await support.count(), 0);
  assert.equal(await page.evaluate(() => localStorage.getItem('sonjoo-donation-prompt')), 'never');
  // Reports can arrive before the site and schedule totals.
  const pending = Promise.withResolvers();
  const totals = /\/api\/(domains|schedules)$/;
  await page.route(totals, async route => { await pending.promise; await route.continue(); });
  try {
    await open('/', 'Audit overview');
    await main.locator('.overview-reports').waitFor();
    assert.deepEqual(await main.locator('.overview-counts dd').allTextContents(), ['—', '—', '—']);
  } finally {
    pending.resolve();
  }
  await page.waitForFunction(() => [...document.querySelectorAll('.overview-counts dd')].every(dd => dd.textContent !== '—'));
  await page.unroute(totals);
  const sites = main.getByLabel('Filter audits by site');
  await sites.selectOption(domain);
  await main.locator('.health-current a[href="' + first + '"]').waitFor();
  assert.equal(await main.locator('.overview-reports a[href="' + otherReport + '"]').count(), 0);
  await page.reload();
  await main.locator('.health-current a[href="' + first + '"]').waitFor();
  assert.equal(await sites.inputValue(), domain);
  assert.equal(await page.locator('#project-link').innerText(), domain);
  assert.equal(await main.locator('.overview-reports a[href="' + otherReport + '"]').count(), 0);
  const unavailable = route => route.fulfill({ status: 503, json: { error: { message: 'Unavailable' } } });
  await page.route('**/api/domains', unavailable);
  await page.reload();
  await main.getByText('Could not load the site list.').waitFor();
  await main.locator('.health-current a[href="' + first + '"]').waitFor();
  assert.equal(await sites.inputValue(), domain);
  await page.unroute('**/api/domains', unavailable);
  await main.getByRole('button', { name: 'Retry', exact: true }).click();
  await main.getByText('Could not load the site list.').waitFor({ state: 'hidden' });
  await page.goto(base + '/#site=missing.example');
  await main.getByRole('heading', { name: 'No saved audits for missing.example' }).waitFor();
  assert.equal(await main.locator('.overview-reports a[href="' + otherReport + '"]').count(), 0);
  await sites.selectOption(alternate.hostname);
  await main.locator('.health-current a[href="' + otherReport + '"]').waitFor();
  const crawl = await audit({ website: fixture('/inventory'), crawl: true, recordText: true });
  await main.getByText('Schedule this crawl', { exact: true }).click();
  await main.getByRole('button', { name: 'Create schedule', exact: true }).click();
  await main.getByRole('button', { name: 'Scheduled', exact: true }).waitFor();

  await open('/sites', 'Sites');
  const portfolio = main.getByRole('region', { name: 'Site portfolio' });
  await portfolio.getByText(domain, { exact: true }).first().waitFor();
  await portfolio.getByText(alternate.hostname, { exact: true }).first().waitFor();
  await main.getByRole('searchbox', { name: 'Search domains' }).fill(alternate.hostname);
  await page.waitForFunction((value) => new URL(location.href).searchParams.get('q') === value, alternate.hostname);
  assert.equal(await portfolio.getByText(domain, { exact: true }).count(), 0);

  await open('/sites', 'Sites');
  await portfolio.getByRole('link', { name: domain, exact: true }).click();
  await main.getByRole('heading', { name: domain, exact: true }).waitFor();
  assert.equal(await main.getByRole('link', { name: 'Open report' }).getAttribute('href'), crawl);
  await page.getByRole('navigation', { name: 'Site sections' }).getByRole('link', { name: 'Audit history' }).click();
  await main.getByRole('heading', { name: 'Reports', exact: true }).waitFor();
  await main.locator(`a[href="${crawl}"]:visible`).first().waitFor();
  assert.equal(await main.locator(`a[href="${otherReport}"]`).count(), 0);
  await main.getByRole('link', { name: 'Compare last two audits' }).waitFor();
  await open(`/schedules?domain=${encodeURIComponent(domain)}`, 'Schedules');
  await main.getByRole('button', { name: /Pause schedule/ }).click();
  const resume = main.getByRole('button', { name: /Resume schedule/ });
  await resume.waitFor();
  assert(await resume.evaluate((button) => document.activeElement === button));
  await main.getByRole('button', { name: /Switch to weekly/ }).click();
  await main.getByRole('button', { name: /Switch to daily/ }).waitFor();
  await resume.click();
  await main.getByRole('button', { name: /Pause schedule/ }).waitFor();
  await main.getByText('Monitor one page instead').click();
  await main.getByLabel('Interval in minutes (15–720)').fill('15');
  await main.getByText(/192 requests per day/).waitFor();
  await main.getByRole('button', { name: 'Switch to page monitor' }).click();
  await main.getByText('Awaiting first check', { exact: false }).waitFor();
  await main.getByRole('button', { name: /Switch to daily crawl/ }).click();
  await main.getByRole('button', { name: /Switch to weekly/ }).waitFor();
  await open(`/history?domain=${encodeURIComponent(domain)}`, 'Reports');
  await main.getByRole('link', { name: 'Schedules for this domain' }).click();
  await page.waitForURL(base + '/schedules?domain=' + encodeURIComponent(domain));
  await main.getByRole('button', { name: /Pause schedule/ }).waitFor();

  await open(crawl, 'Audit report');
  for (const [label, expected] of [['Offline HTML', /SEO Audit Report/], ['JSON', /categoryResults/],
    ['Markdown', /# Sonjoo SEO Audit Report/], ['AI-readable text', /<sonjoo-seo-audit/]]) {
    await main.getByText('Export report', { exact: true }).click();
    const download = page.waitForEvent('download');
    await main.getByRole('link', { name: label, exact: true }).click();
    const file = await download;
    assert.equal(await file.failure(), null);
    assert.match(await readFile(await file.path(), 'utf8'), expected, label);
  }
  const { result: crawlResult } = await api('/api' + crawl);
  const schemaPresence = crawlResult.categoryResults
    .flatMap(({ results }) => results).find(({ ruleId }) => ruleId === 'schema-present');
  assert.equal(schemaPresence?.scoringRole, 'diagnostic');
  assert(!crawlResult.reportSummary.fixQueue.some(({ ruleId }) => ruleId === 'schema-present'));
  const errorBucket = main.locator('a[href="#crawl-explorer?statusClass=4xx"]');
  const errorCount = Number(await errorBucket.locator('strong').innerText());
  assert(errorCount > 0);
  await errorBucket.click();
  await main.locator('#crawl-active-filters').getByText('4xx Client error').waitFor();
  assert.equal((await api('/api' + crawl + '/crawl?statusClass=4xx')).total, errorCount);
  await tab('Summary').click();
  const failedRules = main.getByRole('link', { name: /Review [0-9]+ failed rules/ });
  const failedCount = await failedRules.innerText();
  await failedRules.click();
  assert.equal(await main.getByRole('combobox', { name: 'Status', exact: true }).inputValue(), 'fail');
  assert.match(await main.locator('#report-findings .report-list-count').innerText(), new RegExp('of ' + failedCount + ' (rules|\\d+ rules)|^' + failedCount + ' of '));
  const allChecks = main.locator('#report-findings');
  const brokenRule = allChecks.locator('.report-issue-row[href="#finding-links-broken-internal"]');
  await brokenRule.click();
  await allChecks.getByText('Validate fix', { exact: true }).waitFor();
  await main.getByRole('navigation', { name: 'Issue views' }).getByRole('link', { name: 'Prioritized fixes' }).click();
  await main.locator('#fix-links-broken-internal').waitFor();
  await open(crawl, 'Audit report');
  const brokenLinkFix = crawlResult.reportSummary.fixQueue.find(({ ruleId }) => ruleId === 'links-broken-internal');
  assert.equal(brokenLinkFix?.status, 'fail');
  await tab('Issues').click();
  await page.waitForURL(/#fix-queue$/);
  await main.locator('#fix-queue a[href="#fix-links-broken-internal"]').click();
  await page.waitForFunction(() => document.activeElement?.id === 'fix-links-broken-internal');
  await main.getByRole('heading', { name: 'Fix broken internal links', exact: true }).waitFor();
  const issueSearch = main.locator('#fix-queue input[type=search]');
  for (const term of ['404', '/inventory/missing', 'broken link']) {
    await issueSearch.fill(term);
    await main.locator('#fix-queue .report-issue-row[href="#fix-links-broken-internal"]').waitFor();
  }
  await issueSearch.clear();
  await main.getByText('Update each source link to a working internal URL', { exact: false }).waitFor();
  const pageEvidence = main.locator('#fix-queue .report-evidence-pages');
  await pageEvidence.getByRole('button', { name: 'Load page-level evidence' }).press('Enter');
  const evidenceList = pageEvidence.getByRole('list', { name: 'Page evidence' });
  await page.waitForFunction(() => document.activeElement?.matches('#fix-queue .report-page-results'));
  await page.keyboard.press('Tab');
  assert(await evidenceList.getByRole('link').first().evaluate((link) => document.activeElement === link));
  await main.getByRole('button', { name: 'Copy for writer or AI' }).waitFor();
  await main.getByRole('button', { name: 'Copy for writer or AI' }).click();
  const copy = main.getByRole('button', { name: 'Copy for writer or AI', disabled: false });
  await copy.focus();
  assert(await copy.evaluate((button) => document.activeElement === button));
  await page.setViewportSize({ width: 920, height: 900 });
  await main.getByRole('link', { name: 'Back to fixes' }).waitFor();
  assert(await main.getByRole('button', { name: 'Copy for writer or AI' })
    .evaluate((button) => document.activeElement === button), 'Narrowing the viewport preserves evidence focus');
  await page.setViewportSize({ width: 1360, height: 900 });
  await page.goto(`${base}${crawl}#finding-links-broken-internal`, { waitUntil: 'domcontentloaded' });
  const example = allChecks.getByRole('heading', { name: 'Evidence from one checked page' });
  const brokenRow = crawlResult.categoryResults.flatMap(category => category.results)
    .find(row => row.ruleId === 'links-broken-internal' && row.status === 'fail');
  // Both sources link to /missing. The first recorded example depends on crawl order.
  assert([fixture('/inventory/a'), fixture('/inventory/b')].includes(brokenRow.details.pageUrl));
  await example.locator('..').getByRole('link', { name: brokenRow.details.pageUrl, exact: true }).waitFor();
  for (const path of ['/inventory/a', '/inventory/b']) {
    await allChecks.locator('.report-page-results').getByRole('link', { name: fixture(path), exact: true }).waitFor();
  }
  const brokenTarget = allChecks.locator('.report-broken-targets').getByRole('link', { name: fixture('/inventory/missing'), exact: true });
  await brokenTarget.locator('..').getByText('HTTP 404', { exact: true }).waitFor();
  await main.getByRole('navigation', { name: 'Issue views' }).getByRole('link', { name: 'All checks' }).click();
  await main.getByRole('searchbox', { name: 'Search findings' }).fill('404');
  await brokenRule.waitFor();
  await main.getByRole('searchbox', { name: 'Search findings' }).fill('does not match any real finding');
  await main.getByRole('heading', { name: 'No findings match these filters' }).waitFor();
  await main.getByRole('button', { name: 'Reset filters', exact: true }).first().click();

  await tab('Pages').click();
  const inventory = main.getByRole('region', { name: 'Crawl URL inventory' });
  await inventory.waitFor();
  await main.getByRole('button', { name: 'Next URLs' }).click();
  await page.waitForFunction(() => document.getElementById('crawl-page-number')?.value === '2');
  await main.getByRole('button', { name: 'Previous URLs' }).click();
  await page.waitForFunction(() => document.getElementById('crawl-page-number')?.value === '1');
  await main.getByRole('button', { name: 'Filter URLs', exact: true }).click();
  await main.getByLabel('HTTP status', { exact: true }).fill('404');
  await main.getByLabel('Path contains', { exact: true }).fill('/inventory');
  await main.getByRole('button', { name: 'Apply filters' }).click();
  await main.locator('#crawl-active-filters').getByText('Path contains /inventory').waitFor();
  const missing = fixture('/inventory/missing');
  const crawlRow = inventory.locator(`a[data-crawl-url="${missing}"]`);
  await crawlRow.waitFor();
  await main.locator('#crawl-exports summary').click();
  const rowsCsv = await page.request.get(base + await main.getByRole('link', { name: 'URL rows CSV' }).getAttribute('href'));
  assert(rowsCsv.ok());
  assert.match(rowsCsv.headers()['content-type'], /^text\/csv/);
  assert((await rowsCsv.text()).includes(`${missing},404`));
  const inlinksCsv = await page.request.get(base + await main.getByRole('link', { name: 'HTTP error inlinks CSV' }).getAttribute('href'));
  assert((await inlinksCsv.text()).includes(`${fixture('/inventory/a')},${missing}`));
  await crawlRow.click();
  await page.waitForURL(/#crawl-url=/);
  await main.locator('#crawl-url-title').filter({ hasText: missing }).waitFor();
  await main.locator('#crawl-url-links summary').filter({ hasText: 'Internal inlinks' }).first().waitFor();
  assert(!await main.getByText('falsenull', { exact: true }).count());
  await main.getByRole('link', { name: 'Back to URL list' }).click();
  // On wide screens the row stays visible while the detail pane is open.
  await main.locator('#crawl-url-view').waitFor({ state: 'hidden' });
  await crawlRow.waitFor();
  assert(await crawlRow.evaluate((link) => document.activeElement === link), 'Back restores focus and the filtered URL list');
  const filteredCsv = await main.locator('#crawl-urls-csv').getAttribute('href');
  await page.reload();
  await crawlRow.waitFor();
  assert.equal(await main.locator('#crawl-urls-csv').getAttribute('href'), filteredCsv);
  await tab('Summary').click();
  await errorBucket.click();
  await main.locator('#crawl-active-filters').getByText('4xx Client error').waitFor();
  await page.goBack();
  await tab('Summary').waitFor();
  await page.goBack();
  await main.locator('#crawl-active-filters').getByText('Path contains /inventory').waitFor();
  assert.equal(await main.locator('#crawl-urls-csv').getAttribute('href'), filteredCsv);
  await page.goForward();
  await page.goForward();
  await main.locator('#crawl-active-filters').getByText('4xx Client error').waitFor();
  assert.equal(new URL(await main.locator('#crawl-urls-csv').getAttribute('href'), base).searchParams.get('statusClass'), '4xx');

  const newer = await audit({ website: fixture('/inventory'), crawl: true, recordText: true, limit: 3 });
  const errorHistory = main.locator('[data-widget=http] .metric-history');
  await errorHistory.locator('summary').press('Enter');
  assert.equal(await errorHistory.locator('svg').count(),0, 'Different crawl limits cannot form a trend');
  const earlier = errorHistory.locator('li').filter({ has:page.locator(`a[href="${crawl}"]`) });
  await earlier.getByText('Not comparable', {exact:false}).waitFor();
  const link = earlier.locator('a[href$="statusClass=4xx"]');
  assert.equal(await link.getAttribute('href'),crawl+'#crawl-explorer?statusClass=4xx');
  assert.equal(await link.getAttribute('target'),'_blank');
  const original = page.url();
  const [evidenceTab] = await Promise.all([page.waitForEvent('popup'),link.press('Enter')]);
  await evidenceTab.locator('#crawl-active-filters').getByText('4xx Client error').waitFor();
  await evidenceTab.close();
  assert.equal(page.url(),original);
  assert(await errorHistory.evaluate(node => node.open));
  await errorHistory.locator('summary').press('Enter');
  const compare = main.getByRole('combobox', { name: 'Baseline audit' });
  let archivePages = 0;
  const archive = async (route) => {
    const params = new URL(route.request().url()).searchParams;
    if (params.get('limit') !== '100' || !params.has('offset') || params.has('domain')) return route.fallback();
    if (params.get('offset') === '0') {
      const response = await route.fetch();
      const audits = await response.json();
      while (audits.length < 100) audits.push({ auditId: `fixture-${audits.length}`, domain: 'archive.example' });
      return route.fulfill({ response, json: audits });
    }
    archivePages++;
    if (archivePages === 1) return route.fulfill({ status: 503, json: { error: { message: 'Archive unavailable' } } });
    return route.fulfill({ json: [] });
  };
  await page.route('**/api/audits?*', archive);
  await page.goto(`${base}${newer}#audit-comparison`);
  const comparisonId = crawl.split('/').at(-1);
  await page.waitForFunction((id) => document.getElementById('audit-against')?.value === id, comparisonId);
  await main.getByText('Audit scope differs. Use matching scope and settings to verify changes.').waitFor();
  await main.getByText('Not comparable', { exact: true }).waitFor();
  const comparisonStatus = main.locator('#audit-comparison .sr-only[role="status"]');
  await comparisonStatus.getByText('Audit comparison ready.', { exact: true }).waitFor();
  const categories = main.getByRole('region', { name: 'Coverage by category' });
  await categories.locator('tbody tr').first().waitFor();
  assert.equal(await categories.locator('thead th').count(), 3);
  assert.doesNotMatch(await categories.innerText(), /Score|Difference/);
  const byRule = main.locator('summary').filter({ hasText: 'Affected URLs by rule' });
  await byRule.press('Enter');
  const changes = main.getByRole('region', {name:'Affected URLs by rule'});
  const findRule = main.getByRole('searchbox', {name:'Search rules',exact:true});
  await findRule.fill('links-broken-internal');
  await changes.getByText('Not comparable', {exact:true}).waitFor();
  assert.equal(await changes.locator('tbody tr').count(),1);
  for (const path of [crawl,newer]) assert.equal(await changes.locator(`a[href="${path}#finding-links-broken-internal"]`).count(),1);
  await changes.getByRole('button',{name:'Sort by Current'}).press('Enter');
  await changes.locator('th[aria-sort="descending"]').getByRole('button',{name:'Sort by Current'}).waitFor();
  const savedChanges = page.waitForEvent('download');
  await main.getByRole('button',{name:'Export comparison · JSON'}).click();
  const exportRows = JSON.parse(await readFile(await (await savedChanges).path(),'utf8'));
  assert.equal(exportRows.ruleChanges.length,1);
  assert.equal(exportRows.ruleChanges[0].change,'incompatible');
  assert.equal(exportRows.ruleChanges[0].percent,null);
  await findRule.clear();
  await byRule.press('Enter');
  await main.getByText('Findings by URL', { exact: true }).click();
  const pairs = main.getByRole('region', { name: 'Findings by URL' });
  await pairs.locator('tbody tr').first().waitFor();
  const findingTotals = main.locator('.finding-totals');
  const findingSummary = await findingTotals.innerText();
  assert.match(findingSummary, /New\s+\d+/);
  assert.match(findingSummary, /Persistent\s+[1-9]/);
  assert.match(findingSummary, /Resolved\s+\d+/);
  await main.getByLabel('Finding change').selectOption('persistent');
  await pairs.getByText('Persistent', { exact: true }).first().waitFor();
  assert(await pairs.locator('a[href*="#finding-"]').count() >= 2);
  assert.equal(await findingTotals.innerText(), findingSummary);
  assert.equal(archivePages, 0, 'Later archive pages are fetched on demand');
  await main.getByRole('button', { name: 'Load more reports', exact: true }).click();
  await main.getByRole('button', { name: 'Retry loading reports', exact: true }).click();
  assert.equal(await compare.inputValue(), comparisonId);
  await page.unroute('**/api/audits?*', archive);
  await compare.focus();
  await compare.selectOption(first.split('/').at(-1));
  await comparisonStatus.getByText('Audit comparison ready.', { exact: true }).waitFor();
  assert(await compare.evaluate((select) => document.activeElement === select));
  await page.goto(`${base}${newer}#crawl-comparison`);
  await main.getByRole('combobox', { name: 'Baseline crawl' }).selectOption(comparisonId);
  await main.locator('#crawl-changes').getByText(/Added URLs/, { exact: false }).first().waitFor();
  await main.locator('#crawl-comparison .sr-only[role="status"]')
    .getByText('Crawl comparison ready.', { exact: true }).waitFor();
  await main.getByText('Content changes by URL', { exact: true }).click();
  const contentRows = main.getByRole('region', { name: 'Matched page content' });
  await contentRows.getByText('Unchanged', { exact: true }).first().waitFor();
  await main.getByLabel('Order pages by').selectOption('text');
  await contentRows.getByRole('button', { name: 'Review content for ' + fixture('/inventory/a'), exact: true }).click();
  await main.locator('.comparison-samples').getByText(/فارسی/).first().waitFor();
  await main.getByRole('button', { name: 'Back to results', exact: true }).click();
  await main.getByLabel('Content filter').selectOption('lost');
  await main.getByText('No matches. Choose another filter or baseline.').waitFor();
  await main.getByText('Map authorized staging and production URLs', { exact: true }).click();
  await main.locator('#crawl-url-map').fill(missing + ' ' + missing);
  await main.getByRole('button', { name: 'Apply URL mapping' }).click();
  await main.getByText(/Only saved URLs are compared/).waitFor();
  const changedUrl = main.getByRole('region', { name: 'Changed URLs', exact: true })
    .locator(`a[href="#crawl-url=${encodeURIComponent(missing)}"]`);
  await changedUrl.press('Enter');
  await main.locator('#crawl-url-title').filter({ hasText: missing }).waitFor();

  const temporary = await audit({ website: fixture('/answers'), save: false, question: 'What is the return window?' });
  await main.locator('.report-record').getByText(/up to 15 minutes or until another audit starts/).waitFor();
  await main.getByText(/30 days from delivery/).first().waitFor();
  const saveButton = main.getByRole('button', { name: 'Save report', exact: true });
  await page.route('**/save', (route) => route.fulfill({ status: 503, json: { error: { message: 'Save unavailable' } } }), { times: 1 });
  await saveButton.click();
  await main.getByRole('alert').filter({ hasText: /Could not save this report/ }).waitFor();
  await saveButton.click();
  await page.waitForURL('**/audits/*');
  await main.getByRole('heading', { name: 'Audit report', level: 1 }).waitFor();
  const savedLater = new URL(page.url()).pathname;
  assert.notEqual(savedLater, temporary);
  assert.equal((await api('/api' + savedLater)).audit.auditId, savedLater.split('/').at(-1));

  const slow = fixture('/cancel-slow');
  await open('/run?' + new URLSearchParams({ url: slow, crawl: 'false', save: 'false' }), 'New audit');
  await submit();
  await main.getByRole('heading', { name: 'Audit in progress' }).waitFor();
  await main.locator('.activity-message').filter({ hasText: /Connecting to the website|Fetching the entry page/ }).waitFor();
  await main.locator('.activity-scan').waitFor();
  const firstElapsed = await main.locator('.activity-elapsed').textContent();
  await page.waitForFunction((initial) => document.querySelector('.activity-elapsed')?.textContent !== initial, firstElapsed);
  const details = main.locator('.activity-card details');
  assert(!await details.evaluate(node => node.open));
  await details.locator('summary').click();
  await main.getByText(/CPU · Sonjoo [0-9.]+%/).waitFor();
  await main.getByText(/Sonjoo (RSS|working set) .+ MiB.*Sampled peak/).waitFor();
  await page.emulateMedia({ reducedMotion: 'reduce' });
  assert.equal(await main.locator('.activity-scan').evaluate((node) => getComputedStyle(node, '::before').animationName), 'none');
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  const activeRunId = new URL(page.url()).searchParams.get('run');
  const liveRun = await api(`/api/runs/${activeRunId}`);
  assert.equal(liveRun.status, 'running');
  const samples = await page.evaluate(async run => {
    const { announceRun } = await import('/workbench/live.js');
    const reading = (sonjooPercent, processBytes) => {
      announceRun({ ...run, resources: {
        cpu: { sonjooPercent, browserPercent: null, combinedPercent: null },
        memory: { ...run.resources.memory, processBytes, peakSampledBytes: null },
      } });
      return document.querySelector('.activity-card details > .activity-counts').innerText;
    };
    const results = [reading(null, null), reading(0, null), reading(null, 1048576)];
    announceRun(run);
    return results;
  }, liveRun);
  assert.doesNotMatch(samples[0], /CPU|memory|MiB|unavailable/i);
  assert.match(samples[1], /CPU · Sonjoo 0% · 100% per core/);
  assert.doesNotMatch(samples[1], /memory|MiB|unavailable/i);
  assert.match(samples[2], /Sonjoo (RSS|working set) 1 MiB/);
  assert.doesNotMatch(samples[2], /CPU|Sampled peak|unavailable/);
  const blockedClear = await page.request.post(base + '/api/database/clear', { data: { confirm: true } });
  assert.equal(blockedClear.status(), 409);
  const cancelRequest = page.waitForRequest(request => request.method() === 'DELETE'
    && new URL(request.url()).pathname === '/api/runs/current');
  await main.getByRole('button', { name: 'Cancel audit', exact: true }).click();
  assert.equal(new URL((await cancelRequest).url()).searchParams.get('runId'), activeRunId);
  const cancel = main.getByRole('dialog');
  if (await cancel.isVisible()) await cancel.getByRole('button', { name: /Cancel audit|Confirm cancellation/ }).click();
  await main.getByRole('heading', { name: 'Audit cancelled' }).waitFor();
  assert(!await main.locator('.activity-elapsed').isVisible());
  assert(!await main.locator('.activity-scan').isVisible());
  await main.getByRole('link', { name: 'Reopen audit setup' }).click();
  await main.getByRole('heading', { name: 'New audit', level: 1 }).waitFor();
  await main.locator('#audit-address:enabled').waitFor();
  assert.equal(await main.getByLabel('Website URL').inputValue(), slow);

  await open('/run?mode=list&save=false', 'New audit');
  await main.getByLabel('Upload CSV').setInputFiles({ name: 'sample.csv', mimeType: 'text/csv',
    buffer: Buffer.from(`URL,Note\n${fixture('/inventory/a')},valid\nnot-a-url,invalid\n`) });
  await submit();
  const list = await report(true);
  await main.getByRole('link', { name: 'Audit again' }).click();
  await main.getByRole('heading', { name: 'New audit', level: 1 }).waitFor();
  await page.waitForFunction((url) => document.getElementById('audit-urls')?.value.includes(url), fixture('/inventory/a'));
  assert(await main.getByRole('radio', { name: 'URL list', exact: true }).isChecked());

  // An older HTTP snapshot cannot undo a completion received over the stream.
  let releaseSnapshot;
  let snapshotDelivered;
  const holdSnapshot = new Promise((resolve) => { releaseSnapshot = resolve; });
  const deliveredSnapshot = new Promise((resolve) => { snapshotDelivered = resolve; });
  const delayedSnapshot = async (route) => {
    if (route.request().method() !== 'GET' || route.request().url().endsWith('/current')) return route.fallback();
    const snapshot = await route.fetch();
    await holdSnapshot;
    await route.fulfill({ response: snapshot });
    snapshotDelivered();
  };
  await page.route(/\/api\/runs\/[a-z0-9-]+$/, delayedSnapshot);
  const directRun = await page.request.post(base + '/api/runs', { data: { url: slow, crawl: false } });
  assert.equal(directRun.status(), 202);
  const { runId: directRunId } = await directRun.json();
  await open('/activity?' + new URLSearchParams({ run: directRunId }), 'Activity');
  try {
    await main.getByRole('link', { name: 'Open report', exact: true }).waitFor({ timeout: 35000 });
  } finally {
    releaseSnapshot();
  }
  await deliveredSnapshot;
  assert(await main.getByRole('link', { name: 'Open report', exact: true }).isVisible());
  await page.unroute(/\/api\/runs\/[a-z0-9-]+$/, delayedSnapshot);

  // A transient stream failure reconnects, and a second tab's quick audit still updates Overview.
  // Close Activity's stream before intercepting the first Overview connection.
  await page.goto('about:blank');
  const events = base + '/api/events';
  // Keep interception enabled until Overview's lazy modules and the new stream have loaded.
  let interrupted = false;
  const interruptStream = route => {
    if (interrupted) return route.continue();
    interrupted = true;
    return route.abort('connectionreset');
  };
  await page.route(events, interruptStream);
  const [failedStream, reconnected] = await Promise.all([
    page.waitForEvent('requestfailed', { predicate: request => request.url() === events, timeout: 12000 }),
    page.waitForResponse(events, { timeout: 12000 }),
    open('/', 'Audit overview'),
  ]);
  await page.unroute(events, interruptStream);
  assert.notEqual(failedStream, reconnected.request());
  assert.equal(reconnected.status(), 200);
  const otherTab = await context.newPage();
  await otherTab.goto(base + '/run');
  const latest = fixture('/rich');
  const started = await otherTab.evaluate(async (url) => {
    const response = await fetch('/api/runs', { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url, save: true, categories: ['core'] }) });
    return response.status;
  }, latest);
  assert.equal(started, 202);
  await page.bringToFront();
  await main.getByRole('link', { name: latest, exact: true }).waitFor();
  assert(!await main.getByText(/falsefalse/).count());
  await otherTab.close();
  await open(list, 'Report unavailable');

  await page.setViewportSize({ width: 320, height: 780 });
  async function compactTable(selector) {
    const table = main.locator(selector);
    await table.waitFor();
    assert(await table.evaluate((element) => element.parentElement.scrollWidth <= element.parentElement.clientWidth),
      `${selector} fits without horizontal scrolling`);
  }
  await open('/', 'Audit overview');
  await compactTable('.overview-reports table');
  await open('/sites', 'Sites');
  await compactTable('.lib-sites-table');
  assert(await main.getByRole('link', { name: `New audit for ${domain}`, exact: true }).isVisible());
  await page.goto(`${base}${newer}#crawl-explorer`);
  const crawlTable = main.locator('#crawl-table');
  await crawlTable.waitFor();
  assert(await crawlTable.evaluate((table) =>
    document.documentElement.scrollWidth <= innerWidth && table.parentElement.clientWidth <= innerWidth),
  'The page inventory contains horizontal scrolling inside the table');
  await page.goto(`${base}${newer}#finding-unavailable-in-fixture`);
  await main.getByText('This finding is unavailable in this report. Choose a rule below.').waitFor();
  await page.goto(`${base}${newer}#report-findings`);
  const mobileFilters = main.locator('#report-findings').getByRole('button', { name: /^Filters/ });
  assert.equal(await mobileFilters.getAttribute('aria-expanded'), 'false');
  await main.getByRole('searchbox', { name: 'Search findings' }).waitFor();
  await mobileFilters.press('Enter');
  await main.getByRole('combobox', { name: 'Status', exact: true }).selectOption('fail');
  await mobileFilters.press('Space');
  assert.match(await mobileFilters.innerText(), /\(1\)/);
  await mobileFilters.press('Enter');
  await main.getByRole('combobox', { name: 'Status', exact: true }).selectOption('all');
  await main.getByRole('button', { name: 'Next rules' }).press('Enter');
  assert(await main.getByRole('region', { name: 'Rules', exact: true }).getByRole('link').first()
    .evaluate((link) => document.activeElement === link), 'Paging focuses the first newly shown rule');
  await open('/history', 'Reports');
  const reportsTable = main.getByRole('table', { name: 'Saved audits', exact: true });
  await reportsTable.getByRole('columnheader', { name: 'Scoring model', exact: true }).waitFor();
  assert(await reportsTable.evaluate((table) => table.parentElement.scrollWidth <= table.parentElement.clientWidth),
    'The mobile report list shows check counts without horizontal scrolling');
  await page.goto(`${base}${newer}#fix-queue`);
  const priorityFix = main.getByRole('region', { name: 'Priority fixes' }).getByRole('link').first();
  await priorityFix.waitFor();
  assert(await priorityFix.evaluate(link => link.getBoundingClientRect().top < innerHeight),
    'The first prioritized repair is visible without scrolling past mobile filters');
  await priorityFix.click();
  const backToFixes = main.getByRole('link', { name: 'Back to fixes' });
  await backToFixes.waitFor();
  assert(!await priorityFix.isVisible());
  assert(await page.evaluate(() => document.activeElement.matches('.report-inspector h3')));
  await backToFixes.click();
  await priorityFix.waitFor();
  assert(await priorityFix.evaluate((link) => document.activeElement === link), 'Back restores focus to the selected fix');

  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    for (const [hash, heading] of [['fix-queue', 'Prioritized fixes'], ['report-findings', 'All checks'],
      ['crawl-explorer', 'Crawl Explorer'], ['audit-comparison', 'Compare audits']]) {
      await page.goto(`${base}${newer}#${hash}`);
      await main.getByRole('heading', { name: heading, exact: true }).waitFor();
      await page.waitForFunction(() => !document.querySelector('.report-section:not([hidden])[aria-busy="true"]'));
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${scheme}: ${hash} fits`);
      const violations = await page.evaluate(async () => {
        const result = await axe.run(document, { runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] } });
        return result.violations.map(({ id, nodes }) => `${id}: ${nodes.map(({ target }) => target.join(' ')).join(', ')}`);
      });
      assert.deepEqual(violations, [], `${scheme}: accessible ${hash}`);
    }
  }

  const auditsBeforeClear = await api('/api/audits');
  assert(auditsBeforeClear.length > 0);
  assert((await api('/api/schedules')).length > 0);
  const unconfirmed = await page.request.post(base + '/api/database/clear', { data: { confirm: false } });
  assert.equal(unconfirmed.status(), 400);
  await open('/settings', 'Settings');
  const clearDatabase = main.getByRole('button', { name: 'Clear local database', exact: true });
  const confirmation = main.getByRole('dialog', { name: 'Delete local data?' });
  await page.evaluate(() => {
    localStorage.setItem('sonjoo.ga4.test', 'private');
    localStorage.setItem('sonjoo.rank.test', 'private');
    localStorage.setItem('sonjoo.inventory.segments.test', 'private');
    localStorage.setItem('other.preference', 'keep');
    sessionStorage.setItem('sonjoo.lab.test', 'private');
  });
  await clearDatabase.press('Enter');
  assert(await confirmation.getByRole('button', { name: 'Cancel' }).evaluate((button) => document.activeElement === button));
  await page.keyboard.press('Escape');
  await confirmation.waitFor({ state: 'hidden' });
  assert(await clearDatabase.evaluate((button) => document.activeElement === button));
  assert.deepEqual(await api('/api/audits'), auditsBeforeClear);
  assert.equal(await page.evaluate(() => localStorage.getItem('sonjoo.ga4.test')), 'private');
  await clearDatabase.click();
  await confirmation.getByRole('button', { name: 'Delete local data' }).click();
  await main.getByText('Local database cleared.', { exact: true }).waitFor();
  assert.deepEqual(await page.evaluate(() => [
    localStorage.getItem('sonjoo.ga4.test'), localStorage.getItem('sonjoo.rank.test'),
    localStorage.getItem('sonjoo.inventory.segments.test'), sessionStorage.getItem('sonjoo.lab.test'),
    localStorage.getItem('other.preference'),
  ]), [null, null, null, null, 'keep']);
  for (const endpoint of ['/api/audits', '/api/schedules', '/api/domains']) {
    assert.deepEqual(await api(endpoint), [], endpoint);
  }
  await open('/audits/' + auditsBeforeClear[0].auditId, 'Report unavailable');
  await audit();
  assert.equal((await api('/api/audits')).length, 1, 'The same database can save a new audit after clearing.');

  assert.deepEqual(errors, [], 'No route errors in the rebuilt workspace');
  await context.close();
} finally {
  await browser.close();
}

console.log('Rebuilt workspace, real audit runs, reporting, scheduling, recovery, and cross-tab updates checked.');
