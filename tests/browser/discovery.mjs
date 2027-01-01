import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const target = process.env.DISCOVERY_URL;
assert(base && target, 'Start the dashboard and the URL discovery fixture first');
const fixture = (path) => new URL(path, target).href;
const staticUrl = fixture('/discovery/static?a=1&b=2');
const sitemapUrl = fixture('/discovery/sitemap-only');
const jsUrl = fixture('/discovery/javascript');
const googleOnly = fixture('/discovery/google-only?a=1&b=2');
const sharedUrl = fixture('/discovery/shared');
const blockedUrl = fixture('/discovery/robots');
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1360, height: 900 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.setDefaultTimeout(15000);
  const main = page.locator('main');
  const sitemaps = main.getByRole('checkbox', { name: 'Discover URLs from XML sitemaps' });
  const render = main.getByRole('checkbox', { name: 'Render with Chromium' });
  const limit = main.getByRole('spinbutton', { name: 'Page limit', exact: true });
  const raiseLimit = main.getByRole('link', { name: 'Set a higher page limit' });
  const options = async () => {
    await page.goto(base + '/run?' + new URLSearchParams({ url: target, timeout: '5000' }));
    await main.getByRole('heading', { name: 'New audit', level: 1 }).waitFor();
  };
  const submit = async ({ enabled, pageLimit, standalone = false }) => {
    const { temporaryRunId } = await (await page.request.get(base + '/api/runs/current')).json();
    const sent = page.waitForResponse((response) =>
      response.url() === base + '/api/runs' && response.request().method() === 'POST');
    await main.getByRole('button', { name: 'Run audit', exact: true }).click();
    if (temporaryRunId) {
      await main.getByRole('dialog', { name: 'Replace the unsaved report?' })
        .getByRole('button', { name: 'Replace and run' }).click();
    }
    const response = await sent;
    assert.equal(response.request().headers()['x-sonjoo-temporary'], temporaryRunId ?? 'none');
    assert.equal(response.status(), 202);
    const { crawl, discoverSitemaps, measureCwv, maxPages } = response.request().postDataJSON();
    if (standalone) {
      assert.equal(response.request().postDataJSON().sitemapOnly, true);
      assert.equal(discoverSitemaps, undefined);
      assert.equal(crawl, true);
      assert.equal(maxPages, pageLimit);
    } else assert.deepEqual({ crawl, discoverSitemaps, measureCwv, maxPages }, {
      crawl: true, discoverSitemaps: enabled, measureCwv: enabled, maxPages: pageLimit,
    });
    await page.waitForURL('**/audits/*', { timeout: 50000 });
    await main.getByRole('heading', { name: 'Audit report', level: 1 }).waitFor();
    const path = new URL(page.url()).pathname;
    const report = await page.request.get(base + '/api' + path);
    assert(report.ok());
    return { path, result: (await report.json()).result };
  };
  const openCrawl = async () => {
    if (page.viewportSize().width <= 920) {
      await main.getByRole('combobox', { name: 'Report section', exact: true }).selectOption({ label: 'Pages' });
    } else {
      await page.getByRole('navigation', { name: 'Report sections' }).getByRole('link', { name: 'Pages', exact: true }).click();
    }
    const region = main.getByRole('region', { name: 'Crawl URL inventory' });
    await region.waitFor();
    return region;
  };
  const discoveryCoverage = main.getByRole('region', { name: 'URL discovery coverage' });
  const counts = (eligible, measured, unmeasured) => ({ eligible, measured, unmeasured });

  await options();
  await main.getByRole('radio', { name: 'Single page', exact: true }).check();
  assert.equal(await limit.isVisible(), false);
  await main.getByText('One page', { exact: true }).waitFor();
  assert.equal(await sitemaps.isVisible(), false, 'Single-page audits do not offer sitemap discovery');
  await main.getByRole('radio', { name: 'URL list', exact: true }).check();
  assert.equal(await sitemaps.isVisible(), false, 'Imported URLs keep explicit list scope');
  await main.getByRole('radio', { name: 'Website crawl', exact: true }).check();
  await page.waitForFunction(() => document.getElementById('audit-page-limit')?.value === '50');
  assert.equal(await limit.inputValue(), '50');
  await main.getByText('You can raise this default for free.').waitFor();
  await main.getByText('Up to 50 pages', { exact: true }).waitFor();
  assert.equal(await sitemaps.isChecked(), true);
  assert.equal(await render.isChecked(), true);
  const mobile = main.getByRole('checkbox', { name: /Mobile parity/ });
  const attempts = main.getByRole('spinbutton', { name: 'Mobile attempts' });
  const allPages = main.getByRole('checkbox', { name: 'All eligible pages' });
  assert.equal(await mobile.isChecked(), false);
  await mobile.check();
  assert.equal(await attempts.inputValue(), '25');
  await attempts.fill('30');
  await allPages.check();
  assert.equal(await attempts.isVisible(), false);
  await allPages.uncheck();
  assert.equal(await attempts.inputValue(), '30');
  await mobile.uncheck();
  assert.equal(await attempts.isVisible(), false);
  await sitemaps.uncheck();
  await render.uncheck();
  await limit.fill('5000000');
  await main.getByText('Up to 5000000 pages', { exact: true }).waitFor();
  const baseline = await submit({ enabled: false, pageLimit: 5000000 });
  assert.equal(baseline.result.extras.crawl.diagnostics.maxPages, 5000000);
  assert.equal(baseline.result.extras.crawl.diagnostics.stopReason, 'frontier-exhausted');
  await main.getByText('Collection details', { exact: true }).click();
  await main.getByText('Page budget 5000000', { exact: false }).waitFor();
  assert.equal(await raiseLimit.count(), 0);
  assert.deepEqual(baseline.result.coverage.pages.sort(), [target, staticUrl].sort());
  await openCrawl();
  assert.equal(await discoveryCoverage.isVisible(), false);

  await options();
  await main.getByText('Up to 50 pages', { exact: true }).waitFor();
  await sitemaps.uncheck();
  await render.uncheck();
  await limit.fill('2');
  const exact = await submit({ enabled: false, pageLimit: 2 });
  assert.equal(exact.result.extras.crawl.diagnostics.stopReason, 'frontier-exhausted');
  await main.getByText('Customize summary', { exact: true }).waitFor();
  assert.equal(await raiseLimit.count(), 0, 'Reaching the limit with an empty queue is not a page-limit stop');
  await page.route(base + '/api' + exact.path, async route => {
    const report = await (await route.fetch()).json();
    report.result.extras.crawl.diagnostics.stopReason = 'deadline';
    await route.fulfill({ json: report });
  }, { times: 1 });
  await page.reload();
  await main.getByText('Crawl time limit reached. Pages attempted: 2 of 2.', { exact: true }).waitFor();
  assert.equal(await raiseLimit.count(), 0);

  await options();
  await main.getByRole('radio', { name: 'Website crawl', exact: true }).check();
  await sitemaps.check();
  await render.check();
  await limit.fill('1');
  await main.getByText('Up to 1 page', { exact: true }).waitFor();
  const capped = await submit({ enabled: true, pageLimit: 1 });
  assert.equal(capped.result.extras.crawl.diagnostics.stopReason, 'page-limit');
  await main.getByText('Page limit reached. More URLs remain. Pages attempted: 1 of 1.').waitFor();
  assert.equal(await raiseLimit.getAttribute('href'), await main.getByRole('link', { name: 'Audit again' }).getAttribute('href'));
  await raiseLimit.click();
  await main.locator('#audit-profile option[value="recorded"]').waitFor({ state: 'attached' });
  assert.equal(await limit.inputValue(), '1', 'A higher budget requires an explicit edit before starting');
  await page.goBack();
  assert.deepEqual(capped.result.coverage.pages, [target]);
  assert.deepEqual(capped.result.coverage.discovery.bySource.sitemap, counts(3, 0, 3));
  assert.deepEqual(capped.result.coverage.discovery.bySource.javascript, counts(2, 0, 2));
  const limitedInventory = await openCrawl();
  await discoveryCoverage.getByRole('row', { name: 'Unique URLs 4 0 4', exact: true }).waitFor();
  const pending = limitedInventory.getByRole('row').filter({ has: page.getByRole('link', { name: sitemapUrl, exact: true }) });
  await pending.getByText('Not fetched', { exact: true }).first().waitFor();
  await page.setViewportSize({ width: 320, height: 780 });
  const pendingHttp = pending.locator('[data-column="status"]');
  await pendingHttp.getByText('—', { exact: true }).waitFor();
  assert.equal(await pendingHttp.locator('.sr-only').textContent(), 'Not fetched');
  await pending.locator('[data-column="indexability"]').getByText('Not fetched', { exact: true }).waitFor();
  await page.setViewportSize({ width: 1360, height: 900 });

  await main.getByRole('link', { name: 'Audit again' }).click();
  await main.getByRole('heading', { name: 'New audit', level: 1 }).waitFor();
  assert(await main.getByRole('radio', { name: 'Website crawl', exact: true }).isChecked());
  if (!await sitemaps.isVisible()) await main.getByText('Checks and collection', { exact: true }).click();
  assert(await sitemaps.isChecked(), 'Rerun retains sitemap discovery');
  assert(await render.isChecked(), 'Rerun retains Chromium rendering');
  assert.equal(await limit.inputValue(), '1');
  await limit.fill('5000000');
  const connection = base + '/api/search-console';
  const googleRequests = [];
  page.on('request', request => {
    if (request.url() === connection || new URL(request.url()).hostname.endsWith('googleapis.com')) googleRequests.push(request.url());
  });
  assert(await main.getByRole('radio', { name: 'Without Search Console' }).isChecked());
  await main.getByRole('radio', { name: 'Import CSV' }).check();
  await main.getByRole('link', { name: 'CSV file', exact: true }).waitFor();
  const pages = main.getByLabel('Pages.csv', { exact: true });
  const submitPages = main.getByRole('button', { name: 'Run audit', exact: true });
  await pages.setInputFiles({ name: 'Queries.csv', mimeType: 'text/csv',
    buffer: Buffer.from('Top queries,Clicks,Impressions,CTR,Position\nquery,2,8,25%,4') });
  await submitPages.click();
  await main.getByText(/Choose Pages.csv from/).waitFor();
  assert(await pages.evaluate(input => input === document.activeElement));
  assert.equal(await pages.getAttribute('aria-invalid'), 'true');
  await pages.setInputFiles({ name: 'Pages.csv', mimeType: 'text/csv',
    buffer: Buffer.from('Top pages,Clicks,Impressions,CTR,Position\n' + jsUrl + ',2,8,25%,4\n' + googleOnly + ',1,10,10%,3') });
  assert(await main.locator('#audit-input-error').isHidden());
  await main.locator('#audit-text').check();
  const full = await submit({ enabled: true, pageLimit: 5000000 });
  assert.deepEqual(full.result.coverage.pages.sort(), [target, staticUrl, sitemapUrl, jsUrl, sharedUrl].sort());
  assert.deepEqual(full.result.coverage.discovery.bySource.sitemap, counts(3, 3, 0));
  assert.deepEqual(full.result.coverage.discovery.bySource.javascript, counts(2, 2, 0));
  const crawlResponse = await page.request.get(base + '/api' + full.path + '/crawl?limit=200');
  assert(crawlResponse.ok());
  const rows = new Map((await crawlResponse.json()).rows.map((row) => [row.url, row]));
  assert.deepEqual(rows.get(staticUrl).sources.sort(), ['link', 'sitemap']);
  assert.deepEqual(rows.get(sitemapUrl).sources, ['sitemap']);
  assert.deepEqual(rows.get(jsUrl).sources, ['javascript']);
  assert.deepEqual(rows.get(sharedUrl).sources.sort(), ['javascript', 'sitemap']);
  assert.equal(rows.get(blockedUrl).indexability, 'robots-blocked');
  assert.equal(rows.get(blockedUrl).measurement, 'robots-blocked');
  assert.equal(rows.get(fixture('/discovery/unfollowed')).indexability, 'not-fetched');
  for (const resource of ['/image.png', '/discovery/script.js', '/discovery/guide.pdf', '/discovery/other-host']) {
    assert.equal(rows.has(fixture(resource)), false, resource);
  }

  // Reload the saved report through the normal dashboard route.
  await page.goto(base + full.path);
  await main.getByRole('heading', { name: 'Audit report', level: 1 }).waitFor();
  assert.deepEqual(googleRequests, []);
  await page.goto(base + full.path + '#fix-queue');
  await main.getByRole('searchbox', { name: 'Search prioritized issues' }).fill('robots.txt');
  await main.locator('.report-issue-row[href="#fix-crawl-robots-blocked"]').click();
  await main.getByRole('heading', { name: 'Blocked by robots.txt', exact: true }).waitFor();
  await main.getByRole('link', { name: 'View blocked URLs' }).click();
  await main.locator(`a[data-crawl-url="${blockedUrl}"]`).waitFor();
  assert.equal(await main.locator(`a[data-crawl-url="${staticUrl}"]`).count(), 0);
  const tab = page.getByRole('navigation', { name: 'Report sections' }).getByRole('link', { name: 'Search Console', exact: true });
  await tab.click();
  const metrics = main.getByRole('region', { name: 'Search performance by page' });
  await metrics.getByRole('cell', { name: '25%' }).waitFor();
  assert.equal(await metrics.getByRole('row').filter({ hasText: jsUrl }).count(), 1);
  await metrics.getByRole('link', { name: 'View details for ' + blockedUrl, exact: true }).waitFor();
  assert.equal(await main.locator('#search-console input[type=file], #google-client, #google-pages').count(), 0);
  assert(!JSON.stringify(full.result).includes('Top pages,Clicks'));
  const filter = main.getByRole('searchbox', { name: 'Filter by URL' });
  const match = main.getByRole('combobox', { name: 'Filter by page match' });
  const sort = main.getByRole('combobox', { name: 'Sort pages by' });
  await sort.selectOption({ label: 'Most impressions' });
  const volumes = metrics.locator('tbody meter');
  assert.deepEqual(await volumes.evaluateAll(nodes => nodes.map(n => [n.value, n.max])), [[10, 10], [8, 10]]);
  assert((await metrics.locator('tbody tr').first().innerText()).includes(googleOnly));
  await match.selectOption('unmatched');
  await filter.fill('google-only');
  await page.reload();
  await metrics.getByRole('button', { name: 'Audit URL ' + googleOnly, exact: true }).waitFor();
  assert.equal(await sort.inputValue(), '7');
  assert.equal(await filter.inputValue(), 'google-only');
  assert.equal(await match.inputValue(), 'unmatched');
  assert.equal(await metrics.getByRole('link').count(), 0);
  await main.locator('.google-filters').getByRole('button', { name: 'Clear filters' }).click();
  assert.equal(await filter.inputValue(), '');
  assert.equal(await match.inputValue(), '');
  assert.equal(await sort.inputValue(), '7', 'Clearing the filters preserves sorting');
  assert(await filter.evaluate(node => document.activeElement === node));
  await match.selectOption('matched');
  await filter.fill('static');
  await filter.fill('');
  await match.selectOption('');
  for (const url of [jsUrl, staticUrl]) {
    await filter.fill(url);
    const issues = metrics.getByRole('link', { name: 'View issues for ' + url, exact: true });
    await issues.press('Enter');
    await main.getByRole('heading', { name: url, exact: true }).waitFor();
    await page.waitForFunction(() => document.activeElement.id === 'crawl-url-findings-title');
    assert.equal(await tab.getAttribute('aria-current'), 'location');
    await main.getByRole('link', { name: 'Back to Search Console' }).click();
    // The underlying table is visible throughout the modal transition. Wait for focus restoration.
    await issues.and(page.locator(':focus')).waitFor();
    assert.equal(await filter.inputValue(), url);
    assert(await issues.evaluate(link => link === document.activeElement));
  }
  await filter.fill(googleOnly);
  assert.equal(await metrics.getByRole('link').count(), 0);
  const auditUrl = metrics.getByRole('button', { name: 'Audit URL ' + googleOnly, exact: true });
  await page.route(base + '/api/runs', route => route.fulfill({
    status: 409, json: { error: { message: 'An audit is already running.' } },
  }), { times: 1 });
  await auditUrl.click();
  await metrics.getByRole('link', { name: 'View activity' }).waitFor();
  const single = page.waitForRequest(base + '/api/runs');
  await auditUrl.click();
  assert.deepEqual((await single).postDataJSON(), { url: googleOnly, crawl: false, save: true });
  await page.waitForURL(url => url.pathname.startsWith('/audits/') && url.pathname !== full.path, { timeout: 50000 });
  const audited = await page.request.get(base + '/api' + new URL(page.url()).pathname);
  assert.equal((await audited.json()).result.url, googleOnly);
  await page.goto(base + full.path);
  const inventory = await openCrawl();
  await discoveryCoverage.getByRole('row', { name: 'Unique URLs 4 4 0', exact: true }).waitFor();
  await main.getByText('Google data and local files', { exact: true }).click();
  const evidence = main.locator('#crawl-evidence');
  await evidence.locator(':scope > summary').click();
  await evidence.getByRole('cell', { name: '0.25', exact: true }).waitFor();
  assert.equal(await evidence.locator('#evidence-batch option').count(), 1);
  assert.equal(await evidence.getByRole('row').filter({ hasText: jsUrl }).count(), 1);
  assert.equal(await evidence.locator('#google-pages, #google-client').count(), 0);
  await evidence.getByText('Import a CSV or URL list').click();
  await evidence.getByLabel('Evidence source').fill('Analytics');
  await evidence.getByLabel('Observation date').fill('2026-01-02');
  await evidence.getByLabel('Load local file').setInputFiles({
    name: 'traffic.csv', mimeType: 'text/csv', buffer: Buffer.from('url,visits\n' + jsUrl + '?utm_source=test,421789\nbad,17'),
  });
  await evidence.getByText('Review the data before importing.').waitFor();
  await page.route('**/evidence?batch=*', route => route.fulfill({ status: 503, json: {} }), { times: 1 });
  await evidence.getByRole('button', { name: 'Import evidence' }).click();
  await evidence.getByText(/was saved, but the results/).waitFor();
  await evidence.getByRole('button', { name: 'Reload results' }).click();
  await page.waitForFunction(() => /^Import #\d+ saved/.test(document.activeElement.textContent));
  await evidence.getByRole('cell', { name: '421789', exact: true }).waitFor();
  await evidence.getByRole('cell', { name: 'invalid', exact: true }).waitFor();
  await evidence.getByLabel('Evidence source').fill('Editorial list');
  await evidence.getByLabel('Observation date').fill('2026-01-03');
  await evidence.getByLabel('Format', { exact: true }).selectOption('list');
  await evidence.getByLabel('Paste or review data').fill(jsUrl + '\n' + sitemapUrl);
  await evidence.getByRole('button', { name: 'Import evidence' }).click();
  await evidence.getByText('matched (2)', { exact: true }).last().waitFor();
  const baselineId = await evidence.getByLabel('Compare with').locator('option', { hasText: 'Analytics' }).getAttribute('value');
  await evidence.getByLabel('Compare with').selectOption(baselineId);
  await evidence.getByLabel('Search evidence').fill('421789');
  await evidence.getByRole('button', { name: 'Apply selection' }).click();
  await evidence.getByRole('columnheader', { name: 'Previous Value: visits' }).waitFor();
  await evidence.getByRole('link', { name: jsUrl, exact: true }).waitFor();
  assert.equal(await evidence.locator('tbody tr').count(), 1);
  const joined = await page.request.get(new URL(await evidence.getByRole('link', { name: 'Evidence CSV' }).getAttribute('href'), base).href);
  assert(joined.ok());
  assert.match(await joined.text(), /Editorial list,2026-01-03,.*Analytics,2026-01-02,.*matched,.*421789/);

  await evidence.getByText('Manual disavow export').click();
  const links = evidence.getByLabel('One URL, domain: directive or # comment per line');
  const preview = evidence.getByRole('button', { name: 'Preview disavow.txt' });
  const disavowDownload = evidence.getByRole('button', { name: 'Download disavow.txt' });
  await links.fill('https://BAD.org:443/a\nhttps://bad.org/a');
  await preview.press('Enter');
  await disavowDownload.waitFor();
  assert.equal(await evidence.locator('pre').textContent(), 'https://bad.org/a\n');
  assert.doesNotMatch(await evidence.locator('pre').locator('..').innerText(), /false/);
  await links.fill('domain:bad.org/path');
  assert.equal(await disavowDownload.count(), 0);
  await preview.click();
  await evidence.getByText('Rejected lines · 1').waitFor();
  assert.equal(await disavowDownload.count(), 0);

  await evidence.locator(':scope > summary').click();
  await main.getByRole('button', { name: 'Filter URLs', exact: true }).click();
  await main.locator('#crawl-source').selectOption('javascript');
  await main.getByRole('button', { name: 'Apply filters' }).click();
  const jsLink = inventory.getByRole('link', { name: jsUrl, exact: true });
  await jsLink.waitFor();
  await inventory.getByRole('link', { name: sitemapUrl, exact: true }).waitFor({ state: 'hidden' });
  await jsLink.click();
  await main.getByRole('heading', { name: jsUrl, exact: true }).waitFor();
  const inlinks = main.getByRole('region', { name: 'Internal inlinks' });
  await inlinks.getByRole('link', { name: target, exact: true }).waitFor();
  await inlinks.getByRole('cell', { name: 'JavaScript only', exact: true }).waitFor();
  await main.getByRole('link', { name: 'Back to URL list' }).click();
  const download = page.waitForEvent('download');
  await main.locator('#crawl-exports summary').click();
  await main.getByRole('link', { name: 'URL rows CSV' }).click();
  const csv = await download;
  assert.equal(await csv.failure(), null);
  const content = await readFile(await csv.path(), 'utf8');
  assert.match(content, /\/discovery\/javascript,200/);
  assert(!content.includes(sitemapUrl), 'CSV keeps the selected discovery filter');
  await page.setViewportSize({ width: 390, height: 844 });
  await discoveryCoverage.getByRole('row', { name: 'Unique URLs 4 4 0', exact: true }).waitFor();
  const viewport = await page.evaluate(() => ({
    width: innerWidth, documentWidth: document.documentElement.scrollWidth,
    sections: [...document.querySelectorAll('main, .report-body, .investigation-crawl, #crawl-list-view, .investigation-results, #crawl-table-wrap, #crawl-filter-panel, #crawl-exports, .inventory-controls-bar')]
      .map((element) => ({ element: element.id || element.className, width: element.clientWidth, right: element.getBoundingClientRect().right })),
  }));
  assert(viewport.documentWidth <= viewport.width, JSON.stringify(viewport));
  await options();
  await main.getByRole('radio', { name: 'XML sitemap', exact: true }).check();
  await main.getByRole('textbox', { name: 'Website URL' }).fill(fixture('/sitemap.xml'));
  await render.uncheck();
  await limit.fill('8');
  const standalone = await submit({ standalone: true, pageLimit: 8 });
  assert.deepEqual(standalone.result.coverage.pages.sort(), [staticUrl, sitemapUrl, sharedUrl].sort());
  assert.equal(standalone.result.coverage.discovery.sitemap.isIndex, true);
  assert.equal(standalone.result.extras.crawl.sitemapAudit.linkReachability, 'not-assessed');
  await openCrawl();
  await main.locator('#crawl-exports summary').click();
  await main.getByLabel('Exclude sitemap paths').fill('/discovery/shared');
  for (const name of ['XML sitemap ZIP', 'Image sitemap ZIP']) {
    const href = await main.getByRole('link', { name, exact: true }).getAttribute('href');
    assert.equal(new URL(href, base).searchParams.get('exclude'), '/discovery/shared');
    const zip = await page.request.get(new URL(href, base).href);
    assert.equal(zip.headers()['content-type'], 'application/zip');
    const data = (await zip.body()).toString();
    assert(data.includes('coverage.json'));
    assert(!data.includes(sharedUrl));
    if (name === 'XML sitemap ZIP') assert(data.includes(sitemapUrl));
  }
  await main.getByRole('link', { name: 'Audit again' }).click();
  await page.waitForFunction(() => document.getElementById('audit-address')?.disabled === false
    && document.getElementById('audit-page-limit')?.value === '8');
  assert(await main.getByRole('radio', { name: 'XML sitemap', exact: true }).isChecked());
  assert.equal(await main.getByRole('textbox', { name: 'Website URL' }).inputValue(), fixture('/sitemap.xml'));
  await limit.fill('1');
  const repeated = await submit({ standalone: true, pageLimit: 1 });
  assert.equal(repeated.result.coverage.discovery.bySource.sitemap.unmeasured, 2);
  // A single page without a saved crawl must work too, including saving later.
  await options();
  await main.getByRole('radio', { name: 'Single page', exact: true }).check();
  await render.uncheck();
  await main.getByRole('checkbox', { name: 'Save report to history' }).uncheck();
  await main.getByRole('radio', { name: 'Import CSV' }).check();
  await pages.setInputFiles({ name: 'Pages.csv', mimeType: 'text/csv',
    buffer: Buffer.from('Top pages,Clicks,Impressions,CTR,Position\n' + target + ',1,4,25%,4') });
  await submitPages.click();
  await page.waitForURL('**/runs/*');
  await main.getByRole('combobox', { name: 'Report section', exact: true }).selectOption({ label: 'Search Console' });
  await metrics.getByRole('cell', { name: 'matched', exact: true }).waitFor();
  assert.equal(await metrics.getByRole('link', { name: 'View issues for ' + target }).getAttribute('href'), '#fix-queue');
  assert(await metrics.evaluate(region => region.scrollWidth <= region.clientWidth));
  await metrics.getByRole('button', { name: 'Audit URL ' + target }).waitFor();
  await main.getByText(/A new audit replaces this temporary report/).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const retained = new URL(page.url()).pathname;
  const saved = await page.request.post(base + '/api' + retained + '/save', {data: {}});
  assert(saved.ok());
  await page.goto(base + '/audits/' + (await saved.json()).auditId + '#search-console');
  await metrics.getByRole('cell', { name: '25%' }).waitFor();
  assert.deepEqual(googleRequests, []);

  // Page-only exports must not be used to infer query overlap.
  assert.equal(await main.locator('.google-overlap').count(), 0);
  const a = { clicks: 2, impressions: 10, ctr: 0.2, position: 2.4 };
  const b = { clicks: 0, impressions: 7, ctr: 0, position: 4.1 };
  await page.route(base + '/api' + new URL(page.url()).pathname + '/search-console', async route => {
    const data = await (await route.fetch()).json();
    data.performance.rows.find(row => row[1] === target)[5] = target + '#section';
    data.performance.queries = {
      titles: { [target]: 'Landing <title>', [jsUrl]: 'درباره ما' }, truncated: true,
      byQuery: { 'shared term': { [target]: a, [jsUrl]: b }, 'solo term': { [target]: a },
        'other term': { [jsUrl]: b, [googleOnly]: a } },
    };
    await route.fulfill({ json: data });
  }, { times: 1 });
  await page.reload();
  const overlap = main.locator('.google-overlap');
  await overlap.locator('summary').click();
  assert.equal(await overlap.getByRole('button').count(), 2);
  await overlap.getByText(/Only the first 20,000/).waitFor();
  await overlap.getByRole('button', { name: /shared term/ }).click();
  const comparison = overlap.getByRole('region', { name: 'Possible keyword cannibalization' });
  await comparison.getByText('Landing <title>').waitFor();
  await comparison.getByText('درباره ما').waitFor();
  const compared = comparison.locator('tbody tr');
  assert.equal(await compared.count(), 2);
  for (const [index, values] of [['2', '10', '20%', '2.40'], ['0', '7', '0%', '4.10']].entries()) {
    const row = compared.nth(index);
    for (const value of values) await row.getByRole('cell', { name: value, exact: true }).waitFor();
  }
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await metrics.getByRole('button', { name: 'Shared queries · ' + target }).click();
  assert.equal(await overlap.getByRole('button', { name: /other term|solo term/ }).count(), 0);
  await overlap.getByRole('button', { name: /shared term/ }).click();
  await comparison.getByRole('button', { name: 'Shared queries · ' + jsUrl }).click();
  await overlap.getByRole('button', { name: /other term/ }).click();
  await comparison.getByText('Title unavailable').waitFor();
  await overlap.getByRole('button', { name: 'Back', exact: true }).click();
  await overlap.getByRole('button', { name: 'All shared queries' }).click();
  await overlap.getByRole('searchbox').fill('other term');
  assert.equal(await overlap.getByRole('button').count(), 1);
  await metrics.getByRole('cell', { name: '25%' }).waitFor();

  // Combine real crawl evidence with a local, deterministic Search Analytics response.
  const current = { clicks: 4, impressions: 120, ctr: 4 / 120, position: 4 };
  const earlier = { clicks: 6, impressions: 150, ctr: 0.04, position: 5 };
  const tracked = jsUrl + '?utm_source=google';
  const queries = {
    titles: { [jsUrl]: 'Widget guide', [target]: 'Home' },
    byQuery: { 'widget prices': { [jsUrl]: current }, 'home': { [target]: earlier },
      discovery: { [tracked]: { ...current, position: 2 } } },
    devices: { MOBILE: { 'widget prices': { [jsUrl]: current } } },
    comparison: { period: { start: '2025-12-01', end: '2025-12-31' }, totals: { 'widget prices': current },
      previousTotals: { 'widget prices': earlier }, previousRows: { 'widget prices': { [jsUrl]: earlier } } },
  };
  const attachQueries = async route => {
    const data = await (await route.fetch()).json();
    if (route.request().url().endsWith('/search-console')) {
      data.performance.rows.find(row => row[1] === jsUrl)[5] = tracked;
    }
    data.performance.queries = queries;
    await route.fulfill({ json: data });
  };
  await page.route(base + '/api' + full.path + '/search-console', attachQueries, { times: 1 });
  await page.goto(base + full.path + '#search-console');
  const analysis = main.locator('.google-insights');
  await analysis.locator('summary').click();
  const view = analysis.getByRole('combobox', { name: 'Analysis', exact: true });
  await analysis.locator('tbody tr').first().waitFor();
  assert.equal(await analysis.locator('tbody tr').count(), 2);
  assert.equal(await analysis.locator('tbody tr').first().locator('td').first().innerText(), 'home');
  await analysis.getByLabel('Sort by').selectOption('asc');
  assert.equal(await analysis.locator('tbody tr').first().locator('td').first().innerText(), 'widget prices');
  await analysis.getByLabel('Position to').fill('4');
  assert.equal(await analysis.locator('tbody tr').count(), 1);
  assert.equal(await analysis.getByRole('link', { name: jsUrl }).getAttribute('href'),
    '#crawl-url=' + encodeURIComponent(jsUrl) + '&from=search-console');
  await view.selectOption({ label: 'Title review' });
  await analysis.getByRole('button', { name: jsUrl, exact: true }).click();
  await analysis.getByText('prices', { exact: true }).waitFor();
  await view.selectOption({ label: 'CTR by position' });
  await analysis.getByLabel('Device').selectOption('MOBILE');
  await analysis.getByLabel('Brand terms').fill('WIDGET, sample');
  await analysis.getByLabel('Segment').selectOption('brand');
  await analysis.getByRole('button', { name: '4–<11' }).click();
  const exported = page.waitForEvent('download');
  await analysis.getByRole('button', { name: 'Export selection' }).click();
  const selected = JSON.parse(await readFile(await (await exported).path(), 'utf8'));
  assert.equal(selected.rows.length, 1);
  assert.equal(selected.rows[0].baseline, null);
  assert.equal(selected.device, 'MOBILE');
  assert.equal(selected.segment, 'brand');
  assert.equal(selected.band, '4–<11');
  await view.selectOption({ label: 'Query changes' });
  await analysis.getByText('Site decline').waitFor();
  await analysis.getByRole('button', { name: 'widget prices' }).click();
  await analysis.getByRole('link', { name: jsUrl }).waitFor();
  await view.selectOption({ label: 'Content gaps' });
  await analysis.getByRole('button', { name: jsUrl, exact: true }).click();
  await analysis.getByText('Missing words', { exact: false }).waitFor();
  await analysis.getByRole('button', { name: 'Back' }).click();
  await analysis.getByRole('button', { name: tracked, exact: true }).click();
  await analysis.getByText('Word matches · 1', { exact: true }).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

  await view.selectOption({ label: 'Internal links' });
  await analysis.getByRole('searchbox').fill('discovery');
  await analysis.getByRole('button', { name: 'discovery', exact: true }).click();
  const suggestions = analysis.getByRole('region', { name: 'Link suggestions' });
  await suggestions.locator('mark').first().waitFor();
  assert.equal(await suggestions.locator('mark').first().innerText(), 'discovery');
  assert.deepEqual((await suggestions.getByRole('link').allTextContents()).sort(), [staticUrl, sharedUrl, sitemapUrl].sort());
  await analysis.locator('summary').filter({ hasText: 'Already linked' }).click();
  await analysis.getByRole('region', { name: 'Already linked' }).getByRole('link', { name: target, exact: true }).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await analysis.getByRole('button', { name: 'Back' }).click();
  assert.equal(await analysis.getByRole('searchbox').inputValue(), 'discovery');
  await page.setViewportSize({ width: 1366, height: 768 });
  await view.selectOption({ label: 'CTR by position' });
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

  const repairsPath = base + '/api' + full.path + '/crawl?view=search-repairs';
  const exposure = await (await page.request.get(repairsPath)).json();
  assert(Object.values(exposure.performance.repairs).some(indices =>
    indices.some(i => exposure.performance.rows[i][1] === jsUrl)));
  await page.route(repairsPath, attachQueries, { times: 1 });
  await page.goto(base + full.path + '#fix-queue');
  await main.getByLabel('Sort repairs by').selectOption('clicks');
  await main.getByText(/Critical issues stay first/).waitFor();
  await main.locator('.report-issue-row').filter({ hasText: /Matched pages · 1/ }).first().click();
  await main.locator('.report-issue-details summary').filter({ hasText: 'Matched pages' }).click();
  await main.getByRole('button', { name: 'Queries', exact: true }).click();
  await main.getByLabel('Queries', { exact: true }).getByText('widget prices', { exact: true }).waitFor();

  await page.setViewportSize({ width: 390, height: 844 });
  // Start a real local PKCE flow, then simulate Google denying the grant.
  await page.goto(base + '/settings');
  await main.getByText('Status: Not connected').waitFor();
  await main.getByRole('button', { name: 'Connect to Google' }).click();
  await main.getByLabel('Desktop app JSON').setInputFiles({
    name: 'client.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({
      installed: { client_id: 'test.apps.googleusercontent.com', client_secret: 'fixture-secret' },
    })),
  });
  const authorize = main.getByRole('link', { name: 'Sign in with Google' });
  await authorize.waitFor();
  const login = new URL(await authorize.getAttribute('href'));
  assert.equal(login.origin, 'https://accounts.google.com');
  assert(!login.href.includes('fixture-secret'));
  const callback = new URL(login.searchParams.get('redirect_uri'));
  assert.equal(callback.origin, base);
  callback.searchParams.set('state', login.searchParams.get('state'));
  callback.searchParams.set('error', 'access_denied');
  const denied = await page.request.get(callback.href, { headers: { 'Sec-Fetch-Site': 'cross-site' } });
  assert.equal(denied.status(), 400);
  assert.match(await denied.text(), /not granted/);

  const site = new URL(target).origin + '/';
  await page.route(connection, route => {
    const { action } = route.request().postDataJSON();
    assert(['properties', 'status'].includes(action));
    return route.fulfill({json: {connected: true, properties: action === 'properties' ? [site] : []}});
  });
  await page.reload();
  await main.getByText('Status: Connected', { exact: true }).waitFor();
  await main.getByText('Inspect a URL from a saved crawl').click();
  await main.getByLabel('Saved crawl', { exact: true }).selectOption(full.path.split('/').pop());
  await main.locator('#google-urls option[value="' + jsUrl + '"]').waitFor({ state: 'attached' });
  await main.getByLabel('Exact crawl URL to send to Google').fill(jsUrl);
  await page.route(base + '/api' + full.path + '/search-console', async route => {
    assert.deepEqual(route.request().postDataJSON(), { action:'inspect', property:site, url:jsUrl });
    await route.fulfill({status: 400, json: {error: {message:'Search Console quota reached.'}}});
  });
  await main.getByRole('button', { name: 'Inspect URL' }).click();
  await main.getByText('Search Console quota reached.').waitFor();
  await options();
  await main.getByRole('radio', { name: 'Connect Google Search Console' }).check();
  await main.getByLabel('Search Console property').waitFor();
  assert.equal(await main.getByLabel('Search Console property').inputValue(), site);
  await main.getByLabel('Start date').fill('2026-01-01');
  await main.getByLabel('End date').fill('2026-01-31');
  await page.route(base + '/api/runs', async route => {
    assert.deepEqual(route.request().postDataJSON().searchConsole, {method:'google', property:site, start:'2026-01-01', end:'2026-01-31', requestLimit:20});
    await route.fulfill({status: 400, json: {error: {code:'search-console', message:'Search Console quota reached.'}}});
  });
  await submitPages.click();
  await main.getByText('Search Console quota reached.').waitFor();
  let resumeImport;
  const waitingForCancel = new Promise(resolve => { resumeImport = resolve; });
  await page.route(base + '/api/runs', async route => {
    await waitingForCancel;
    await route.fulfill({ status: 204 });
  }, { times: 1 });
  const importing = page.waitForRequest(request => request.url() === base + '/api/runs' && request.method() === 'POST');
  await submitPages.click();
  await importing;
  await main.getByText('Cancel · Search Console', { exact: true }).click();
  resumeImport();
  await main.getByText('Cancelled', { exact: true }).waitFor();
  assert(await submitPages.isEnabled());
  const includeQueries = main.getByRole('checkbox', { name: 'Analyze queries and find competing pages' });
  assert(!await includeQueries.isChecked());
  await includeQueries.check();
  await page.route(base + '/api/runs', async route => {
    assert.deepEqual(route.request().postDataJSON().searchConsole,
      { method: 'google', property: site, start: '2026-01-01', end: '2026-01-31', requestLimit: 20, includeQueries: true });
    await route.fulfill({ status: 400, json: { error: { message: 'Query selection checked.' } } });
  }, { times: 1 });
  await submitPages.click();
  await main.getByText('Query selection checked.').waitFor();
  await main.getByLabel('Include CTR by device').check();
  await main.getByLabel('Compare with an earlier period').check();
  await main.getByLabel('Earlier start').fill('2025-12-01');
  await main.getByLabel('Earlier end').fill('2026-01-02');
  await submitPages.click();
  await main.getByText('Choose an earlier, non-overlapping comparison period.').waitFor();
  await main.getByLabel('Earlier end').fill('2025-12-31');
  await page.route(base + '/api/runs', async route => {
    const input = route.request().postDataJSON().searchConsole;
    assert.equal(input.includeDevices, true);
    assert.deepEqual(input.compare, queries.comparison.period);
    await route.fulfill({ status: 400, json: { error: { message: 'Comparison checked.' } } });
  }, { times: 1 });
  await submitPages.click();
  await main.getByText('Comparison checked.').waitFor();
  await main.getByRole('radio', { name: 'Without Search Console' }).check();
  assert(await main.getByLabel('Start date').isHidden());
  assert(await main.locator('#audit-input-error').isHidden());
  await page.unroute(base + '/api/runs');
  await page.route(base + '/api/runs', async route => {
    assert(!('searchConsole' in route.request().postDataJSON()));
    await route.fulfill({status: 400, json: {error: {message:'Default request checked.'}}});
  });
  await submitPages.click();
  await main.getByText('Default request checked.').waitFor();
  assert.deepEqual(errors, [], 'No dashboard JavaScript errors');
  await context.close();
} finally {
  await browser.close();
}

console.log('Playwright verified discovery defaults, both sources, max-page coverage, saved report rerun, URL evidence and filtered CSV.');
