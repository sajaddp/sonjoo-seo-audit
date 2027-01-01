import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const {
  BASE_URL: base, TARGET_URL: target, CHROMIUM_PATH: chromiumPath,
  SCORING_TEST_DATABASE: database, SCORING_TEST_PYTHON: python = 'python3',
} = process.env;
assert(base && target && database, 'Start the dashboard and fixture with an isolated audit store');

const targetUrl = new URL(target);
targetUrl.hostname = 'localhost';
targetUrl.searchParams.set('remove-title', '1');
const legacyTarget = new URL(targetUrl);
legacyTarget.search = '';
const seed = fileURLToPath(new URL('./seed-scoring-history.py', import.meta.url));
const legacyId = execFileSync(python, [seed, database, legacyTarget.href], { encoding: 'utf8' }).trim();
const legacy = '/audits/' + legacyId;
const labels = ['E-E-A-T Evidence', 'AI Search Evidence (GEO)'];
const evidenceRules = ['eeat-ymyl-detection', 'eeat-trust-signals', 'geo-semantic-html', 'geo-pay-per-crawl'];
const browser = await chromium.launch({ executablePath: chromiumPath, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ viewport: { width: 1360, height: 900 }, acceptDownloads: true });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const main = page.locator('main');
  const tabs = page.getByRole('navigation', { name: 'Report sections' });
  const focus = main.getByRole('heading', { name: 'Focus areas', exact: true }).locator('..');
  const exact = (locator, text) => locator.getByText(text, { exact: true });
  const heading = (name) => main.getByRole('heading', { name, level: 1 });
  const reportHeading = () => heading('Audit report').waitFor();

  async function json(path) {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }

  async function audit(categories, includeRules) {
    const query = new URLSearchParams({ url: targetUrl.href, mode: 'single', save: 'false' });
    await page.goto(base + '/run?' + query);
    const plan = main.locator('.run-review');
    const aiHelp = exact(plan, 'Export for AI or connect via MCP');
    await aiHelp.waitFor();
    assert.equal(await exact(plan, 'How it works').isVisible(), false);
    await aiHelp.press('Enter');
    await exact(plan, 'How it works').waitFor();
    assert.match(await exact(plan, 'How it works').getAttribute('href'), /ai\/review-reports\/#export-a-report$/);
    assert.match(await exact(plan, 'Set up MCP').getAttribute('href'), /ai\/mcp\/$/);
    await aiHelp.press('Enter');
    await exact(main, 'Checks and collection').click();
    await exact(main, 'Rule selection for this audit').click();
    await exact(main, 'Select categories').click();
    for (const name of categories) {
      await main.getByRole('checkbox', { name, exact: true }).check();
    }
    if (includeRules) await main.getByLabel('Include rule patterns').fill(includeRules);
    const { temporaryRunId } = await json('/api/runs/current');
    const sent = page.waitForResponse((response) =>
      response.url() === base + '/api/runs' && response.request().method() === 'POST');
    await main.getByRole('button', { name: 'Run audit', exact: true }).click();
    if (temporaryRunId) {
      const dialog = main.getByRole('dialog', { name: 'Replace the unsaved report?' });
      const review = dialog.getByRole('link', { name: /Review or export/ });
      await review.waitFor();
      assert.equal(await review.getAttribute('href'), '/runs/' + temporaryRunId);
      assert.equal(await review.getAttribute('target'), '_blank');
      assert(await dialog.getByRole('button', { name: 'Cancel' }).evaluate(button => document.activeElement === button));
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'hidden' });
      assert.equal((await json('/api/runs/current')).temporaryRunId, temporaryRunId);
      await main.getByRole('button', { name: 'Run audit', exact: true }).click();
      await dialog.getByRole('button', { name: 'Replace and run' }).press('Enter');
    }
    const response = await sent;
    assert.equal(response.request().headers()['x-sonjoo-temporary'], temporaryRunId ?? 'none');
    assert.equal(response.status(), 202, 'The fixture audit started');
    await page.waitForURL('**/runs/*', { timeout: 35000 });
    await reportHeading();
    return new URL(page.url()).pathname;
  }

  async function download(label) {
    await exact(main, 'Export report').click();
    const started = page.waitForEvent('download');
    await main.getByRole('link', { name: label, exact: true }).click();
    const file = await started;
    assert.equal(await file.failure(), null);
    return file.path();
  }

  async function aiExport(path) {
    const trigger = main.getByRole('button', { name: 'Export for AI' });
    await trigger.press('Enter');
    const dialog = main.getByRole('dialog', { name: 'Export for AI' });
    await dialog.getByText(/Nothing is sent automatically/).waitFor();
    assert.match(await exact(dialog, 'Set up MCP').getAttribute('href'), /ai\/mcp\/$/);
    const started = page.waitForEvent('download');
    await dialog.getByRole('link', { name: 'Download AI report' }).click();
    const file = await started;
    assert.equal(file.url(), base + '/api' + path + '/export?format=llm');
    assert.match(await readFile(await file.path(), 'utf8'), /<seo-audit/);
    await context.grantPermissions(['clipboard-write','clipboard-read'], { origin:base });
    const prompt = dialog.getByText(/^Analyze this SEO audit/);
    assert.equal(await prompt.isVisible(), false);
    await exact(dialog, 'Copy prompt').click();
    await exact(dialog, 'Copied').waitFor();
    await exact(dialog, 'Preview prompt').press('Enter');
    await prompt.waitFor();
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), await prompt.innerText());
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state:'hidden' });
    assert(await trigger.evaluate(button => button === document.activeElement));
    await trigger.click();
    assert.equal(await exact(dialog, 'Copied').count(), 0);
    assert.equal(await prompt.isVisible(), false);
    await page.evaluate(() => { Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined }); });
    await exact(dialog, 'Copy prompt').click();
    await exact(dialog, 'Clipboard unavailable. Select the text and copy manually.').waitFor();
    assert(await prompt.isVisible());
    await page.evaluate(() => { delete navigator.clipboard; });
    await dialog.getByRole('button', { name:'Close' }).click();
  }

  await page.goto(base + legacy);
  await reportHeading();
  await exact(main, 'Scoring model v8').waitFor();
  await exact(focus, '81/100').waitFor();
  await exact(focus, '55/100').waitFor();
  assert.equal((await json('/api' + legacy)).result.overallScore, 71);

  const scoreMeter = main.getByRole('meter', { name:'Audit score', exact:true });
  assert.equal(await scoreMeter.count(), 0);
  await exact(main, 'Score details').click();
  await exact(main, '71 / 100').waitFor();
  assert.equal(await scoreMeter.getAttribute('value'), '71');

  const retained = await audit(labels, evidenceRules.join('\n'));
  await exact(main, 'Scoring model v11').waitFor();
  await exact(main, 'Insufficient data').waitFor();
  await exact(main, 'Score details').click();
  await exact(main, 'No score').waitFor();
  await aiExport(retained);
  assert.equal(await main.getByRole('meter', { name: 'Audit score' }).count(), 0);
  for (const label of labels) await exact(focus, label).waitFor();
  assert.equal(await exact(focus, 'Evidence only').count(), 2);

  // Expanding coverage on desktop must not push findings down the page.
  await page.evaluate(() => document.fonts.ready);
  const focusTop = () => focus.evaluate(card => card.getBoundingClientRect().top + window.scrollY);
  const beforeExpansion = await focusTop();
  await exact(main, 'Coverage details').click();
  await exact(main, 'Rules in catalog').waitFor();
  assert.equal(await focusTop(), beforeExpansion);

  await tabs.getByRole('link', { name: 'Issues', exact: true }).click();
  await main.getByRole('navigation', { name: 'Issue views' }).getByRole('link', { name: 'All checks' }).click();
  assert.equal(await main.getByRole('combobox', { name: 'Status', exact: true }).inputValue(), 'all');
  await tabs.getByRole('link', { name: 'Summary', exact: true }).click();
  await main.getByRole('link', { name: 'Evidence only. Review E-E-A-T Evidence findings' }).click();
  await page.waitForURL(/#finding-eeat-/);
  const evidence = main.locator('.report-issue-details');
  for (const id of evidenceRules) {
    await page.goto(`${base}${retained}#finding-${id}`);
    await main.locator(`#finding-${id}`).waitFor();
    const inapplicable = ['eeat-trust-signals', 'geo-pay-per-crawl'].includes(id);
    if (inapplicable) {
      await exact(evidence.locator('.report-issue-meta .report-chip'), 'Not applicable').waitFor();
      await exact(evidence.getByRole('list', { name: 'Page evidence' }), 'Not applicable').waitFor();
    }
    await exact(evidence, inapplicable ? 'Does not apply to the page' : 'Advisory').first().waitFor();
    assert.equal(await evidence.getByRole('heading', { name: 'Suggested fix' }).count(), 0);
    assert.doesNotMatch(await evidence.innerText(), /AI systems struggle|estimated points/i);
    if (id === 'geo-semantic-html') {
      await exact(evidence, 'Technical evidence').click();
      assert.match(await evidence.getByLabel('Technical evidence').innerText(), /"elementCounts"/);
    }
  }
  await tabs.getByRole('link', { name: /^Issues/ }).click();
  await main.getByRole('heading', { name: 'No prioritized fixes' }).waitFor();

  const exported = JSON.parse(await readFile(await download('JSON'), 'utf8'));
  const result = exported.result ?? exported;
  assert.equal(result.overallScore, null);
  assert.equal(result.run.scoringVersion, 11);
  assert.equal(result.ruleCoverage.measuredResults, 0);
  assert.equal(result.ruleCoverage.notApplicableResults, 2);
  assert.equal(result.ruleCoverage.notMeasuredResults, 0);
  assert.equal(result.reportSummary.fixQueue.length, 0);
  assert.deepEqual(result.categoryResults.map(({ categoryId }) => categoryId).sort(), ['eeat', 'geo']);
  for (const category of result.categoryResults) {
    assert.equal(category.score, null);
    assert(category.results.every((row) => row.advisory && row.weight === 0));
  }
  for (const label of ['Offline HTML', 'Markdown', 'AI-readable text']) {
    const text = await readFile(await download(label), 'utf8');
    assert.match(text, /evidence only|evidence-only/i, label);
    assert.doesNotMatch(text, /AI Search Readiness|citation probability/i, label);
  }

  await tabs.getByRole('link', { name: 'Summary', exact: true }).click();
  await main.getByRole('button', { name: 'Save report', exact: true }).click();
  await page.waitForURL('**/audits/*');
  await reportHeading();
  const saved = new URL(page.url()).pathname;
  await aiExport(saved);
  const savedResult = (await json('/api' + saved)).result;
  assert.equal(savedResult.overallScore, null);
  assert.deepEqual(savedResult.reportSummary.focusAreas, result.reportSummary.focusAreas);

  await page.goto(base + saved + '#finding-geo-pay-per-crawl');
  await main.locator('#finding-geo-pay-per-crawl').waitFor();
  await evidence.getByRole('button', { name: 'Load page-level evidence' }).click();
  await exact(evidence.getByRole('list', { name: 'Page evidence' }), 'Does not apply to the page').waitFor();

  await page.goto(base + '/sites');
  await heading('Sites').waitFor();
  const site = main.getByRole('row').filter({ has: page.getByRole('link', { name: 'localhost', exact: true }) });
  await site.getByRole('link', { name: 'Scoring model changed', exact: true }).click();
  await exact(main, 'Scoring models differ. Each audit shows its recorded results.').waitFor();
  await exact(main, 'Not comparable').waitFor();
  const compare = await json('/api' + saved + '/compare');
  assert.equal(compare.previous.auditId, legacyId);
  assert.equal(compare.scoreDelta, null);
  assert(compare.categoryDeltas.every(({ delta }) => delta === null));
  const scores = main.getByRole('region', { name: 'Category score changes' });
  await exact(scores, '81').waitFor();
  assert.equal(await exact(scores, 'Evidence only').count(), 2);

  await page.setViewportSize({ width: 320, height: 780 });
  for (const path of [saved, saved + '#audit-comparison', '/history?domain=localhost', '/sites']) {
    await page.goto(base + path);
    await heading(path === '/sites' ? 'Sites' : path.startsWith('/history') ? 'Reports' : 'Audit report').waitFor();
    if (path.includes('#audit-comparison')) await exact(main, 'Not comparable').waitFor();
    if (path.startsWith('/history')) {
      await exact(main, 'No comparable scores available to plot.').waitFor();
      assert.equal(await main.getByRole('img', { name: /audit score over time/i }).count(), 0);
      await exact(main, 'View 1 recorded score').click();
      const historicalScores = main.getByRole('table', { name: 'Recorded scores' });
      await exact(historicalScores, 'Scoring model v8').waitFor();
      assert.match(await historicalScores.innerText(), /71\s*\/\s*100/);
    }
    if (path === '/sites' || path.startsWith('/history')) {
      const table = main.getByRole('table', { name: path === '/sites' ? 'Site portfolio' : 'Saved audits', exact: true });
      assert(await table.evaluate((element) => element.parentElement.scrollWidth <= element.parentElement.clientWidth),
        `${path} table fits at 320px`);
    }
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${path} fits at 320px`);
    const violations = await page.evaluate(async () => {
      const { violations } = await axe.run(document, { runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] } });
      return violations.map(({ id, nodes }) => [id, nodes.map(({ target }) => target)]);
    });
    assert.deepEqual(violations, [], path);
  }

  await page.setViewportSize({ width: 1360, height: 900 });
  await page.goto(base + legacy);
  await exact(main, 'Customize summary').click();
  await main.getByRole('checkbox', { name: 'Show HTTP status' }).locator('..')
    .getByText('Unavailable in this audit').waitFor();
  assert.equal(await main.locator('.summary-layout [data-widget=http]').count(), 0);
  const core = 'Page basics';
  const mixed = await audit([core, ...labels], ['core-*', ...evidenceRules].join('\n'));
  const mixedResult = (await json('/api' + mixed + '/result')).result;
  assert(Number.isFinite(mixedResult.overallScore));
  await main.getByRole('button', { name: 'Save report', exact: true }).click();
  await page.waitForURL('**/audits/*');
  await reportHeading();
  const mixedSaved = new URL(page.url()).pathname;
  const acrossModels = await json('/api' + mixedSaved + '/compare?' + new URLSearchParams({ against: legacyId }));
  assert.equal(acrossModels.previous.overallScore, 71);
  assert.equal(acrossModels.current.overallScore, mixedResult.overallScore);
  assert.equal(acrossModels.scoringModelChanged, true);
  assert.equal(acrossModels.scoreDelta, null);
  assert(acrossModels.categoryDeltas.every(({ delta }) => delta === null));

  const scored = await audit([core], 'core-*');
  const scoredReport = await json('/api' + scored + '/result');
  const scoredResult = scoredReport.result;
  assert(Number.isFinite(scoredResult.overallScore));
  assert.equal(mixedResult.overallScore, scoredResult.overallScore);
  assert.deepEqual(mixedResult.reportSummary.fixQueue, scoredResult.reportSummary.fixQueue);
  assert.equal(scoredResult.scoreReliability.state, 'incomplete', 'A selective score is provisional');
  assert.equal(scoredResult.scoreHeadlineAvailable, false);
  assert.deepEqual(scoredResult.scoreHeadline, {state:'withheld', value:null, reason:'selected-checks'});
  await exact(main, 'Insufficient data').waitFor();
  assert.equal(await exact(main, 'Provisional measured subset').isVisible(), false);
  const snapshot = main.locator('.report-snapshot');
  assert.equal(await snapshot.locator('.score-ring').count(), 0);
  assert.doesNotMatch(await snapshot.innerText(), /Conservative lower bound|Possible range|Provisional/);
  assert.equal(await main.getByRole('meter', { name: 'Provisional audit score' }).count(), 0);
  assert.equal(await main.getByRole('meter', { name: 'Audit score', exact: true }).count(), 0);

  await exact(snapshot, 'Score details').press('Enter');
  await exact(snapshot, 'Insufficient evidence').waitFor();
  await exact(snapshot, 'Provisional measured subset').waitFor();
  await exact(snapshot, 'Only selected checks ran. Run all checks to assess the site.').waitFor();
  assert.doesNotMatch(await snapshot.innerText(), /0\.00 \/ 100/);

  // Share the CLI fixtures, including an archived report without a published headline.
  const fixtures = JSON.parse(await readFile(new URL('../fixtures/score-headlines.json', import.meta.url)));
  const sample = JSON.parse(await readFile(new URL('../../docs/examples/crawl-report.json', import.meta.url)));
  for (const { result, headline, label } of [...fixtures, { ...sample, label: 'Insufficient evidence' }]) {
    const saved = { ...result, scoreHeadline: result.scoringVersion ? undefined : headline };
    await page.route(base + '/api' + scored + '/result', route =>
      route.fulfill({ json: { ...scoredReport, result: { ...saved, url: scoredResult.url, categoryResults: scoredResult.categoryResults } } }),
    { times: 1 });
    await page.reload();
    await reportHeading();
    await exact(snapshot, 'Score details').click();
    await exact(snapshot, label).waitFor();
    if (result === sample.result) {
      await exact(snapshot, 'Provisional measured subset').waitFor();
      assert.equal(await snapshot.getByRole('meter').count(), 0);
    }
  }

  // An informative interval keeps the minimum score and explains both bounds.
  await page.route(base + '/api' + scored + '/result', route => route.fulfill({ json: {
    ...scoredReport, result: {
      ...scoredResult, overallScore: 81, overallScoreExact: 81, scoreHeadlineAvailable: true,
      scoreHeadline: { state: 'provisional', value: 69.85, reason: 'lower-bound' },
      categoryResults: [{ ...scoredResult.categoryResults[0], results: [
        { ruleId: 'core-title-present', status: 'not-measured', scoringRole: 'unmeasured',
          reason: 'could-not-verify', message: 'Page content unavailable' },
        { ruleId: 'core-title-unique', status: 'not-measured', scoringRole: 'not-applicable', reason: 'needs-crawl' },
        { ruleId: 'core-description-present', status: 'not-measured', scoringRole: 'unknown-applicability' },
      ] }],
      scoreReliability: { ...scoredResult.scoreReliability, lowerBound: 69.859, upperBound: 92.18 },
    },
  } }), { times: 1 });
  await page.reload();
  await reportHeading();
  const minimumScore = exact(snapshot, '69.85 / 100');
  assert.equal(await minimumScore.isVisible(), false);
  const range = exact(snapshot, 'Estimated range 69.85–92.18 / 100.');
  assert.equal(await range.isVisible(), false);
  await exact(snapshot, 'Score details').press('Enter');
  await minimumScore.waitFor();
  await range.waitFor();
  await exact(snapshot, 'Provisional measured subset').waitFor();
  assert.doesNotMatch(await snapshot.innerText(), /Conservative lower bound|Possible range/);
  assert.equal(await snapshot.getByRole('meter').count(), 0);
  await main.getByText(/Missing measurements may raise the minimum score/).waitFor();
  await snapshot.getByRole('link', { name: 'Not measured (1)' }).click();
  const statusFilter = main.getByRole('combobox', { name: 'Status', exact: true });
  await statusFilter.waitFor();
  assert.equal(await statusFilter.inputValue(), 'not-measured');
  const results = main.locator('#report-findings .report-issue-row');
  for (const [status, label] of [['not-measured', 'Not measured'], ['not-applicable', 'Not applicable'],
    ['unknown-applicability', 'Unknown applicability']]) {
    await statusFilter.selectOption(status);
    await exact(results, label).waitFor();
    assert.equal(await results.count(), 1);
  }
  await page.goto(base + scored + '#crawl-explorer');
  await main.getByText(/The Pages view requires a crawl with a URL inventory/).waitFor();
  await main.getByRole('link', { name: 'Choose another audit' }).waitFor();
  assert.equal(new URL(page.url()).hash, '#report');
  await exact(main, 'Customize summary').click();
  assert.equal(await main.locator('.summary-layout [data-widget=http]').count(), 0);
  await main.getByRole('checkbox', { name: 'Show HTTP status' }).locator('..')
    .getByText('Unavailable in this audit').waitFor();
  const recentPath = '/api/audits?limit=6';
  const [row] = await json(recentPath);
  // Home refreshes the list again when the live stream announces the completed audit.
  await page.route(base + recentPath, route => route.fulfill({ json: [{ ...row,
    overallScore: 81, scoreHeadlineAvailable: true,
    scoreReliability: { state: 'incomplete', lowerBound: 69.859, upperBound: 92.18 } }] }));
  await page.goto(base);
  await exact(main.locator('.overview-reports'), '69.85 / 100').waitFor();
  await exact(main.locator('.overview-reports'), '69.85 / 100 minimum').waitFor();
  await page.evaluate(() => localStorage.setItem('sonjoo-language', 'fa'));
  await page.reload();
  const minimum = exact(main.locator('.overview-reports'), '69.85 / 100 حداقل');
  await minimum.waitFor();
  assert.equal(await minimum.locator('bdi').getAttribute('dir'), 'ltr');
  await page.evaluate(() => localStorage.removeItem('sonjoo-language'));
  await page.unroute(base + recentPath);

  const narrowAudit = await audit(labels, 'geo-semantic-html\ngeo-pay-per-crawl');
  await page.goto(base + '/activity?run=' + narrowAudit.split('/').at(-1));
  const recent = main.getByRole('region', { name: 'Recent rule results' });
  await exact(recent, 'Advisory').waitFor();
  await exact(recent, 'Not measured').waitFor();
  assert.equal(await recent.getByText(/^(Passed|Failed|Warning)$/).count(), 0);
  assert.deepEqual(errors, [], 'No dashboard errors during the scoring workflow');
} finally {
  await browser.close();
}

console.log('Scoring model, advisory evidence, exports, versioned history, and comparison checked.');
