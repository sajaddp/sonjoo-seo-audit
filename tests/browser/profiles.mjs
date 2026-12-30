import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, stat } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const { BASE_URL: base, TARGET_URL: target, SECOND_TARGET_URL: second, PROFILE_TEST_DATABASE: database } = process.env;
assert(base && target && second && database, 'Start an isolated dashboard and fixture sites before running this test');
assert((await stat(database)).isFile(), 'The test dashboard must use a dedicated SQLite database');
const site = new URL('/inventory', target).href;
const other = new URL('/inventory', second).href;
assert.equal(new URL(site).hostname, new URL(other).hostname);
assert.notEqual(new URL(site).origin, new URL(other).origin);
const entry = (path) => new URL(path, site).href;
const profilesUrl = (url) => '/sites?' + new URLSearchParams({ profileSite: url }) + '#crawl-profiles';
const newAuditUrl = (url) => '/run?' + new URLSearchParams({ url });
const primary = 'Inventory daily';
const named = 'Focused collection';
const otherName = 'Second origin';
const listName = 'Two explicit pages';
const rule = 'core-title-present';
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ viewport: { width: 1360, height: 900 }, colorScheme: 'light', reducedMotion: 'reduce' });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const main = page.locator('main');
  const profilePanel = main.getByRole('region', { name: 'Crawl profiles', exact: true });
  const form = profilePanel.locator('.profile-editor');
  const setup = main.locator('#audit-setup');
  const selectedProfile = setup.getByRole('combobox', { name: 'Crawl profile', exact: true });
  const limit = setup.getByRole('spinbutton', { name: 'Page limit', exact: true });
  await page.goto(base);

  async function json(path) {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }

  async function profilesFor(url) {
    return json('/api/profiles?' + new URLSearchParams({ url }));
  }

  async function checkAccessibility(selector, where) {
    const violations = await page.evaluate(async (scope) => (await axe.run(scope, {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] },
    })).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })), selector);
    assert.deepEqual(violations, [], `No detected WCAG A/AA violations in ${where}`);
  }

  async function capture(name) {
    const directory = process.env.PROFILE_SCREENSHOTS;
    if (!directory) return;
    await mkdir(directory, { recursive: true });
    await page.screenshot({ path: join(directory, `crawl-profiles-${name}.png`), animations: 'disabled' });
  }

  async function section(scope, label) {
    const toggle = scope.locator('summary').filter({ hasText: new RegExp('^' + label + '$') });
    if (!await toggle.evaluate((element) => element.parentElement.open)) await toggle.press('Enter');
  }

  async function showSite(url) {
    await page.goto(base + profilesUrl(url));
    await profilePanel.getByRole('heading', { name: new URL(url).origin, exact: true }).waitFor();
    await profilePanel.getByRole('button', { name: 'New crawl profile', exact: true }).waitFor();
  }

  async function createProfile({ name, scope = 'crawl', max, depth, concurrency, exclusion, urls, preferred = false }) {
    await profilePanel.getByRole('button', { name: 'New crawl profile', exact: true }).press('Enter');
    await form.getByRole('textbox', { name: 'Profile name', exact: true }).fill(name);
    await form.getByRole('combobox', { name: 'Crawl scope', exact: true }).selectOption(scope);
    if (urls) await form.getByLabel('URLs, one per line').fill(urls.join('\n'));
    if (max) await form.getByRole('spinbutton', { name: 'Page limit', exact: true }).fill(String(max));
    if (preferred) await form.getByRole('checkbox', { name: /site default/i }).check();
    await section(form, 'Fetch and network settings');
    if (depth != null) await form.getByRole('spinbutton', { name: 'Crawl depth limit', exact: true }).fill(String(depth));
    if (concurrency) await form.getByRole('spinbutton', { name: 'Concurrent requests', exact: true }).fill(String(concurrency));
    await form.getByRole('spinbutton', { name: 'Request timeout (milliseconds)', exact: true }).fill('4500');
    await form.getByRole('checkbox', { name: 'Check external links', exact: true }).uncheck();
    if (exclusion) {
      await section(form, 'URL filters');
      await form.getByLabel('Exclude URL patterns').fill(exclusion);
      if (preferred) {
        await form.getByLabel('Skip links by CSS selector').fill('a[href="/inventory/missing"]');
        await form.getByLabel('Crawler profiles').fill('Applebot');
      }
    }
    await section(form, 'Rule selection');
    await form.getByLabel('Include rule patterns').fill(rule);
    await form.getByRole('button', { name: 'Save profile', exact: true }).press('Enter');
    await profilePanel.getByRole('button', { name: `Edit ${name}`, exact: true }).waitFor();
  }

  async function showAudit(url, profile) {
    await page.goto(base + newAuditUrl(url));
    await selectedProfile.locator(`option[value="${profile}"]`).waitFor({ state: 'attached' });
    assert.equal(await selectedProfile.inputValue(), String(profile));
    await section(setup, 'Checks and collection');
  }

  async function audit() {
    const submitted = page.waitForResponse((response) =>
      new URL(response.url()).pathname === '/api/runs' && response.request().method() === 'POST');
    await setup.getByRole('button', { name: 'Run audit', exact: true }).press('Enter');
    const response = await submitted;
    if (response.status() !== 202) assert.fail(`Audit returned ${response.status()}: ${await response.text()}`);
    await page.waitForURL(/\/(?:audits|runs)\/[^/#]+$/, { timeout: 50000 });
    await main.getByRole('heading', { name: 'Audit report', exact: true }).waitFor();
    const path = new URL(page.url()).pathname;
    return { path, report: await json('/api' + path + (path.startsWith('/runs/') ? '/result' : '')),
      submitted: response.request().postDataJSON() };
  }

  function settings(report) { return report.audit.run; }

  function observed(report, included, excluded) {
    const coverage = report.result.coverage.pages;
    assert(coverage.includes(included), `Expected measured URL ${included}; got ${coverage.join(', ')}`);
    assert(!coverage.includes(excluded), `The crawl should exclude ${excluded}`);
    assert.deepEqual(report.result.categoryResults.flatMap((category) => category.results.map((item) => item.ruleId)), [rule]);
  }

  await showSite(site);
  await createProfile({ name: primary, max: 3, depth: 2, concurrency: 2, exclusion: '/inventory/b', preferred: true });
  await createProfile({ name: named, max: 4, depth: 1, concurrency: 3, exclusion: '/inventory/a' });
  const savedA = await profilesFor(site);
  const defaultId = savedA.find(({ isDefault }) => isDefault).id;
  const namedId = savedA.find(({ name }) => name === named).id;
  assert.equal(savedA.length, 2);
  assert.equal(savedA.find(({ id }) => id === defaultId).name, primary);
  await checkAccessibility('#crawl-profiles', 'site profiles on desktop');
  await capture('saved');
  await page.reload();
  await profilePanel.getByRole('button', { name: `Edit ${primary}`, exact: true }).waitFor();
  assert.deepEqual(await profilesFor(site), savedA, 'Saved profiles persist on navigation and reload');

  await showSite(other);
  await profilePanel.getByText('No crawl profiles saved for this site.', { exact: true }).waitFor();
  await createProfile({ name: otherName, scope: 'single', preferred: true });
  const secondList = ['/inventory/a', '/inventory/b'].map((path) => new URL(path, other).href);
  await createProfile({ name: listName, scope: 'list', urls: secondList });
  const savedB = await profilesFor(other);
  assert.equal(savedB.length, 2);
  assert.equal(savedB[0].name, otherName);
  assert.notEqual(savedB[0].id, defaultId);
  await showAudit(other, savedB[0].id);
  assert(await setup.getByRole('radio', { name: 'Single page', exact: true }).isChecked());
  const secondAudit = await audit();
  assert.equal(settings(secondAudit.report).siteProfile.id, savedB[0].id);
  assert.deepEqual(secondAudit.report.result.coverage.pages, [other]);
  await showAudit(other, savedB[0].id);
  await selectedProfile.selectOption(String(savedB.find(({ name }) => name === listName).id));
  assert(await setup.getByRole('radio', { name: 'URL list', exact: true }).isChecked());
  const listAudit = await audit();
  assert.deepEqual(settings(listAudit.report).effectiveOptions.seedUrls, secondList);
  assert.deepEqual([...listAudit.report.result.coverage.pages].sort(), [...secondList].sort());
  const crossOrigin = await page.request.post(base + '/api/runs', { data: { url: other, profileId: defaultId } });
  assert.equal(crossOrigin.status(), 404, 'A saved profile cannot be used at another port on the same host');
  const invalid = await page.request.post(base + '/api/profiles', {
    data: { url: other, name: 'Unsupported setting', config: { _runtime: { test: true } } },
  });
  assert.equal(invalid.status(), 400, 'Site configuration cannot write protected runtime settings');

  await showAudit(site, defaultId);
  assert.equal(await limit.inputValue(), '3');
  await section(setup, 'Fetch and crawl settings');
  const depth = setup.getByRole('spinbutton', { name: 'Crawl depth limit', exact: true });
  assert.equal(await depth.inputValue(), '2');
  assert.equal(await setup.getByRole('spinbutton', { name: 'Concurrent requests', exact: true }).inputValue(), '2');
  const { capabilities } = await json('/api/info');
  const browserHelp = setup.getByText(/^No compatible browser found/);
  if (capabilities.browserRender) await setup.locator('#audit-render:enabled').waitFor();
  else await browserHelp.waitFor();
  assert.equal(await browserHelp.isVisible(), !capabilities.browserRender);
  assert.equal(await setup.locator('#audit-render:enabled').isVisible(), capabilities.browserRender);
  await setup.locator('#audit-text').check();
  const baseline = await audit();
  assert.equal(settings(baseline.report).effectiveConfig.crawler.record_text, true);
  const baselineId = baseline.path.split('/').at(-1);
  assert.equal(settings(baseline.report).siteProfile.id, defaultId);
  assert.equal(settings(baseline.report).effectiveOptions.maxPages, 3);
  assert.equal(settings(baseline.report).maxDepth, 2);
  assert.equal(settings(baseline.report).effectiveConfig.crawler.max_depth, 2);
  assert.equal(settings(baseline.report).effectiveOptions.concurrency, 2);
  assert.deepEqual(settings(baseline.report).effectiveConfig.crawler.exclude, ['/inventory/b']);
  const selectors = ['a[href="/inventory/missing"]'];
  assert.deepEqual(settings(baseline.report).effectiveConfig.crawler.exclude_link_selectors, selectors);
  assert.deepEqual(settings(baseline.report).effectiveConfig.crawler.comparison_agents, ['Applebot']);
  assert.deepEqual(baseline.report.result.extras.linkExclusions.selectors, selectors);
  assert(baseline.report.result.extras.linkExclusions.examples.some(item => item.target === entry('/inventory/missing')));
  observed(baseline.report, entry('/inventory/a'), entry('/inventory/b'));

  await showAudit(site, defaultId);
  await section(setup, 'URL filters for this audit');
  await setup.getByLabel('Exclude URL patterns').fill('/inventory/a');
  await section(setup, 'Fetch and crawl settings');
  await depth.fill('');
  await limit.fill('10001');
  await setup.getByRole('checkbox', { name: 'Save report to history', exact: true }).uncheck();
  const oneOff = await audit();
  assert(oneOff.path.startsWith('/runs/'), 'The override can be retained as a temporary audit');
  assert.equal(settings(oneOff.report).effectiveOptions.maxPages, 10001);
  assert.equal(oneOff.submitted.maxDepth, null, 'Clearing the inherited limit explicitly removes it for this audit');
  assert.equal(settings(oneOff.report).maxDepth ?? null, null);
  assert.equal(settings(oneOff.report).effectiveConfig.crawler.max_depth ?? null, null);
  assert.deepEqual(settings(oneOff.report).effectiveConfig.crawler.exclude, ['/inventory/a']);
  observed(oneOff.report, entry('/inventory/b'), entry('/inventory/a'));
  assert.deepEqual(await profilesFor(site), savedA, 'One-off overrides never modify either saved profile');
  await main.getByRole('button', { name: 'Save report', exact: true }).press('Enter');
  await page.waitForURL(/\/audits\/[^/#]+$/);
  const savedOverride = await json('/api' + new URL(page.url()).pathname);
  assert.deepEqual(settings(savedOverride).effectiveConfig, settings(oneOff.report).effectiveConfig);

  await showSite(site);
  await page.setViewportSize({ width: 390, height: 844 });
  await profilePanel.getByRole('button', { name: `Edit ${primary}`, exact: true }).press('Enter');
  await form.getByRole('heading', { name: 'Edit crawl profile', exact: true }).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await checkAccessibility('#crawl-profiles', 'the profile editor on mobile');
  await capture('edit-mobile');
  await form.getByRole('spinbutton', { name: 'Page limit', exact: true }).fill('5000000');
  await section(form, 'URL filters');
  await form.getByLabel('Exclude URL patterns').fill('/inventory/a');
  await form.getByRole('button', { name: 'Save profile', exact: true }).press('Enter');
  await profilePanel.getByRole('button', { name: `Edit ${primary}`, exact: true }).waitFor();
  const edited = (await profilesFor(site)).find(({ id }) => id === defaultId);
  assert.equal(edited.options.maxPages, 5000000);
  assert.deepEqual(edited.config.crawler.exclude, ['/inventory/a']);
  assert.deepEqual(await profilesFor(other), savedB);
  assert.deepEqual(settings(await json('/api' + baseline.path)), settings(baseline.report),
    'Editing a saved profile preserves the historical run options, config and profile provenance');

  await page.setViewportSize({ width: 1360, height: 900 });
  await page.goto(base + baseline.path);
  const profileResponse = Promise.withResolvers();
  await page.route(/\/api\/profiles\?/, async (route) => {
    await profileResponse.promise;
    await route.continue();
  }, { times: 1 });
  try {
    await main.getByRole('link', { name: 'Audit again', exact: true }).press('Enter');
    await selectedProfile.locator('option[value="recorded"]').waitFor({ state: 'attached' });
    assert.equal(await selectedProfile.inputValue(), 'recorded');
    assert.equal(await limit.inputValue(), '3');
  } finally {
    profileResponse.resolve();
  }
  await selectedProfile.and(setup.locator('select:enabled')).waitFor();
  assert(await setup.locator('#audit-text').isChecked());
  await setup.locator('#audit-text').uncheck();
  const repeat = await audit();
  assert.equal(repeat.submitted.config.crawler.record_text, false);
  assert.notEqual(settings(repeat.report).effectiveConfig.crawler.record_text, true);
  assert.equal(repeat.submitted.sourceAuditId, baselineId);
  assert.equal(settings(repeat.report).sourceAuditId, baselineId);
  assert.equal(settings(repeat.report).effectiveOptions.maxPages, 3);
  assert.equal(settings(repeat.report).maxDepth, 2);
  assert.equal(settings(repeat.report).effectiveConfig.crawler.max_depth, 2);
  assert.deepEqual(settings(repeat.report).effectiveConfig.crawler.exclude_link_selectors, selectors);
  observed(repeat.report, entry('/inventory/a'), entry('/inventory/b'));

  await showAudit(site, defaultId);
  assert.equal(await limit.inputValue(), '5000000');
  await selectedProfile.selectOption(String(namedId));
  assert.equal(await limit.inputValue(), '4');
  const selected = await audit();
  assert.equal(settings(selected.report).siteProfile.id, namedId);
  assert.equal(settings(selected.report).maxDepth, 1);
  assert.equal(settings(selected.report).effectiveConfig.crawler.max_depth, 1);
  observed(selected.report, entry('/inventory/b'), entry('/inventory/a'));

  await page.goto(base + '/schedules');
  await main.getByText('Create a schedule', { exact: true }).last().press('Enter');
  const scheduleForm = main.locator('.lib-new-schedule-form');
  const domainPicker = scheduleForm.getByRole('combobox', { name: 'Domain to schedule' });
  await domainPicker.selectOption(new URL(site).hostname);
  const source = scheduleForm.getByRole('combobox', { name: 'Saved audit', exact: true });
  await source.selectOption(baselineId);
  const scheduleProfile = scheduleForm.getByRole('combobox', { name: 'Schedule crawl profile', exact: true });
  await scheduleProfile.selectOption(String(namedId));
  await scheduleForm.getByRole('button', { name: 'Create schedule', exact: true }).press('Enter');
  const scheduleCard = main.getByRole('article', { name: `Schedule for ${new URL(site).hostname}` });
  await scheduleCard.getByText(named, { exact: true }).waitFor();
  await scheduleCard.getByText('Local regression alerts · Off').click();
  await scheduleCard.getByLabel('Score drop').fill('5');
  await scheduleCard.getByLabel('Affected URLs').fill('3');
  await scheduleCard.getByText('Save alert thresholds').click();
  await scheduleCard.getByText('Local regression alerts · On').waitFor();
  const scheduledFor = async () => (await json('/api/schedules')).find(({ origin }) => origin === new URL(site).origin);
  const schedule = await scheduledFor();
  assert.equal(schedule.profileId, namedId);
  assert.equal(schedule.profileMode, 'named');

  // Advance only this isolated test schedule. The production scheduler still claims and runs it normally.
  async function runSchedule(previousAuditId) {
    execFileSync(process.env.PROFILE_TEST_PYTHON ?? 'python3', ['-c', [
      'import sqlite3, sys, time',
      'with sqlite3.connect(sys.argv[1]) as db:',
      '    schedule = int(sys.argv[2])',
      '    due = db.execute("SELECT COALESCE(MAX(due_at)+1,?) FROM crawl_schedule_runs WHERE schedule_id=?", (int(time.time())-2, schedule)).fetchone()[0]',
      '    result = db.execute("UPDATE crawl_schedules SET next_at=? WHERE id=?", (due, schedule))',
      '    assert result.rowcount == 1',
    ].join('\n'), database, String(schedule.id)]);
    const deadline = Date.now() + 45000;
    do {
      const state = await scheduledFor();
      const [run] = state.runs;
      if (run?.status === 'failed') assert.fail(JSON.stringify(run));
      if (run?.auditId && run.auditId !== previousAuditId) {
        return { run, report: await json('/api/audits/' + run.auditId) };
      }
      await new Promise((resolve) => setTimeout(resolve, 200));
    } while (Date.now() < deadline);
    throw new Error('The due schedule did not produce an audit');
  }
  const namedRun = await runSchedule();
  assert.equal(namedRun.report.audit.source, 'schedule');
  assert.equal(settings(namedRun.report).siteProfile.id, namedId);
  assert.equal(settings(namedRun.report).effectiveOptions.maxPages, 4);
  assert.equal(settings(namedRun.report).maxDepth, 1);
  assert.equal(settings(namedRun.report).effectiveConfig.crawler.max_depth, 1);
  observed(namedRun.report, entry('/inventory/b'), entry('/inventory/a'));
  await section(scheduleCard, 'Change crawl profile');
  const binding = scheduleCard.getByRole('combobox', { name: 'Schedule crawl profile', exact: true });
  await binding.locator('option').filter({ hasText: named }).waitFor({ state: 'attached' });
  await binding.selectOption('default');
  await scheduleCard.getByRole('button', { name: 'Save schedule profile', exact: true }).press('Enter');
  await scheduleCard.getByText(`Site default · ${primary}`, { exact: true }).waitFor();
  const defaultRun = await runSchedule(namedRun.run.auditId);
  assert.equal(settings(defaultRun.report).siteProfile.id, defaultId);
  assert.equal(settings(defaultRun.report).effectiveOptions.maxPages, 5000000);
  assert.equal(settings(defaultRun.report).maxDepth, 2);
  assert.equal(settings(defaultRun.report).effectiveConfig.crawler.max_depth, 2);
  assert.equal(settings(defaultRun.report).siteProfile.updatedAt, edited.updatedAt);
  assert.deepEqual(settings(await json('/api' + baseline.path)), settings(baseline.report));
  assert.deepEqual(settings(await json('/api/audits/' + namedRun.run.auditId)), settings(namedRun.report));
  await page.reload();
  await scheduleCard.getByText(`Site default · ${primary}`, { exact: true }).waitFor();
  await checkAccessibility('.lib-schedule-list', 'the scheduled crawl profile on desktop');
  await capture('schedule');
  const sparseResponse = await page.request.post(base + '/api/profiles', {
    data: { url: other, name: 'Timeout only', options: { timeout: 5000 } },
  });
  assert.equal(sparseResponse.status(), 201);
  const sparse = await sparseResponse.json();
  await page.goto(base + '/run?' + new URLSearchParams({ url: other, profileId: String(sparse.id) }));
  await selectedProfile.locator(`option[value="${sparse.id}"]`).waitFor({ state: 'attached' });
  assert.equal(await selectedProfile.inputValue(), String(sparse.id));
  assert(await setup.getByRole('radio', { name: 'Single page', exact: true }).isChecked(),
    'A profile with an unspecified scope uses the engine defaults');
  // Simulate installing a browser while preparing an audit.
  let installed = false;
  await page.route('**/api/info', async route => {
    const response = await route.fetch();
    const info = await response.json();
    Object.assign(info.capabilities, { browserRender: installed, chromiumOnly: false });
    await route.fulfill({ response, json: info });
  });
  await page.goto(base + '/run');
  await browserHelp.waitFor();
  assert.equal(await setup.getByRole('link', { name: 'Download Google Chrome' }).getAttribute('href'), 'https://www.google.com/chrome/');
  assert.equal(await setup.getByRole('link', { name: 'Download Microsoft Edge' }).getAttribute('href'), 'https://www.microsoft.com/edge/download');
  await setup.locator('#audit-address').fill(site);
  await setup.locator('#run-audit:enabled').waitFor();
  const retry = setup.getByRole('button', { name: 'Check again' });
  await Promise.all([page.waitForResponse('**/api/info'), retry.press('Enter')]);
  await browserHelp.waitFor();
  assert(await retry.evaluate(button => button === document.activeElement));
  installed = true;
  await retry.press('Enter');
  await setup.locator('#audit-render:enabled:focus').waitFor();
  assert.equal(await setup.locator('#audit-address').inputValue(), site);
  assert.equal(await browserHelp.isVisible(), false);
  assert.deepEqual(errors, [], 'No uncaught errors across the crawl profile workflow');
  console.log('Crawl profiles: exact-origin isolation, saved and temporary settings, frozen replay, actual named/default scheduler runs, keyboard and axe');
} finally {
  await browser.close();
}
