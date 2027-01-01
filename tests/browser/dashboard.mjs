import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
assert(base, 'Start the dashboard first');
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH,
  headless: true,
  args: ['--no-sandbox'],
});

try {
  const context = await browser.newContext({ colorScheme: 'light', permissions: ['clipboard-read', 'clipboard-write'] });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(base);
  await page.getByRole('heading', { name: 'Audit overview', exact: true }).waitFor();
  const saved = await page.evaluate(async () => (await fetch('/api/audits?limit=1')).json());
  assert(saved.length, 'The workflow should seed the dashboard with a real report');
  const report = `/audits/${saved[0].auditId}`;
  const routes = [
    ['/', 'Audit overview'], ['/run', 'New audit'], ['/sites', 'Sites'], ['/history', 'Reports'],
    ['/schedules', 'Schedules'], ['/activity', /Activity/i], ['/logs', 'Log analysis'], ['/tools', 'SEO tools'], ['/settings', 'Settings'], [report, 'Audit report'],
    ['/tools/utm', 'UTM link builder'], ['/tools/draft', 'Draft content analysis'], ['/tools/keyword-gaps', 'Competitor keyword gaps'],
    ['/runs/2026-01-01-404404', 'Report unavailable'], ['/donate', 'Support Sonjoo'], ['/license', 'MIT License'],
  ];

  for (const width of [320, 390, 760, 761, 920, 1024, 1280, 1360, 1440, 1720, 1920]) {
    await page.setViewportSize({ width, height: 900 });
    for (const [path, title] of routes) {
      const response = await page.goto(base + path);
      assert.equal(response.status(), 200, path);
      await page.getByRole('heading', { name: title, level: 1 }).waitFor();
      await page.evaluate(() => document.fonts.ready);
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${path} fits at ${width}px`);
      assert.equal(await page.locator('.route-loading').count(), 0, `Route finished loading: ${path}`);
      assert.equal(await page.locator('main').count(), 1);
      assert.equal(await page.locator('#sidebar').evaluate(node => node.offsetWidth), width <= 920 ? 0 : 216,
        'Only the viewport and user preference determine navigation width on ' + path);
    }
  }

  await page.goto(base + '/tools');
  await page.getByRole('main').getByRole('link', { name: 'UTM link builder' }).waitFor();
  assert.equal(await page.locator('main input, main textarea, main select').count(), 0);
  await page.getByRole('link', { name: 'UTM link builder' }).click();
  await page.waitForURL(base + '/tools/utm');
  await page.getByLabel('Destination', { exact: true }).fill('https://example.org/');
  await page.getByLabel('Source', { exact: true }).fill('newsletter');
  await page.getByLabel('Medium', { exact: true }).fill('email');
  await page.getByLabel('Campaign name').fill('spring');
  assert.equal(await page.getByLabel('Campaign URL').inputValue(), 'https://example.org/?utm_source=newsletter&utm_medium=email&utm_campaign=spring');
  assert.equal(await page.locator('#sidebar a[href="/tools"]').getAttribute('aria-current'), 'location');
  await page.getByRole('main').getByRole('link', { name: 'SEO tools' }).click();
  await page.getByRole('link', { name: 'Competitor keyword gaps' }).click();
  await page.waitForURL(base + '/tools/keyword-gaps');
  await page.getByLabel('Reference domain').fill('example.org');
  await page.getByLabel('Competitors (comma separated)').fill('example.net');
  await page.getByLabel('Ranking observations').setInputFiles({
    name: 'rankings.json', mimeType:'application/json', buffer:Buffer.from(await page.locator('main pre').textContent()),
  });
  await page.getByText('seo · Confirmed gap').waitFor();
  await page.getByLabel('Query contains').fill('unrelated');
  assert.equal(await page.getByRole('button', {name:'Export results'}).count(),0);
  await page.getByText('Compare content with organic results').click();
  const organic = { query: 'care', engine: 'Google', date: '2026-01-02', location: 'UK', device: 'mobile', language: 'en', intent: 'guide',
    target: { url: 'https://example.org/', html: '<main>Learn to maintain a bicycle with ten small steps in this guide.</main>' },
    results: ['a','b','b','shop','skip','blocked'].map((host, i) => ({
      url: 'https://' + host + '.example.org/' + i, position: i + 1, intent: i === 3 ? 'shop' : 'guide',
      html: '<main>Check tire pressure before every ride to reduce the risk of punctures ' + i + '</main>',
    })) };
  await page.getByLabel('Organic results JSON').setInputFiles({
    name: 'organic.json', mimeType:'application/json', buffer:Buffer.from(JSON.stringify(organic)),
  });
  await page.getByRole('checkbox', {name: /skip.example/}).uncheck();
  const reads = [];
  await page.route('**/api/measurements', route => {
    const data = route.request().postDataJSON();
    assert.equal(data.action, 'organic-text');
    assert.equal(data.fetch, false);
    reads.push(data.url);
    return data.url.includes('blocked') ? route.fulfill({ status: 400, json: {error:{message:'Blocked by robots.txt.'}} }) : route.continue();
  });
  await page.getByText('Compare selected pages').click();
  await page.getByText(/tire pressure · 2 sources/).click();
  await page.locator('details[open] > p').getByText('https://a.example.org/0', { exact: true }).waitFor();
  assert.equal(reads.length, 4);
  for (const reason of ['Duplicate domain', 'Different or missing intent', 'Blocked by robots.txt.', 'Excluded'])
    assert(await page.getByText(reason, { exact: true }).isVisible());
  await page.getByRole('checkbox', {name: /a.example/}).uncheck();
  assert.equal(await page.getByText(/tire pressure · 2 sources/).count(), 0);
  organic.target.html = 'Too short';
  organic.results.unshift({ ...organic.results[0], url: organic.target.url });
  await page.getByLabel('Organic results JSON').setInputFiles({
    name: 'invalid-target.json', mimeType:'application/json', buffer:Buffer.from(JSON.stringify(organic)),
  });
  await page.getByText('Compare selected pages').click();
  await page.getByText(/Insufficient evidence/).waitFor();
  assert.equal(reads.length, 5);
  await page.unroute('**/api/measurements');
  const requirements = await page.evaluate(async () => {
    const { taskCheck } = await import('/workbench/replay.js');
    const panel = taskCheck('<title>Title only</title><p>Contact</p><p>us</p><span hidden id="name">Send</span><button aria-labelledby="name"></button>',
      'https://example.test/', false, {title:'Contact', requirements:'Text: Contact us\nText: Title only\nText: Send\nButton: Send'});
    document.querySelector('main').append(panel);
    panel.querySelector('button').click();
    return [...panel.querySelectorAll('li')].map(item=>item.textContent);
  });
  assert.deepEqual(requirements, ['Present · Text: Contact us','Missing in capture · Text: Title only',
    'Missing in capture · Text: Send','Present · Button: Send']);

  // A reload retrieves notes from the local database, independent of browser storage.
  const mountNotes = () => page.evaluate(async () => {
    const {checklist, targetEditor} = await import('/workbench/tools.js');
    document.querySelector('main').append(checklist('review.test'),targetEditor({url:'https://review.test/one'},{}));
  });
  await mountNotes();
  await page.getByText('Manual review', {exact:true}).click();
  await page.getByLabel('New task').fill('Review landing page');
  await page.getByRole('button',{name:'Add task'}).click();
  await page.getByText('Saved locally.', {exact:true}).waitFor();
  await page.getByText(/Normal · Review landing page/).click();
  await page.getByLabel('Review notes').fill('Check the title');
  await page.getByText('Saved locally.', {exact:true}).waitFor();
  await page.getByText('Target phrase', {exact:true}).click();
  const targetPhrase = page.getByLabel('Target for this URL');
  await targetPhrase.fill('خانه سبز');
  await page.getByRole('button',{name:'Save target'}).click();
  await page.getByText('Saved locally.', {exact:true}).nth(1).waitFor();
  await page.reload();
  await page.getByRole('heading', { name: 'Competitor keyword gaps', level: 1 }).waitFor();
  await mountNotes();
  await page.getByText('Manual review', {exact:true}).click();
  await page.getByText(/Normal · Review landing page/).click();
  assert.equal(await page.getByLabel('Review notes').inputValue(), 'Check the title');
  await page.getByText('Target phrase', {exact:true}).click();
  await page.getByRole('button',{name:'Save target'}).waitFor();
  await page.waitForFunction(()=>document.querySelector('fieldset input[maxlength="180"]')?.value==='خانه سبز');

  await page.goto(base + '/logs');
  const logProject = page.getByLabel('Project', { exact: true });
  await logProject.fill('fixtur');
  await page.getByText('Log format and resource limits').click();
  await page.getByLabel('Access log filenames').fill('access.log');
  await page.getByLabel('Fallback host').fill('site.test');
  await page.getByLabel('Trusted proxy CIDRs').fill('10.0.0.0/8');
  await logProject.fill('fixture');
  assert.equal(await page.getByLabel('Access log filenames').inputValue(), 'access.log');
  assert.equal(await page.getByLabel('Fallback host').inputValue(), 'site.test');
  assert.equal(await page.getByLabel('Trusted proxy CIDRs').inputValue(), '10.0.0.0/8');
  await page.getByLabel('Trusted proxy CIDRs').fill('');
  await page.getByRole('button', { name: 'Preview files' }).click();
  await page.getByText(/1 kept · 0 excluded · 0 rejected/).waitFor();
  assert.doesNotMatch(await page.locator('main').innerText(), /private-entry|SECRET|8\.8\.8\.8/);
  await page.getByRole('button', { name: 'Import logs' }).click();
  await page.getByText('fixture · complete').waitFor();
  await page.getByText(/1 saved event · 1 file/).waitFor();
  await page.getByRole('button', { name: 'Import logs' }).click();
  await page.getByText(/1 duplicates skipped/).waitFor();
  const picker = page.getByLabel('Saved projects');
  assert.equal(await picker.inputValue(), 'fixture');
  await page.getByLabel('Trusted proxy CIDRs').fill('10.0.0.0/8');
  page.once('dialog', dialog => dialog.dismiss());
  await picker.selectOption('');
  assert.equal(await picker.inputValue(), 'fixture');
  assert.equal(await page.getByLabel('Access log filenames').inputValue(), 'access.log');
  page.once('dialog', dialog => dialog.accept());
  await picker.selectOption('');
  for (const field of ['Access log filenames', 'Fallback host', 'Trusted proxy CIDRs']) {
    assert.equal(await page.getByLabel(field).inputValue(), '');
  }
  await page.reload();
  await picker.selectOption('fixture');
  await page.getByText('fixture · complete').waitFor();
  const view = page.getByRole('button', { name: 'View activity' });
  const filters = page.getByText('Filters and privacy', { exact: true });
  const logView = name => page.getByRole('group', { name: 'Log views' }).getByRole('button', { name, exact: true }).click();
  const activity = page.getByRole('region', { name: 'Crawler activity results' });
  const day = page.getByRole('figure').getByRole('button', { name: /2000-10-10/ });
  await day.waitFor();
  await logView('URLs');
  await picker.selectOption('');
  await page.goBack();
  await day.waitFor();
  assert.equal(await picker.inputValue(), 'fixture');
  await page.goForward();
  await page.getByLabel('Access log filenames').waitFor();
  assert.equal(await picker.inputValue(), '');
  await picker.selectOption('fixture');
  await day.waitFor();
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await page.locator('.log-summary').evaluate(node => node.getBoundingClientRect().bottom <= innerHeight));
  assert(await day.locator('span').evaluate(node => node.scrollWidth <= node.clientWidth));
  assert.doesNotMatch(await page.locator('main').innerText(), /undefined|null|falsefalse/);
  await activity.evaluate(node => { node.scrollLeft = 250; });
  assert(await activity.evaluate(node => Math.abs(node.querySelector('td').getBoundingClientRect().left - node.getBoundingClientRect().left) < 2));
  await day.press('Enter');
  await page.getByText(/File 1 · line 1 · Googlebot/).waitFor();
  assert.doesNotMatch(await page.locator('main').innerText(), /undefined|null|falsefalse/);
  await page.getByRole('button', { name: 'Back to groups' }).press('Enter');
  assert(await day.evaluate(node => document.activeElement === node));
  await page.getByLabel('Log view', { exact: true }).selectOption('AI traffic');
  await page.getByText('AI traffic by provider').waitFor();
  await page.getByLabel('Log view', { exact: true }).selectOption('Crawlers');
  await activity.getByRole('button', { name: 'Googlebot' }).waitFor();
  await page.setViewportSize({ width: 1440, height: 900 });
  await logView('Overview');
  await day.click();
  await page.getByText(/File 1 · line 1 · Googlebot/).waitFor();
  await logView('Crawlers');
  await activity.getByRole('button', { name: 'Googlebot' }).click();
  await activity.getByRole('button', { name: /^ip-/ }).click();
  await activity.getByText(/^url-/).waitFor();
  await logView('URLs');
  await activity.getByText(/^url-/).waitFor();
  assert.doesNotMatch(await page.locator('main').innerText(), /private-entry|SECRET|8\.8\.8\.8/);
  await filters.click();
  await page.getByLabel('Show private IP').check();
  await view.click();
  await activity.getByText('site.test/private-entry', { exact: true }).waitFor();
  const exported = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export redacted page' }).click();
  const body = await readFile(await (await exported).path(), 'utf8');
  assert.equal(JSON.parse(body).matched, 1);
  const sheets = page.getByRole('button', { name: 'Google Sheets', exact: true });
  const sheetDialog = page.getByRole('dialog', { name: 'Export to Google Sheets' });
  const createSheet = sheetDialog.getByRole('button', { name: 'Create spreadsheet' });
  await sheets.click();
  const clientFile = sheetDialog.locator('input[type=file]');
  await sheetDialog.getByText('Choose JSON file').waitFor();
  assert.equal(await createSheet.count(), 0);
  await clientFile.setInputFiles({ name: 'bad.json', mimeType: 'application/json', buffer: Buffer.from('SECRET') });
  await sheetDialog.getByText('Choose a valid Desktop app JSON file.').waitFor();
  const client = { installed: { client_id: 'test.apps.googleusercontent.com', client_secret: 'SECRET' } };
  const uploadClient = () => clientFile.setInputFiles({
    name: 'desktop.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(client)),
  });
  await uploadClient();
  const signIn = sheetDialog.getByRole('link', { name: 'Sign in with Google' });
  const auth = new URL(await signIn.getAttribute('href'));
  assert.equal(auth.origin, 'https://accounts.google.com');
  assert.equal(auth.searchParams.get('scope'), 'https://www.googleapis.com/auth/drive.file');
  assert(!auth.href.includes('SECRET'));
  const denied = await page.request.get(base + '/oauth/google?error=access_denied&state=' + auth.searchParams.get('state'));
  assert.equal(denied.status(), 400);
  await sheetDialog.getByText(/Sign-in cancelled or expired/).waitFor();
  assert.equal(await signIn.count(), 0);
  let uploads = 0;
  // Only simulate Google authorization and the final write. Preview the actual local workbook.
  await page.route('**/api/sheets', route => {
    const input = route.request().postDataJSON();
    if (input.action === 'status') return route.fulfill({ json: { connected: true } });
    if (input.action === 'upload') {
      assert(input.id && input.confirm);
      uploads++;
      return route.fulfill({ json: { url: 'https://docs.google.com/spreadsheets/d/example' } });
    }
    return route.continue();
  });
  await uploadClient();
  await createSheet.waitFor();
  await sheetDialog.getByText(/Preview all columns/).click();
  assert.doesNotMatch(await sheetDialog.innerText(), /private-entry|SECRET|8\.8\.8\.8/);
  await sheetDialog.getByText('Summary · URLs · Report settings').waitFor();
  const sharePaths = sheetDialog.getByLabel('Include hosts and paths in Google Sheets');
  assert(!await sharePaths.isChecked());
  await sharePaths.check();
  await sheetDialog.getByText('First address · site.test/private-entry', { exact: true }).waitFor();
  assert.doesNotMatch(await sheetDialog.innerText(), /SECRET|8\.8\.8\.8/);
  const sheetName = sheetDialog.getByLabel('New spreadsheet name');
  await sheetName.fill('گزارش');
  await sheetName.press('Enter');
  assert.equal(await sheetName.inputValue(), 'گزارش');
  assert(!await createSheet.isVisible());
  await sheetDialog.getByText('Refresh preview').click();
  await createSheet.waitFor();
  assert.equal(uploads, 0);
  assert(await sharePaths.isChecked());
  await sharePaths.uncheck();
  await sheetDialog.getByText(/Page addresses stay private/).waitFor();
  assert.doesNotMatch(await sheetDialog.innerText(), /private-entry|SECRET/);
  await createSheet.click();
  assert.equal(await sheetDialog.getByRole('link', { name: 'Open spreadsheet' }).getAttribute('href'),
    'https://docs.google.com/spreadsheets/d/example');
  assert.equal(uploads, 1);
  await page.keyboard.press('Escape');
  await sheetDialog.waitFor({ state: 'detached' });
  assert(await sheets.evaluate(node => document.activeElement === node));
  await page.unroute('**/api/sheets');
  assert.equal(JSON.parse(body).provenance.projectSources[0].first, '2000-10-10T20:55:36Z');
  assert.doesNotMatch(body, /detail|private-entry|SECRET|8\.8\.8\.8/);
  await filters.click();
  await page.getByLabel('Group by').selectOption('day');
  await page.getByLabel('From (UTC)').fill('2000-10-10T00:00');
  await page.getByLabel('Until (UTC, exclusive)').fill('2000-10-12T00:00');
  await page.getByLabel('Recognized crawlers only').check();
  await view.click();
  await page.getByRole('cell', { name: /^2000-10-10.*Requests/ }).waitFor();
  await page.getByText(/1 day without matching records/).waitFor();
  await logView('Response Codes');
  await page.getByRole('columnheader', { name: 'Permanent' }).waitFor();
  await logView('Crawl Budget');
  await page.getByRole('columnheader', { name: 'Repeat visits' }).waitFor();
  await logView('Performance');
  await page.getByRole('columnheader', { name: 'Mean bytes' }).waitFor();
  await page.getByRole('button', { name: 'Requests', exact: true }).click();
  await page.getByText(/File 1 · line 1 · Googlebot/).waitFor();
  await page.getByRole('button', { name: 'Use URL' }).click();
  await page.getByLabel('Observation source').selectOption('browser');
  await page.getByLabel('Observed at (UTC)').fill('2001-01-02T10:00');
  await page.getByLabel('Observed status').fill('404');
  await view.click();
  await page.getByText(/browser · 2001-01-02T10:00:00Z · HTTP 404/).waitFor();
  await logView('Data Import');
  await page.getByLabel('Dataset name').fill('links');
  await page.getByLabel('Input type').selectOption('CSV');
  await page.getByLabel('Inbox filename').fill('links.csv');
  await page.getByLabel('Observation date').fill('2026-03-01');
  await page.getByRole('button', { name: 'Save dataset' }).click();
  await page.getByText('links saved', { exact: true }).waitFor();
  await logView('Coverage');
  await page.getByLabel('Show private paths').check();
  await page.getByRole('button', { name: 'Compare coverage' }).click();
  const coverage = page.getByRole('region', { name: 'Coverage results' });
  await page.getByText('Import complete', { exact: true }).waitFor();
  await coverage.getByText('links · 7', { exact: true }).waitFor();
  await coverage.getByText('unobserved', { exact: true }).waitFor();
  const redacted = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export redacted page' }).click();
  const reportJson = await readFile(await (await redacted).path(), 'utf8');
  assert.deepEqual(JSON.parse(reportJson).counts, { observed: 1, unobserved: 1 });
  assert.doesNotMatch(reportJson, /detail|private-entry|SECRET|PRIVATE|site\.test/);
  await page.setViewportSize({ width: 320, height: 900 });
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'Coverage fits on mobile');
  await coverage.getByRole('button', { name: '1 request' }).click();
  await page.getByText(/File 1 · line 1 · Googlebot/).waitFor();
  await page.getByRole('button', { name: 'Back to coverage' }).click();
  const requests = coverage.getByRole('button', { name: '1 request' });
  assert(await requests.evaluate(node => document.activeElement === node));
  await requests.click();
  await page.getByText(/File 1 · line 1 · Googlebot/).waitFor();
  await page.setViewportSize({ width: 1440, height: 900 });
  await filters.click();
  await page.getByLabel('Show private IP').check();
  await page.getByLabel('Allow downloading official IP lists').check();
  await logView('Data Import');
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Remove links' }).click();
  await page.getByText('links removed', { exact: true }).waitFor();
  await page.getByText('Manage project', { exact: true }).click();
  const removeProject = page.getByRole('button', { name: 'Delete project' });
  await removeProject.click();
  const removal = page.getByRole('dialog', { name: 'Delete log project fixture?' });
  assert(await removal.getByRole('button', { name: 'Cancel' }).evaluate(node => document.activeElement === node));
  await page.keyboard.press('Escape');
  await removal.waitFor({ state: 'hidden' });
  await removeProject.click();
  await removal.getByRole('button', { name: 'Delete project' }).click();
  await page.getByText('fixture · deleted').waitFor();
  assert.equal(await page.getByLabel('Access log filenames').inputValue(), '');
  assert.equal(await page.getByLabel('Show private IP').isChecked(), false);
  assert.equal(await page.getByLabel('Allow downloading official IP lists').isChecked(), false);

  await page.setViewportSize({ width: 360, height: 800 });
  await page.getByRole('button', { name: 'Try 100 sample URLs' }).click();
  await page.getByText('Export all 100 rows').waitFor();
  assert(await sheets.evaluate(node => node.getBoundingClientRect().bottom <= innerHeight));
  const excelPaths = page.getByLabel('Include hosts and paths in this Excel download');
  assert(!await excelPaths.isChecked());
  await excelPaths.check();
  await page.evaluate(() => { window.showSaveFilePicker = undefined; });
  const excel = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download Excel' }).click();
  assert.equal(await (await excel).failure(), null);
  assert(!await excelPaths.isChecked());
  await sheets.click();
  await sheetDialog.getByText('Choose JSON file').waitFor();
  assert(await sheetDialog.evaluate(node => node.scrollWidth <= node.clientWidth));
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 1440, height: 900 });

  await page.goto(base);
  const nav = page.getByRole('navigation', { name: 'Main navigation' });
  assert.deepEqual(await nav.getByRole('link').allTextContents(), ['Home', 'Sites', 'Reports', 'Activity', 'Schedules', 'Log analysis', 'SEO tools']);
  assert.equal(await nav.getByRole('link', { name: 'Home' }).getAttribute('aria-current'), 'page');
  await page.getByRole('link', { name: 'Settings', exact: true }).waitFor();
  const collapse = page.getByRole('button', { name: 'Collapse navigation' });
  await collapse.click();
  await page.reload();
  await page.getByRole('button', { name: 'Expand navigation' }).waitFor();
  assert.equal(await page.locator('.sidebar').evaluate(node => node.offsetWidth), 56);
  await page.goto(base + report);
  const bookmark = page.getByRole('button', { name: 'Bookmark report', exact: true });
  await bookmark.click();
  await page.reload();
  await page.getByRole('button', { name: 'Remove bookmark', exact: true }).waitFor();
  await page.getByRole('button', { name: 'Bookmarks', exact: true }).click();
  const savedReports = page.getByRole('dialog', { name: 'Bookmarks' });
  assert.equal(await savedReports.getByRole('link').getAttribute('href'), report);
  await savedReports.locator('a strong bdi').waitFor();
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('sonjoo.bookmarks'))), [report.split('/').pop()]);
  await savedReports.getByRole('button', { name: /Remove bookmark/ }).press('Enter');
  await savedReports.getByText('Bookmark a saved report to find it here.').waitFor();
  assert(await savedReports.getByRole('button', { name: 'Close' }).evaluate(node => node === document.activeElement));
  assert.equal(await savedReports.getByRole('link', { name: 'Browse reports' }).getAttribute('href'), '/history');
  await page.keyboard.press('Escape');
  await bookmark.waitFor();
  // Start directly in the summary, without first using the sidebar shortcut.
  const localSearch = page.locator('#ask-sonjoo');
  const checks = page.locator('#report-findings');
  for (const term of ['links-', 'core-']) {
    await localSearch.fill(term);
    await localSearch.press('Enter');
    const more = page.locator('.ask-response a[href="#report-findings"]');
    const total = (await more.locator('strong').innerText()).match(/^First 5 of (\d+)$/)[1];
    await more.press('Enter');
    await checks.waitFor();
    assert.equal(new URL(page.url()).hash, '#report-findings');
    assert.equal(await checks.getByRole('searchbox').inputValue(), term);
    assert.match(await checks.locator('.report-list-count').innerText(), new RegExp('\\b' + total + '\\b'));
    await page.goBack();
    await page.locator('#ask-sonjoo:focus').waitFor();
    await more.waitFor();
  }
  await page.getByRole('button', { name: 'What should I fix first?' }).click();
  const allIssues = page.locator('.ask-response a[href="#fix-queue?all"]');
  await allIssues.press('Enter');
  const issueFilter = page.locator('#fix-queue').getByRole('searchbox');
  await issueFilter.fill('no-such-repair');
  await page.goBack();
  await allIssues.waitFor();
  await allIssues.press('Enter');
  await page.locator('#fix-queue .report-issue-row').first().waitFor();
  assert.equal(await issueFilter.inputValue(), '');
  await page.goBack();
  await page.locator('#ask-sonjoo:focus').waitFor();
  const summaryLink = page.locator('.report-nav a[href="#report"]');
  await summaryLink.waitFor();
  await summaryLink.focus();
  assert.equal(await page.locator('.nav-hint').innerText(), 'Summary');
  assert.equal(await page.locator('#sidebar').evaluate(node => node.offsetWidth), 56);
  await page.locator('.report-nav a[href="#fix-queue"]').click();
  await page.locator('#fix-queue').waitFor();
  await page.goBack();
  await page.locator('#report-overview').waitFor();
  await page.goForward();
  await page.locator('#fix-queue').waitFor();
  assert.equal(await page.locator('#sidebar').evaluate(node => node.offsetWidth), 56);
  const savedButton = page.getByRole('button', { name: 'Bookmarks', exact: true });
  await savedButton.click();
  await page.setViewportSize({ width: 390, height: 844 });
  await savedReports.waitFor({ state: 'hidden' });
  await page.locator('.menu-button').click();
  await savedButton.click();
  await page.keyboard.press('Escape');
  await savedReports.waitFor({ state: 'hidden' });
  assert(await savedButton.evaluate(node => document.activeElement === node));
  await page.keyboard.press('Control+k');
  await page.waitForFunction(() => document.activeElement?.matches('#crawl-search, #project-picker input'));
  assert.equal(await page.locator('.workarea').evaluate(node => node.inert), false);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(base);
  await nav.getByRole('link', { name: 'Sites' }).focus();
  await page.getByRole('button', { name: 'Expand navigation' }).click();
  assert.equal(await collapse.getAttribute('aria-expanded'), 'true');
  const sitePicker = page.getByRole('button', { name: 'Switch site', exact: true });
  await sitePicker.press('Enter');
  const domainSearch = page.getByRole('searchbox', { name: 'Find a site' });
  assert(await domainSearch.evaluate(node => document.activeElement === node));
  await domainSearch.fill('no-matching-domain.invalid');
  await page.getByText('No matching sites.').waitFor();
  await domainSearch.press('Escape');
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-controls') === 'project-picker');
  await sitePicker.click();
  await domainSearch.fill(saved[0].domain);
  await page.locator('#project-results a').first().click();
  await page.locator('.site-nav').waitFor();
  assert.equal(await page.locator('#sidebar').evaluate(node => node.offsetWidth), 216);
  await page.goBack();
  await page.locator('.sidebar-meta summary').click();
  assert.equal(await page.getByRole('link', { name: 'Documentation' }).getAttribute('href'), 'https://sajaddehshiri.ir/sonjoo-seo-audit/');
  assert.equal(await page.getByRole('link', { name: 'GitHub' }).getAttribute('href'), 'https://github.com/sajaddp/sonjoo-seo-audit');
  const favicon = await page.locator('link[rel="icon"]').getAttribute('href');
  assert.equal(favicon, '/workbench/sonjoo-whiteboard.png');
  for (const selector of ['.wordmark img', '.mobile-wordmark img']) {
    assert(await page.locator(selector).evaluate(async (img, path) => {
      await img.decode();
      return new URL(img.currentSrc).pathname === path && img.naturalWidth === 160 && img.naturalHeight === 160;
    }, favicon));
  }
  await page.reload();
  await page.keyboard.press('Tab');
  const skip = page.getByRole('link', { name: 'Skip to content' });
  assert(await skip.evaluate((element) => document.activeElement === element && element.matches(':focus-visible')));
  await page.keyboard.press('Enter');
  assert(await page.locator('main').evaluate((main) => document.activeElement === main));

  await page.setViewportSize({ width: 320, height: 770 });
  const open = page.getByRole('button', { name: 'Open navigation' });
  await open.press('Enter');
  const close = page.getByRole('button', { name: 'Close navigation' });
  assert(await close.evaluate((button) => document.activeElement === button));
  await nav.getByRole('link', { name: 'Reports' }).focus();
  await page.keyboard.press('Escape');
  assert(await open.evaluate((button) => document.activeElement === button));
  assert.equal(await open.getAttribute('aria-expanded'), 'false');
  await open.press('Enter');
  await page.setViewportSize({ width: 1000, height: 900 });
  await page.waitForFunction(() => document.activeElement?.matches('.sidebar-nav [aria-current="page"]')
    && !document.querySelector('.workarea').inert);
  await page.setViewportSize({ width: 320, height: 770 });
  await open.click();
  await nav.getByRole('link', { name: 'Sites' }).click();
  await page.getByRole('heading', { name: 'Sites', level: 1 }).waitFor();
  assert.equal(await open.getAttribute('aria-expanded'), 'false');

  const themeToggle = page.locator('.appearance summary');
  const anotherTab = await context.newPage();
  await anotherTab.goto(base + '/license');
  for (const theme of ['dark', 'light', 'system']) {
    await themeToggle.click();
    await page.locator(`.appearance label:has(input[value="${theme}"])`).click();
    await anotherTab.waitForFunction((theme) => document.documentElement.dataset.theme === (theme === 'system' ? undefined : theme), theme);
    assert(await themeToggle.evaluate((toggle) => document.activeElement === toggle));
  }
  await anotherTab.goto(base + '/settings');
  const appearance = anotherTab.getByRole('combobox', { name: 'Appearance' });
  await appearance.selectOption('dark');
  await page.waitForFunction(() => document.documentElement.dataset.theme === 'dark');
  await themeToggle.click();
  await page.locator('.appearance label:has(input[value="system"])').click();
  await anotherTab.waitForFunction(() => document.querySelector('#settings-theme').value === 'system');
  // The interface preference survives navigation without changing report data.
  const language = anotherTab.locator('#settings-language');
  const catalog = await (await anotherTab.request.get(base + '/workbench/locales.json')).json();
  const usesVazirmatn = () => anotherTab.evaluate(async () => {
    await document.fonts.ready;
    return [...document.fonts].some(font => font.family === 'Vazirmatn' && font.status === 'loaded')
      && ['body', 'main h1', '#settings-language'].every(selector =>
        getComputedStyle(document.querySelector(selector)).fontFamily.startsWith('Vazirmatn'));
  });
  assert(await usesVazirmatn(), 'en');
  assert.equal(await language.inputValue(), 'en');
  assert.deepEqual(await language.locator('option').allTextContents(), ['English', 'فارسی', 'العربية', '简体中文', 'Русский', 'Türkçe']);
  const placeholders = text => (text.match(/\{\w+\}/g) ?? []).sort();
  for (const [key, translations] of Object.entries(catalog.messages)) {
    for (const code of Object.keys(catalog.languages)) {
      if (code === catalog.default) continue;
      assert(translations[code]?.trim(), code + ' missing ' + key);
      assert.deepEqual(placeholders(translations[code]), placeholders(key), code + ' placeholders in ' + key);
    }
  }
  await anotherTab.route('**/api/domains/*/trend?limit=8', route => route.fulfill({ json: [
    { date: '2026-01-01T12:00:00Z', failedCount: 123 }, { date: '2026-01-02T12:00:00Z', failedCount: 0 },
  ] }));
  async function checkFailureHistory(code, dir) {
    await anotherTab.goto(base);
    const chart = anotherTab.locator('.health-plot');
    const title = await chart.locator('h3').textContent();
    const domain = await anotherTab.locator('.health-identity h2').textContent();
    const name = dir === 'rtl' ? '\u2066' + domain + '\u2069' : domain;
    const message = key => catalog.messages[key][code] ?? key;
    assert.equal(title, message('{domain} · Failed checks in {count} audits').replace('{domain}', name).replace('{count}', '2'));
    const one = await anotherTab.evaluate(async domain =>
      (await import('/workbench/home.js')).failureHistoryTitle(domain, 1), domain);
    assert.equal(one, message('{domain} · Failed checks in {count} audit').replace('{domain}', name).replace('{count}', '1'));
    assert.equal(await chart.locator('p').textContent(),
      message('Each point is a saved audit. Check that the same pages and settings were used.'));
    const captions = await chart.locator('circle title').allTextContents();
    const format = await anotherTab.evaluate(code => [123, 0].map(value => value.toLocaleString(code)), code);
    assert(captions[0].includes(format[0]) && captions[1].includes(format[1]));
    assert.equal(await chart.locator('.lib-chart-labels span').first().textContent(),
      await anotherTab.evaluate(code => (124).toLocaleString(code), code));
    assert.equal(await chart.getByRole('img').getAttribute('aria-label'),
      message('Failed checks over time. {points}').replace('{points}', captions.join(' · ')));
    assert.equal(await chart.locator('.lib-chart-times').getAttribute('dir'), 'ltr');
    assert.deepEqual(await chart.locator('.lib-chart-times span').evaluateAll(labels =>
      labels.map(label => getComputedStyle(label).direction)), [dir, dir]);
  }
  for (const [code, dir, heading] of [
    ['ar', 'rtl', 'الإعدادات'], ['zh-CN', 'ltr', '设置'], ['ru', 'ltr', 'Настройки'], ['tr', 'ltr', 'Ayarlar'],
    ['fa', 'rtl', 'تنظیمات'],
  ]) {
    await language.selectOption(code);
    await anotherTab.getByRole('heading', { name: heading, exact: true }).waitFor();
    assert.equal(await language.inputValue(), code);
    assert.equal(await anotherTab.locator('html').getAttribute('lang'), code);
    assert.equal(await anotherTab.locator('html').getAttribute('dir'), dir);
    assert(await usesVazirmatn(), code);
    await checkFailureHistory(code, dir);
    const horizontalSign = selector => anotherTab.locator(selector).evaluate(svg => Math.sign(svg.getScreenCTM().a));
    const forward = dir === 'rtl' ? -1 : 1;
    assert.equal(await horizontalSign('.health-current .button svg'), forward, code + ' report arrow');
    assert.equal(await horizontalSign('.path-separator svg'), forward, code + ' breadcrumb');
    assert.equal(await horizontalSign('[aria-controls="project-picker"] svg'), 1, code + ' dropdown');
    await anotherTab.goto(base + report + '#fix-validation');
    const fallback = catalog.messages['The {name} view requires {reason}. Summary opened instead.'][code]
      .replace('{name}', catalog.messages.Validation[code])
      .replace('{reason}', catalog.messages['a fix validation report'][code]);
    assert((await anotherTab.locator('.report-snapshot-note').innerText()).includes(fallback), code);
    if (code === 'fa') {
      const field = anotherTab.locator('#ask-sonjoo');
      await field.fill('توضيحات متا'); // Arabic yeh from a non-Persian keyboard.
      await field.press('Enter');
      await anotherTab.locator('.ask-response a[href="#finding-core-description-present"]').getByText('وجود توضیحات متا').waitFor();
    }
    await anotherTab.goto(base + '/settings');
  }
  await anotherTab.setViewportSize({ width: 390, height: 844 });
  await anotherTab.locator('.appearance summary').click();
  const themeBounds = await anotherTab.locator('.appearance fieldset').boundingBox();
  assert(themeBounds.x >= 0 && themeBounds.x + themeBounds.width <= 390, 'RTL theme choices fit on screen');
  await anotherTab.goto(base + '/license');
  await anotherTab.locator('html[dir=rtl] article[lang=en][dir=ltr] h1').waitFor();
  await anotherTab.goto(base + '/run');
  await anotherTab.locator('#audit-address').fill('');
  await anotherTab.locator('#run-audit').click();
  await anotherTab.locator('#audit-input-error').getByText(/نشانی HTTP یا HTTPS/).waitFor();
  assert.equal(await anotherTab.locator('#audit-address').evaluate(input => getComputedStyle(input).direction), 'ltr');
  await anotherTab.setViewportSize({ width: 1280, height: 900 });
  await anotherTab.goto(base + report);
  await anotherTab.getByText('خروجی گزارش', { exact: true }).first().waitFor();
  assert.equal(await anotherTab.locator('html').getAttribute('dir'), 'rtl');
  assert.equal(await anotherTab.locator('a[href="/settings"]').first().textContent().then(s => s.trim()), 'تنظیمات');
  await anotherTab.goto(base + '/settings');
  assert.equal(await language.inputValue(), 'fa');
  await language.selectOption('en');
  await anotherTab.locator('html[lang=en][dir=ltr] #settings-theme').waitFor();
  await anotherTab.evaluate(() => localStorage.setItem('sonjoo-language', 'unknown'));
  await anotherTab.reload();
  await anotherTab.getByRole('heading', { name: 'Settings', exact: true }).waitFor();
  assert.equal(await language.inputValue(), 'en');
  await checkFailureHistory('en', 'ltr');
  await anotherTab.evaluate(() => localStorage.removeItem('sonjoo-language'));
  await anotherTab.close();

  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    for (const [path, title] of routes.filter(([path]) => !path.startsWith('/runs/'))) {
      await page.goto(base + path);
      await page.getByRole('heading', { name: title, level: 1 }).waitFor();
      const violations = await page.evaluate(async () => {
        const result = await axe.run(document, { runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] } });
        return result.violations.map(({ id, nodes }) => `${id}: ${nodes.map(({ target }) => target.join(' ')).join(', ')}`);
      });
      assert.deepEqual(violations, [], `${scheme}: accessible ${path}`);
    }
  }

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByRole('navigation', { name: 'Resources' }).getByRole('link', { name: 'Donate to Sonjoo' }).click();
  await page.waitForURL(base + '/donate');
  const confirmations = page.locator('.wallet [role="status"]:not(:empty)');
  const cards = page.locator('.wallet');
  assert.equal(await cards.count(), 3);
  for (const name of ['Ethereum', 'Bitcoin', 'Solana']) {
    const wallet = page.locator(`#${name.toLowerCase()}-recipient`);
    await page.getByRole('button', { name: `Copy ${name} address` }).click();
    await page.getByText(name + ' address copied.', { exact: true }).waitFor();
    assert.equal(await confirmations.count(), 1);
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), await wallet.textContent());
  }
  for (const width of [1440, 930, 320]) {
    await page.setViewportSize({ width, height: 900 });
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme });
      await page.locator('.wallet details').evaluateAll(nodes => nodes.forEach(node => { node.open = true; }));
      const bounds = await cards.evaluateAll(nodes => nodes.map(node => {
        const qr = node.querySelector('img');
        const rect = node.getBoundingClientRect();
        return { width: rect.width, x: rect.x, y: rect.y, fits: node.scrollWidth <= node.clientWidth,
          qrTop: qr.getBoundingClientRect().top, copyTop: node.querySelector('button').getBoundingClientRect().top,
          loaded: qr.naturalWidth > 0 && qr.width === qr.height && qr.width >= 144 };
      }));
      for (const card of bounds) {
        assert(card.loaded && card.fits && Math.abs(card.width - bounds[0].width) < 1);
        if (width > 760) {
          assert.equal(card.qrTop, bounds[0].qrTop);
          assert.equal(card.copyTop, bounds[0].copyTop);
        }
        assert.equal(width === 320 ? card.x : card.y, width === 320 ? bounds[0].x : bounds[0].y);
      }
    }
  }
  await page.evaluate(() => Object.defineProperty(navigator.clipboard, 'writeText', {
    configurable: true, value: () => Promise.reject(new Error('Clipboard unavailable')),
  }));
  await page.getByRole('button', { name: 'Copy Solana address' }).click();
  await page.getByText('Solana address selected. Use your device’s copy command.').waitFor();
  assert.equal(await confirmations.count(), 1);
  assert.equal(await page.evaluate(() => getSelection().toString()), await page.locator('#solana-recipient').textContent());
  assert.deepEqual(errors, [], 'No shell page errors');
  await context.close();

  const noScript = await browser.newContext({ javaScriptEnabled: false });
  const legal = await noScript.newPage();
  await legal.goto(base + '/license');
  await legal.getByRole('heading', { name: 'MIT License', level: 1 }).waitFor();
  await legal.goto(base + '/donate');
  await legal.getByRole('heading', { name: 'Support Sonjoo', level: 1 }).waitFor();
  assert.equal(await legal.locator('.wallet img').count(), 3);
  assert.equal(await legal.locator('.wallet-address code').count(), 3);
  await legal.goto(base + '/run');
  assert(await legal.getByText(/Enable JavaScript to use the dashboard/).isVisible());
  await noScript.close();
} finally {
  await browser.close();
}

console.log('Rebuilt dashboard shell, responsive routes, keyboard navigation, themes, accessibility, and support checked.');
