import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const fixtureOrigin = process.env.TARGET_URL;
assert(base && fixtureOrigin, 'Start an isolated dashboard and its fixture site first');
const fixture = (path = '') => new URL('/url-detail' + path, fixtureOrigin).href;
const article = fixture('/article?note=100%25&v=a%26b');
const healthy = fixture('/article?v=healthy');
const queued = fixture('/queued-29');
const redirect = fixture('/redirect');
const redirectLoop = fixture('/loop');
const route = (url) => '#crawl-url=' + encodeURIComponent(url);
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ viewport: { width: 1360, height: 900 }, colorScheme: 'light', reducedMotion: 'reduce' });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.setDefaultTimeout(15000);
  await page.goto(base);
  const main = page.locator('main');
  await main.getByRole('heading', { name: 'Audit overview', exact: true }).waitFor();

  async function json(path) {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }

  async function crawl({ save, measureCwv }) {
    const response = await page.request.post(base + '/api/runs', {
      data: { url: fixture(), crawl: true, maxPages: 7, categories: ['core', 'links', 'schema'], save, measureCwv },
    });
    assert.equal(response.status(), 202, await response.text());
    const { runId } = await response.json();
    const deadline = Date.now() + 70000;
    do {
      const state = await json('/api/runs/' + runId);
      if (state.status === 'complete') {
        if (save) assert(state.auditId, 'The fixture crawl was saved');
        return save ? `/audits/${state.auditId}` : `/runs/${runId}`;
      }
      assert.equal(state.status, 'running', JSON.stringify(state));
      await new Promise((resolve) => setTimeout(resolve, 125));
    } while (Date.now() < deadline);
    throw new Error('The fixture crawl did not finish in time');
  }

  const detail = main.locator('#crawl-url-view');
  const title = detail.locator('#crawl-url-title');
  const inventory = main.getByRole('region', { name: 'Crawl URL inventory' });
  const panel = (name) => detail.locator('summary').filter({ has: page.getByText(name, { exact: true }) }).locator('..');
  const openPanel = async (name) => {
    const disclosure = panel(name);
    const summary = disclosure.locator('summary').first();
    if (!await disclosure.evaluate((node) => node.open)) await summary.press('Enter');
    return disclosure;
  };
  const selected = (url) => detail.getByRole('heading', { name: url, exact: true });
  const focusIs = (locator) => locator.evaluate((node) => document.activeElement === node);
  const checkAccessibility = async (where) => {
    const violations = await page.evaluate(async () => (await axe.run('#crawl-url-view', {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] },
    })).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })));
    assert.deepEqual(violations, [], `No detected WCAG A/AA violations in ${where}`);
  };
  const screenshots = process.env.URL_DETAIL_SCREENSHOTS;
  const capture = async (name) => {
    if (!screenshots) return;
    await mkdir(screenshots, { recursive: true });
    await page.screenshot({ path: join(screenshots, `url-detail-${name}.png`), animations: 'disabled' });
  };
  const countFixtureRequests = async () => {
    const response = await page.request.get(new URL('/_fixture/detail-requests', fixtureOrigin).href);
    assert(response.ok());
    return Number(await response.text());
  };

  // Use real saved and retained results, then verify both navigation and API identity.
  const saved = await crawl({ save: true, measureCwv: true });
  const retained = await crawl({ save: false, measureCwv: false });
  const before = await countFixtureRequests();
  const endpoint = '/api' + saved + '/crawl';
  const request = (url, options = {}) => `?${new URLSearchParams({ url, view: 'detail', ...options })}`;
  const recorded = await json(endpoint + request(article));
  const sibling = await json(endpoint + request(healthy));
  const legacyQuery = await json(endpoint + '?' + new URLSearchParams({ url: article }));
  const titleRule = 'core-title-present';
  assert.equal(recorded.row.url, article);
  assert.equal(sibling.row.url, healthy);
  assert(recorded.findings.items.some(({ ruleId, status }) => ruleId === titleRule && status === 'fail'));
  assert(!sibling.findings.items.some(({ ruleId }) => ruleId === titleRule), 'The other query variant passes the rule');
  const brokenIssue = recorded.findings.items.find(({ ruleId }) => ruleId === 'links-broken-internal');
  assert(brokenIssue?.ruleName, 'The fixture has a named broken-link finding');
  assert.deepEqual(Object.keys(legacyQuery).sort(), ['inlinks', 'outlinks', 'row']);
  assert(recorded.outlinks.total > recorded.outlinks.items.length && recorded.outlinks.items.length <= 25);
  assert(!JSON.stringify(recorded.evidence).includes('fixture-cookie-private'));
  assert(!JSON.stringify(recorded.evidence).includes('fixture-query-private'));
  assert(!JSON.stringify(recorded.evidence).includes('fixture-resource-private'));

  await page.goto(base + saved + '#crawl-explorer');
  const search = main.getByRole('searchbox', { name: 'Search pages' });
  const searchResults = page.waitForResponse((response) => {
    const url = new URL(response.url());
    return url.pathname === endpoint && url.searchParams.get('q') === 'note=100%25' && response.ok();
  });
  await search.fill('note=100%25');
  await searchResults;
  await inventory.getByRole('link', { name: healthy, exact: true }).waitFor({ state: 'hidden' });
  const inventoryLink = inventory.getByRole('link', { name: article, exact: true });
  await inventoryLink.press('Enter');
  await selected(article).waitFor();
  assert(await focusIs(title), 'Opening a row by keyboard focuses the URL heading');
  await detail.getByText('Measured article description', { exact: true }).waitFor();
  await detail.getByRole('heading', { name: 'SEO issues', exact: true }).waitFor();
  await detail.getByText('Suggested fix', { exact: true }).first().waitFor();
  await capture('desktop');
  assert(await inventory.isVisible(), 'A wide inspector keeps the filtered inventory alongside the evidence');
  assert.equal(await inventoryLink.getAttribute('aria-current'), 'location');
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await inventory.isHidden() && await detail.isVisible(), 'A phone shows the selected page alone');
  await page.setViewportSize({ width: 1360, height: 900 });

  const headings = await openPanel('Headings');
  await headings.getByRole('cell', { name: 'Stored evidence', exact: true }).waitFor();
  const schema = await openPanel('Structured data');
  await schema.getByText('Article', { exact: true }).waitFor();
  await schema.getByText('Invalid JSON-LD scripts', { exact: true }).waitFor();
  const external = await openPanel('External links');
  await external.getByRole('cell', { name: 'External reference', exact: true }).waitFor();
  assert.equal(await external.getByRole('link').count(), 0, 'Redacted external evidence does not open a different URL');
  const resources = await openPanel('Page resources');
  const declared = resources.getByRole('region', { name: 'Declared resources' });
  const observed = resources.getByRole('region', { name: 'Observed resources' });
  const image = fixture('/asset.png');
  await declared.getByText(image, { exact: true }).waitFor();
  await observed.getByText(image, { exact: true }).waitFor();
  await detail.getByRole('combobox', { name: 'URL evidence section' }).selectOption({ label: 'Performance' });
  await detail.getByRole('button', { name: 'Jump to section' }).press('Enter');
  const performance = panel('Performance');
  assert(await focusIs(performance.locator('summary')), 'The shortcut focuses the selected evidence');
  assert(await performance.evaluate(node => node.open));
  await performance.getByText('First Contentful Paint', { exact: true }).waitFor();
  await performance.getByText(/\d ms$/).first().waitFor();
  const { ttfbMs, fcpMs, lcpMs } = recorded.evidence.performance;
  const milestones = [ttfbMs, fcpMs, lcpMs ?? recorded.row.lcpMs].filter(Number.isFinite);
  assert(milestones.length >= 2 && Math.max(...milestones) > 0);
  const widths = await performance.locator('.url-timing .bucket-line').evaluateAll(nodes =>
    nodes.map(node => parseFloat(node.style.width)));
  assert.equal(widths.length, milestones.length);
  assert(widths.every((width, i) => Math.abs(width - 100 * milestones[i] / Math.max(...milestones)) < .001));
  const http = await openPanel('HTTP response and redirects');
  await http.getByRole('cell', { name: 'content-type', exact: true }).waitFor();
  const inlinks = detail.getByRole('region', { name: 'Internal inlinks' });
  await inlinks.getByRole('link', { name: `Inspect URL ${fixture()}`, exact: true }).waitFor();
  const outlinks = await openPanel('Internal outlinks');
  const next = outlinks.getByRole('button', { name: 'Next', exact: true });
  const isOutlinksPage = (url) => url.pathname === endpoint && url.searchParams.get('section') === 'outlinks';
  await page.route(isOutlinksPage, (route) => route.fulfill({ status: 503, json: { error: { message: 'Link page temporarily unavailable' } } }), { times: 1 });
  await next.press('Enter');
  await outlinks.getByText('Link page temporarily unavailable', { exact: true }).waitFor();
  const loaded = page.waitForResponse((response) => isOutlinksPage(new URL(response.url())) && response.ok());
  await outlinks.getByRole('button', { name: 'Retry', exact: true }).press('Enter');
  const later = await loaded;
  const laterQuery = new URL(later.url()).searchParams;
  assert.equal(laterQuery.get('url'), article);
  assert.equal(laterQuery.get('offset'), '25');
  await outlinks.getByRole('link', { name: `Inspect URL ${queued}`, exact: true }).waitFor();
  const affected = detail.locator('.url-detail-issue').filter({ has: page.getByRole('heading', { name: 'Fix broken internal links', exact: true }) });
  if (!await affected.isVisible() && await panel('More issues').count()) await openPanel('More issues');
  await affected.getByText(/Update each broken link to a working destination/).waitFor();
  const brokenResource = affected.getByRole('link', { name: fixture('/missing'), exact: true });
  await brokenResource.locator('..').getByText('HTTP 404', { exact: true }).waitFor();
  await affected.locator('summary').filter({ hasText: /^Technical evidence$/ }).press('Enter');
  await affected.locator('pre').filter({ hasText: fixture('/missing') }).waitFor();
  await checkAccessibility('desktop URL detail with evidence expanded');
  await capture('evidence');

  await inlinks.getByRole('link', { name: `Inspect URL ${fixture()}`, exact: true }).press('Enter');
  await selected(fixture()).waitFor();
  await page.goBack();
  await selected(article).waitFor();

  await detail.getByRole('link', { name: 'Back to URL list', exact: true }).press('Enter');
  await detail.waitFor({ state: 'hidden' });
  await inventoryLink.waitFor();
  assert(await focusIs(inventoryLink), 'URL list restores focus to the searched row');

  // Direct URL fragments retain exact percent escapes and do not load unrelated rows.
  await page.goto(base);
  const requests = [];
  const trackRequest = (networkRequest) => {
    const url = new URL(networkRequest.url());
    if (url.pathname === endpoint) requests.push(url);
  };
  page.on('request', trackRequest);
  await page.goto(base + saved + route(article));
  await selected(article).waitFor();
  page.off('request', trackRequest);
  assert.deepEqual(requests.map((url) => url.searchParams.get('url')), [article],
    'A direct route requests one URL detail and skips the inventory');

  await page.goto(base + saved + route(redirect));
  await selected(redirect).waitFor();
  const chain = (await openPanel('HTTP response and redirects')).getByRole('region', { name: 'Redirect chain' });
  await chain.getByRole('cell', { name: '302', exact: true }).waitFor();
  await chain.getByRole('cell', { name: '200', exact: true }).waitFor();
  assert(!await chain.getByText(article, { exact: true }).count(), 'Supplementary redirect records redact query parameters');

  await page.goto(base + saved + route(redirectLoop));
  await selected(redirectLoop).waitFor();
  const loopSummary = detail.locator('.url-detail-meta');
  await loopSummary.getByText('302', { exact: true }).waitFor();
  await loopSummary.getByText('Redirect loop', { exact: true }).waitFor();
  const loopResponse = await openPanel('HTTP response and redirects');
  await loopResponse.getByText('Final HTTP status', { exact: true }).locator('..').getByText('Unavailable', { exact: true }).waitFor();
  await loopResponse.getByRole('cell', { name: '307', exact: true }).waitFor();

  // Page evidence in prioritized fixes and URL issue entries link to each other.
  const fixHash = '#fix-' + titleRule;
  await page.goto(base + saved + fixHash);
  const rulePanel = main.locator('#fix-queue .report-evidence-pages');
  await rulePanel.getByRole('button', { name: 'Load page-level evidence' }).press('Enter');
  const pageEvidence = rulePanel.getByRole('list', { name: 'Page evidence' });
  const inspect = pageEvidence.getByRole('link', { name: `Inspect URL ${article}`, exact: true });
  await inspect.waitFor();
  await page.waitForFunction(() => document.activeElement?.matches('#fix-queue .report-page-results'));
  await inspect.press('Enter');
  await selected(article).waitFor();
  assert.equal(new URL(page.url()).hash, route(article) + `&from=fix-${titleRule}`);
  const headingFocus = await main.locator(fixHash).evaluateHandle(heading => {
    let focused = false;
    heading.addEventListener('focus', () => { focused = true; }, { once: true });
    return () => focused;
  });
  await detail.getByRole('link', { name: 'Back to prioritized fixes', exact: true }).press('Enter');
  // The original link stays visible behind the modal until hash navigation completes.
  await detail.waitFor({ state: 'hidden' });
  await inspect.waitFor();
  assert(await focusIs(inspect), 'Returning to prioritized fixes restores the original evidence link focus');
  assert(!await headingFocus.evaluate(focused => focused()), 'Focus must not jump to the issue heading on return');
  await headingFocus.dispose();
  await inspect.press('Enter');
  await selected(article).waitFor();
  const fixForTitle = detail.locator(`a[href="${fixHash}"]`).filter({ hasText: 'Open in prioritized fixes' });
  const moreIssues = panel('More issues');
  if (!await fixForTitle.isVisible() && await moreIssues.count()) await openPanel('More issues');
  await fixForTitle.press('Enter');
  await detail.waitFor({ state: 'hidden' });
  await main.locator(fixHash + ':visible').waitFor();

  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(base + retained + route(article));
  await selected(article).waitFor();
  await (await openPanel('Performance')).getByText('Browser performance was not measured for this URL.', { exact: true }).waitFor();
  assert.equal(await detail.locator('.url-timing').count(), 0, 'No chart for unmeasured pages');
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await checkAccessibility('mobile retained URL detail');
  await title.scrollIntoViewIfNeeded();
  await capture('mobile');
  await page.goto(base + retained + route(queued));
  await selected(queued).waitFor();
  await detail.getByText('Not fetched', { exact: true }).first().waitFor();
  await detail.getByText('This evidence was not measured for this URL.', { exact: true }).first().waitFor();

  // Open the same saved row with the absent evidence fields found in older reports.
  const oldReport = (url) => url.pathname === endpoint && url.searchParams.get('url') === article;
  await page.route(oldReport, async (route) => {
    const response = await route.fetch();
    const payload = await response.json();
    payload.evidence = null;
    payload.findings = { state: 'unavailable', items: [], total: 0 };
    return route.fulfill({ response, json: payload });
  }, { times: 1 });
  await page.goto(base + saved + route(article));
  await selected(article).waitFor();
  await detail.getByText('This evidence is unavailable in this report.', { exact: true }).first().waitFor();
  await (await openPanel('Headings')).getByText('This evidence is unavailable in this report.', { exact: true }).waitFor();

  await page.setViewportSize({ width: 1360, height: 900 });
  await page.goto(base + saved + '#report-findings');
  const allChecks = main.locator('#report-findings');
  const checkSearch = allChecks.getByRole('searchbox', { name: 'Search findings' });
  const selectedRule = allChecks.locator('.report-issue-row[aria-current]');
  await checkSearch.fill('title');
  await allChecks.locator('.report-issue-row').nth(1).click();
  await page.waitForURL(/#finding-/);
  await checkSearch.fill('no-such-recorded-check');
  await page.waitForURL('**#report-findings');
  await page.goBack();
  assert.equal(await checkSearch.inputValue(), 'title');
  await selectedRule.waitFor();
  await page.goForward();
  assert.equal(await checkSearch.inputValue(), 'no-such-recorded-check');
  await checkSearch.clear();
  await allChecks.locator('.report-issue-row').nth(1).click();
  await page.waitForURL(/#finding-/);
  await allChecks.getByRole('button', { name: 'Next rules' }).click();
  const nextHash = await selectedRule.getAttribute('href');
  assert.equal(new URL(page.url()).hash, nextHash);
  await page.reload();
  await allChecks.locator(nextHash).waitFor();
  assert.equal(await selectedRule.getAttribute('href'), nextHash);
  assert.equal(await countFixtureRequests(), before, 'Inspecting reports never re-fetches the audited website');
  assert.deepEqual(errors, [], 'No uncaught errors while investigating URL evidence');
  console.log('URL detail: saved and retained reports, exact variants, graph and evidence, fix routing, no replay, mobile, keyboard and axe');
} finally {
  await browser.close();
}
