import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const target = process.env.TARGET_URL;
assert(base && target, 'Start an isolated dashboard and its fixture site first');
const fixture = (path = '') => new URL('/fix-validation' + path, target).href;
const missing = fixture('/missing?edition=guide%26notes&rev=1');
const duplicateA = fixture('/duplicate-a');
const duplicateB = fixture('/duplicate-b');
const other = fixture('/other');
const titleRule = 'core-title-present';
const duplicateRule = 'core-title-unique';
const openDetails = (url) => '#crawl-url=' + encodeURIComponent(url);
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ viewport: { width: 1360, height: 900 }, colorScheme: 'light', reducedMotion: 'reduce' });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const main = page.locator('main');
  await page.goto(base);

  async function json(path) {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }

  async function phase(name) {
    const response = await page.request.post(new URL('/_fixture/fix-validation/' + name, target).href);
    assert.equal(response.status(), 204);
  }

  async function requests() {
    const response = await page.request.get(new URL('/_fixture/fix-validation/requests', target).href);
    assert(response.ok());
    return response.json();
  }

  function getCount(visits, url) {
    const { pathname, search } = new URL(url);
    return visits[`GET ${pathname}${search}`] ?? 0;
  }

  async function savedCrawl() {
    const response = await page.request.post(base + '/api/runs', {
      data: { url: fixture(), crawl: true, maxPages: 12, categories: ['core'], save: true },
    });
    assert.equal(response.status(), 202, await response.text());
    const { runId } = await response.json();
    const deadline = Date.now() + 45000;
    do {
      const state = await json('/api/runs/' + runId);
      if (state.status === 'complete') {
        assert(state.auditId, 'The fixture baseline was saved');
        return `/audits/${state.auditId}`;
      }
      assert.equal(state.status, 'running', JSON.stringify(state));
      await new Promise((resolve) => setTimeout(resolve, 125));
    } while (Date.now() < deadline);
    throw new Error('The fixture baseline did not finish in time');
  }

  async function checkAccessibility(selector, where) {
    const violations = await page.evaluate(async (scope) => (await axe.run(scope, {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] },
    })).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })), selector);
    assert.deepEqual(violations, [], `No detected WCAG A/AA violations in ${where}`);
  }

  async function capture(name) {
    const directory = process.env.VALIDATION_SCREENSHOTS;
    if (!directory) return;
    await mkdir(directory, { recursive: true });
    await page.screenshot({ path: join(directory, `fix-validation-${name}.png`), animations: 'disabled' });
  }

  await phase('original');
  const baselinePath = await savedCrawl();
  // An empty workspace shows setup until the first saved audit exists.
  await page.reload();
  await main.getByRole('heading', { name: 'Audit overview', exact: true }).waitFor();
  const baselineId = baselinePath.split('/').at(-1);
  const baseline = await json('/api' + baselinePath);
  const baselinePage = await json(`/api${baselinePath}/crawl?${new URLSearchParams({ url: missing, view: 'detail' })}`);
  const titleFinding = baselinePage.findings.items.find((item) => item.ruleId === titleRule);
  assert.equal(titleFinding?.status, 'fail');
  const baselineDuplicates = await json(`/api${baselinePath}/rules/${duplicateRule}/pages?status=issues`);
  assert([duplicateA, duplicateB].every((url) => baselineDuplicates.pages.some((result) => result.pageUrl === url && result.status === 'warn')));
  const baselineTitleComparisons = await json(`/api${baselinePath}/rules/${duplicateRule}/pages`);
  const missingComparison = baselineTitleComparisons.pages.find(({ pageUrl }) => pageUrl === missing);
  assert.equal(missingComparison?.status, 'not-measured');
  assert.equal(missingComparison?.reason, 'not-applicable');
  const duplicateFix = baseline.result.reportSummary.fixQueue.find(({ ruleId }) => ruleId === duplicateRule);
  assert.equal(duplicateFix?.failedPages, 0);
  assert.equal(duplicateFix?.warningPages, 2);
  const duplicateRepair = baseline.result.reportSummary.repairQueue.find(({ ruleId }) => ruleId === duplicateRule);
  assert.equal(duplicateRepair?.scoringRole, 'measured');
  const endpoint = `/api${baselinePath}/validation`;
  const outside = await page.request.post(base + endpoint, { data: { ruleId: titleRule, url: fixture('/not-in-original') } });
  assert.equal(outside.status(), 422, 'Unrecorded URLs cannot start validation');
  const outcome = main.locator('#fix-validation');
  const evidence = outcome.locator('.validation-table');

  async function openAction(summary, expectedScope) {
    await summary.press('Enter');
    const actions = summary.locator('..');
    await actions.getByText(expectedScope, { exact: true }).waitFor();
    return actions;
  }

  async function validate(actions, body) {
    const started = page.waitForResponse((response) => new URL(response.url()).pathname === endpoint
      && response.request().method() === 'POST');
    const activity = page.waitForRequest((request) => request.isNavigationRequest()
      && new URL(request.url()).pathname === '/activity');
    await actions.getByRole('button', { name: 'Start validation', exact: true }).press('Enter');
    const response = await started;
    if (response.status() !== 202) assert.fail(`Validation returned ${response.status()}: ${await response.text()}`);
    assert.deepEqual(response.request().postDataJSON(), body);
    const runId = new URL((await activity).url()).searchParams.get('run');
    const run = await json('/api/runs/' + runId);
    assert.equal(run.source, 'validation');
    assert.equal(run.baselineAuditId, baselineId);
    await page.waitForURL(/\/audits\/[^/#]+#fix-validation$/, { timeout: 50000 });
    await outcome.getByRole('heading', { name: 'Fix validation', exact: true }).waitFor();
    await evidence.waitFor();
    const path = new URL(page.url()).pathname;
    const report = await json('/api' + path);
    const validation = report.result.extras.fixValidation;
    assert.notEqual(path, baselinePath);
    assert.equal(report.audit.source, 'validation');
    assert.equal(validation.baselineAuditId, baselineId);
    return { path, validation, run: report.audit.run };
  }

  // Open the affected URL and validate its exact stored finding after editing the fixture.
  const beforePreview = await requests();
  await page.goto(base + baselinePath + openDetails(missing));
  const urlView = main.locator('#crawl-url-view');
  await urlView.getByRole('heading', { name: missing, exact: true }).waitFor();
  const pageAction = urlView.locator('summary[aria-label="Re-audit this URL"]');
  await pageAction.press('Enter');
  await pageAction.locator('..').getByRole('button', { name: 'Start validation' }).waitFor();
  await pageAction.press('Enter');
  const titleIssue = urlView.locator('.url-detail-issue').filter({ has: page.getByRole('heading', { name: titleFinding.ruleName, exact: true }) });
  const titleAction = await openAction(titleIssue.locator('details.validation-action > summary'), '1 selected URL');
  const before = await requests();
  assert.deepEqual(before, beforePreview, 'Scope previews use the original audit without fetching the site');
  await checkAccessibility('.validation-action[open]', 'the opened validation controls');
  await capture('scope');
  await phase('repaired');
  const narrow = await validate(titleAction, { ruleId: titleRule, url: missing });
  assert.equal(narrow.validation.plan.scope, 'affected-urls');
  assert.deepEqual(narrow.validation.plan.ruleIds, [titleRule]);
  assert.equal(narrow.validation.outcome.status, 'resolved');
  const finding = narrow.validation.outcome.items.find((item) => item.url === missing && item.ruleId === titleRule);
  assert.equal(finding?.before?.status, 'fail');
  assert.equal(finding?.after?.status, 'pass');
  const after = await requests();
  assert(getCount(after, missing) > getCount(before, missing), 'Validation fetched the affected exact URL');
  for (const unrelated of [fixture(), duplicateA, duplicateB, other]) {
    assert.equal(getCount(after, unrelated), getCount(before, unrelated), `Validation did not crawl ${unrelated}`);
  }
  await evidence.getByText('Failed', { exact: true }).waitFor();
  await evidence.getByText('Passed', { exact: true }).waitFor();
  assert.equal(await evidence.getByRole('link', { name: /^Open original evidence for/ }).getAttribute('href'),
    baselinePath + openDetails(missing) + '&from=validation-' + narrow.path.split('/').at(-1) + '&rule=' + titleRule);
  await checkAccessibility('#fix-validation', 'desktop before and after evidence');
  await capture('resolved');
  const resolved = outcome.getByRole('button', { name: 'Resolved 1' });
  await resolved.press('Enter');
  const originalEvidence = evidence.getByRole('link', { name: /^Open original evidence for/ });
  await originalEvidence.press('Enter');
  await urlView.getByRole('heading', { name: missing, exact: true }).waitFor();
  await page.goBack();
  await originalEvidence.waitFor();
  assert.equal(await resolved.getAttribute('aria-pressed'), 'true');
  assert(await originalEvidence.evaluate(anchor => document.activeElement === anchor), 'Returning from evidence restores row focus');

  // A page missing from the new crawl cannot clear a site-wide finding.
  await phase('gap');
  await page.goto(`${base}${baselinePath}#finding-${duplicateRule}`);
  const findings = main.locator('#report-findings .report-inspector');
  await findings.locator(`#finding-${duplicateRule}`).waitFor();
  await findings.locator('.report-issue-meta').getByText('Scored', { exact: true }).waitFor();
  const fixQueue = main.locator('#fix-queue .report-inspector');
  await page.goto(`${base}${baselinePath}#fix-${duplicateRule}`);
  const crossAction = await openAction(fixQueue.locator('summary[aria-label="Validate fix"]'), 'Website crawl');
  await crossAction.getByText('Page limit: 12', { exact: true }).waitFor();
  const scansBefore = await requests();
  const gap = await validate(crossAction, { ruleId: duplicateRule });
  assert.equal(gap.validation.plan.scope, 'site-crawl');
  assert.equal(gap.validation.outcome.status, 'inconclusive');
  assert.equal(gap.validation.outcome.counts.resolved, 0);
  assert(gap.validation.outcome.items.some((item) => item.url === duplicateB && item.status === 'inconclusive'));
  const scansAfter = await requests();
  assert(getCount(scansAfter, fixture()) > getCount(scansBefore, fixture()), 'Site validation crawled the original entry');
  assert(getCount(scansAfter, other) > getCount(scansBefore, other), 'Site validation included other linked pages');
  assert.equal(getCount(scansAfter, duplicateB), getCount(scansBefore, duplicateB), 'The comparison is inconclusive when the previous relationship page was not rediscovered');
  await outcome.locator('.validation-links').getByText('Inconclusive', { exact: true }).waitFor();
  const byOutcome = outcome.getByRole('group', { name: 'Filter validation evidence' });
  const inconclusive = byOutcome.getByRole('button', { name: 'Inconclusive 2' });
  await inconclusive.press('Enter');
  assert.equal(await inconclusive.getAttribute('aria-pressed'), 'true');
  assert.equal(await evidence.getByText('Inconclusive', { exact: true }).count(), 2);
  await inconclusive.press('Enter');
  assert.equal(await inconclusive.getAttribute('aria-pressed'), 'false');
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert(await evidence.locator('.table-scroll').evaluate(table => table.scrollWidth <= table.clientWidth));
  await checkAccessibility('#fix-validation', 'mobile inconclusive evidence');
  await outcome.getByRole('heading', { name: 'Fix validation', exact: true }).scrollIntoViewIfNeeded();
  await capture('inconclusive-mobile');

  // With the full original scope restored, the same linked rule is verifiable.
  await phase('repaired');
  await page.setViewportSize({ width: 1360, height: 900 });
  await page.goto(`${base}${baselinePath}#fix-${duplicateRule}`);
  const repairedAction = await openAction(fixQueue.locator('summary[aria-label="Validate fix"]'), 'Website crawl');
  const wide = await validate(repairedAction, { ruleId: duplicateRule });
  assert.equal(wide.validation.outcome.counts.resolved, 2, JSON.stringify({
    before: baseline.audit.run, after: wide.run, plan: wide.validation.plan, outcome: wide.validation.outcome,
  }));
  assert.equal(narrow.validation.outcome.counts.resolved + wide.validation.outcome.counts.resolved, 3);
  assert.deepEqual(wide.validation.outcome.items.map(({ url }) => url).sort(), [duplicateA, duplicateB]);
  for (const item of wide.validation.outcome.items) {
    assert.equal(item.ruleId, duplicateRule);
    assert.equal(item.status, 'resolved');
    assert.equal(item.before.status, 'warn');
    assert.equal(item.after.status, 'pass');
  }
  assert.equal(wide.validation.outcome.status, 'resolved');
  assert.deepEqual((await json('/api' + baselinePath)).result, baseline.result, 'Validation never changes the original audit');
  const linkedHistory = (await json(endpoint)).validations;
  for (const { path, validation } of [narrow, gap, wide]) {
    assert(linkedHistory.some(({ auditId, status }) => auditId === path.split('/').at(-1)
      && status === validation.outcome.status), 'Each persisted attempt belongs to the original audit');
  }
  const scoreTrend = await json(`/api/domains/${new URL(fixture()).hostname}/trend?limit=100`);
  assert(scoreTrend.some(({ auditId }) => auditId === baselineId));
  assert(!scoreTrend.some(({ auditId }) => linkedHistory.some((row) => row.auditId === auditId)),
    'Scoped validations do not enter the ordinary audit score history');
  await page.goto(base);
  const latestOrdinary = main.locator('.health-current').getByRole('link', { name: 'Open report', exact: true });
  await latestOrdinary.waitFor();
  assert.equal(await latestOrdinary.getAttribute('href'), baselinePath, 'Overview shows the latest ordinary audit score');

  // Saved validation results are discoverable from Reports and preserve the original evidence link.
  await page.goto(base + '/history');
  const historyLink = main.locator(`a[href="${narrow.path}#fix-validation"]`);
  await historyLink.waitFor();
  await historyLink.locator('xpath=ancestor::tr').getByText('Fix validation', { exact: true }).waitFor();
  await historyLink.press('Enter');
  await evidence.getByRole('link', { name: /^Open original evidence for/ }).press('Enter');
  await urlView.getByRole('heading', { name: missing, exact: true }).waitFor();
  assert.equal(new URL(page.url()).pathname, baselinePath);
  await titleIssue.locator('h4:focus').waitFor();
  await urlView.getByRole('link', { name: 'Back to validation' }).click();
  await page.waitForURL(base + narrow.path + '#fix-validation');
  await evidence.getByText('Passed', { exact: true }).waitFor();
  assert.deepEqual(errors, [], 'No uncaught errors across the validation workflow');
  console.log('Fix validation: exact URL recheck, no unrelated crawl, linked scope, non-resolution after coverage loss, saved history, keyboard and axe');
} finally {
  await browser.close();
}
