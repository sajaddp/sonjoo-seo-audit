import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const { BASE_URL: base, TARGET_URL: target, CHROMIUM_PATH: chromiumPath, EXTRACTION_ARTIFACTS: artifacts,
  EXTRACTION_PYTHON: python = 'python3' } = process.env;
assert(base && target, 'Start an isolated dashboard and fixture site before running this test');
const output = artifacts ?? await mkdtemp(join(tmpdir(), 'sonjoo-extraction-browser-'));
await mkdir(output, { recursive: true });
const catalog = new URL('/custom-extraction', target).href;
const alternate = catalog + '/alternate';
const counter = new URL('/_fixture/extraction-requests', target).href;
const name = 'Product catalog extraction';
const profilePath = '/sites?' + new URLSearchParams({ profileSite: catalog }) + '#crawl-profiles';
const workbookReader = fileURLToPath(new URL('./read-extraction-export.py', import.meta.url));
const browser = await chromium.launch({ executablePath: chromiumPath, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1360, height: 900 }, reducedMotion: 'reduce' });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const main = page.locator('main');
  const panel = main.getByRole('region', { name: 'Crawl profiles', exact: true });
  const form = panel.locator('.profile-editor');
  const catalogLink = () => main.getByRole('link', { name: catalog, exact: true })
    .and(main.locator('a.investigation-url-link'));
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));

  async function json(path) {
    const response = await page.request.get(base + path);
    if (!response.ok()) assert.fail(`${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }

  async function open(toggle) {
    if (!await toggle.evaluate((summary) => summary.parentElement.open)) await toggle.press('Enter');
  }

  const section = (scope, label) => scope.locator('summary').filter({ hasText: label });
  const extraction = () => section(form, /^Custom extraction(?: \(\d+\))?$/);
  const rule = (label) => form.locator('.profile-extraction-rule').filter({
    has: page.locator('summary .profile-extraction-label > span').filter({ hasText: new RegExp(`^${label}$`) }),
  });
  async function addRule(label, method, expression, { source, type, attribute, group, multiple } = {}) {
    await form.getByRole('button', { name: 'Add extraction rule', exact: true }).press('Enter');
    const editor = form.locator('.profile-extraction-rule').last();
    const field = editor.getByRole('textbox', { name: 'Rule name', exact: true });
    assert(await field.evaluate((input) => document.activeElement === input), 'New rules receive keyboard focus');
    await field.fill(label);
    await editor.getByRole('combobox', { name: 'Match using', exact: true }).selectOption(method);
    await editor.getByLabel('Expression', { exact: true }).fill(expression);
    if (source || type || group != null || multiple) {
      await open(section(editor, /^Advanced options$/));
      if (source) await editor.getByRole('combobox', { name: 'HTML source', exact: true }).selectOption(source);
      if (type) await editor.getByRole('combobox', { name: 'Extract', exact: true }).selectOption(type);
      if (attribute) await editor.getByLabel('Attribute name', { exact: true }).fill(attribute);
      if (group != null) await editor.getByLabel('Capture group (0 for the full match)', { exact: true }).fill(String(group));
      if (multiple) await editor.getByLabel('Keep multiple matches', { exact: true }).check();
    }
    return rule(label);
  }

  async function testRule(editor, sample, status, message) {
    await open(section(editor, /^Test rule$/));
    await editor.getByLabel('Sample HTML', { exact: true }).fill(sample);
    const waiting = page.waitForResponse((response) =>
      new URL(response.url()).pathname === '/api/extraction/preview' && response.request().method() === 'POST');
    await editor.getByRole('button', { name: 'Run test', exact: true }).press('Enter');
    const response = await waiting;
    if (response.status() !== 200) assert.fail(`Preview returned ${response.status()}: ${await response.text()}`);
    assert.match(response.headers()['cache-control'], /no-store/);
    const body = await response.json();
    assert.equal(body.status, status);
    await editor.getByRole('status').filter({ hasText: message }).waitFor();
    return body.values;
  }

  async function checkAxe(scope) {
    const violations = await page.evaluate(async (selector) => (await window.axe.run(selector, {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] },
    })).violations.map(({ id, nodes }) => [id, ...nodes.map(({ target }) => target)]), scope);
    assert.deepEqual(violations, []);
  }

  async function capture(label, element) {
    if (!artifacts) return;
    if (element) await element.scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(output, `${label}.png`), animations: 'disabled' });
  }

  async function requests() {
    const response = await page.request.get(counter);
    assert.equal(response.status(), 200);
    return Number(await response.text());
  }

  async function showProfiles() {
    await page.goto(base + profilePath);
    await panel.getByRole('heading', { name: new URL(catalog).origin, exact: true }).waitFor();
  }

  async function profile() {
    const states = await json('/api/profiles?' + new URLSearchParams({ url: catalog }));
    return states.find((item) => item.name === name);
  }

  const saveProfile = () => form.getByRole('button', { name: 'Save profile', exact: true });
  const editProfile = () => panel.getByRole('button', { name: 'Edit ' + name, exact: true });

  async function runAudit({ id, save = true, rendered = true, single = false, replace }) {
    await panel.getByRole('link', { name: `Use profile ${name} for a new audit`, exact: true }).press('Enter');
    const setup = main.locator('#audit-setup');
    const selected = setup.getByRole('combobox', { name: 'Crawl profile', exact: true });
    await selected.locator(`option[value="${id}"]`).waitFor({ state: 'attached' });
    assert.equal(await selected.inputValue(), String(id));
    if (single) await setup.getByRole('radio', { name: 'Single page', exact: true }).check();
    if (!rendered) await setup.getByRole('checkbox', { name: 'Render with Chromium', exact: true }).uncheck();
    if (!save) await setup.getByRole('checkbox', { name: 'Save report to history', exact: true }).uncheck();
    const submitted = page.waitForResponse((response) =>
      new URL(response.url()).pathname === '/api/runs' && response.request().method() === 'POST');
    await setup.getByRole('button', { name: 'Run audit', exact: true }).press('Enter');
    if (replace) {
      const dialog = main.getByRole('dialog', { name: 'Replace the unsaved report?' });
      assert.equal(await dialog.getByRole('link', { name: /Review or export/ }).getAttribute('href'), replace);
      await dialog.getByRole('button', { name: 'Replace and run' }).press('Enter');
    }
    const response = await submitted;
    if (response.status() !== 202) assert.fail(`Audit returned ${response.status()}: ${await response.text()}`);
    await page.waitForURL(save ? /\/audits\/[^/#]+$/ : /\/runs\/[^/#]+$/, { timeout: 50000 });
    await main.getByRole('heading', { name: 'Audit report', exact: true }).waitFor();
    return new URL(page.url()).pathname;
  }

  async function download(control, fileName) {
    const waiting = page.waitForEvent('download');
    await control.press('Enter');
    const file = await waiting;
    assert.equal(await file.failure(), null);
    assert(file.suggestedFilename().endsWith(fileName.slice(fileName.lastIndexOf('.'))));
    const path = join(output, fileName);
    await file.saveAs(path);
    return path;
  }

  function readTabular(path) {
    return JSON.parse(execFileSync(python, ['-B', workbookReader, path], { encoding: 'utf8' }));
  }

  function results(report, url) {
    const row = report.extras.crawlIndex.rows.find((row) => row.url === url);
    assert(row, `Missing crawl URL ${url}`);
    assert.equal(row.customExtraction.length, 7);
    return Object.fromEntries(row.customExtraction.map((entry) => [entry.name, entry]));
  }

  await showProfiles();
  assert.equal((await json('/api/info')).capabilities.browserRender, true, 'Rendered extraction requires local Chromium');
  await panel.getByRole('button', { name: 'New crawl profile', exact: true }).press('Enter');
  await form.getByLabel('Profile name', { exact: true }).fill(name);
  await form.getByRole('combobox', { name: 'Crawl scope', exact: true }).selectOption('crawl');
  await form.getByLabel('Page limit', { exact: true }).fill('2');
  await form.getByLabel('Render with Chromium', { exact: true }).check();
  await open(section(form, /^Fetch and network settings$/));
  await form.getByLabel('Check external links', { exact: true }).uncheck();
  await open(section(form, /^Rule selection$/));
  await form.getByLabel('Include rule patterns', { exact: true }).fill('core-title-present');
  await open(extraction());
  const previous = await requests();
  await open(section(form, /^Local robots.txt simulation$/));
  await form.getByLabel('Original policy for comparison').fill('User-agent: *\nDisallow: /custom-extraction');
  await form.getByLabel('Simulated policy').fill('User-agent: *\nAllow: /custom-extraction');
  const template = form.getByRole('combobox', { name: 'Start from', exact: true });
  await template.selectOption('original');
  await form.getByLabel('Original policy unavailable').check();
  assert.ok(await template.locator('option[value=original]').evaluate(option => option.disabled));
  await form.getByRole('button', { name: 'Apply template', exact: true }).click();
  assert.equal(await form.getByLabel('Simulated policy').inputValue(), 'User-agent: *\nAllow: /custom-extraction');
  await form.getByLabel('Original policy unavailable').uncheck();
  await form.getByRole('button', { name: 'Compare local policies' }).click();
  await form.locator('pre[role="status"]').filter({ hasText: /Original · disallowed.*Simulated · allowed/s }).waitFor();
  assert.match(await form.locator('pre[role="status"]').filter({hasText:'Original ·'}).textContent(), /\nSimulated ·/);
  assert.equal(await form.getByLabel(/I authorize this local policy/).isChecked(), false);
  const script = await addRule('Transform', 'javascript', 'return html.trim().toUpperCase()');
  assert.deepEqual(await testRule(script, ' example ', 'matched', /1 match/i), ['EXAMPLE']);
  await script.getByRole('button', { name: 'Remove rule Transform' }).click();
  assert.equal(await requests(), previous, 'Policy comparison and JavaScript samples are local');
  const title = await addRule('Collection title', 'css', '[');
  await testRule(title, '<main><h1>Preview collection</h1></main>', 'invalid', /Invalid expression/i);
  await saveProfile().press('Enter');
  await form.getByRole('alert').filter({ hasText: /selector|extraction|expression|syntax/i }).waitFor();
  assert.equal(await profile(), undefined, 'Invalid expressions cannot be saved');
  await title.getByLabel('Expression', { exact: true }).fill('main h1');
  assert.deepEqual(await testRule(title, '<main></main>', 'missing', /No match/i), []);
  assert.deepEqual(await testRule(title, '<main><h1>Preview collection</h1></main>', 'matched', /1 match/i), ['Preview collection']);

  await title.getByLabel('Sample HTML', { exact: true }).fill('<main><h1 class="price">First</h1><h1 class="price">Second</h1></main>');
  await title.getByRole('button', { name: 'Pick from sample' }).click();
  await title.locator('button[data-tag=h1]').filter({ hasText: 'First' }).press('Enter');
  await title.getByRole('status').filter({ hasText: /2 matches/ }).waitFor();
  assert.equal(await title.getByLabel('Expression', { exact: true }).inputValue(), 'h1.price');
  await title.getByLabel('Expression', { exact: true }).fill('main h1');

  const xpath = await addRule('Product codes', 'xpath', '//main/article[@data-product]', {
    type: 'attribute', attribute: 'data-product', multiple: true,
  });
  assert.deepEqual(await testRule(xpath, '<main><article data-product="P1"></article><article data-product="P2"></article></main>',
    'matched', /2 matches/i), ['P1', 'P2']);
  await xpath.getByLabel('Sample HTML', { exact: true }).fill(
    '<article class="card" data-product="P1"><b>Blue</b></article><article class="card" data-product="P2"><b>Red</b></article>');
  await xpath.getByRole('button', { name: 'Pick from sample' }).click();
  await xpath.locator('button[data-tag=article]').filter({ hasText: 'Blue' }).press('Enter');
  await xpath.getByRole('status').filter({ hasText: /2 matches/ }).waitFor();
  assert.match(await xpath.getByLabel('Expression', { exact: true }).inputValue(), /^\/\/article/);
  assert.deepEqual(await xpath.locator('.profile-extraction-values pre').allTextContents(), ['P1', 'P2']);
  await xpath.getByLabel('Expression', { exact: true }).fill('//main/article[@data-product]');
  const manyProducts = Array.from({ length: 24 }, (_, index) => `<article data-product="P${index + 1}"></article>`).join('');
  const limited = await testRule(xpath, `<main>${manyProducts}</main>`, 'matched', /size limit/i);
  assert(limited.length > 0 && limited.length < 24);
  const regex = await addRule('SKU captures', 'regex', 'SKU: (X-[0-9]+)', { group: 1, multiple: true });
  assert.deepEqual(await testRule(regex, '<p>SKU: X-11</p><p>SKU: X-22</p>', 'matched', /2 matches/i), ['X-11', 'X-22']);
  const rendered = await addRule('Rendered stock', 'css', '#rendered-stock', { source: 'rendered' });
  assert.deepEqual(await testRule(rendered, '<span id="rendered-stock">Sample stock</span>', 'matched', /1 match/i), ['Sample stock']);
  await addRule('Original stock', 'css', '#rendered-stock');
  const html = await addRule('Product markup', 'css', '.product-markup', { type: 'html' });
  const fragment = '<p class="product-markup"><strong>Sample &amp; proof</strong></p>';
  assert.deepEqual(await testRule(html, fragment, 'matched', /1 match/i), [fragment]);
  assert.equal(await html.locator('.profile-extraction-values .product-markup').count(), 0, 'Preview renders markup as literal text');
  assert.equal(await requests(), previous, 'Testing sample HTML does not contact the audited site');
  const preview = { rule: { name: 'Title', method: 'css', expression: 'h1' }, site: catalog };
  for (const url of ['https://unrelated.test/', new URL('http://name:password@' + new URL(catalog).host).href]) {
    const rejected = await page.request.post(base + '/api/extraction/preview', { data: { ...preview, url } });
    assert.equal(rejected.status(), 400);
  }
  for (const [editor, expected] of [[title, 'Extraction catalog'], [rendered, 'Available after rendering']]) {
    await editor.getByLabel('Page URL', { exact: true }).fill(catalog);
    await editor.getByRole('button', { name: 'Preview URL', exact: true }).click();
    await editor.locator('.profile-extraction-values').getByText(expected, { exact: true }).waitFor();
  }
  await rendered.getByRole('button', { name: 'Pick from URL' }).click();
  const stock = rendered.locator('button[data-tag=span]').filter({ hasText: 'Available after rendering' });
  await stock.waitFor();
  const afterPicking = await requests();
  await stock.click();
  await rendered.locator('.profile-extraction-values').getByText('Available after rendering', { exact: true }).waitFor();
  assert.equal(await rendered.getByLabel('Expression', { exact: true }).inputValue(), '#rendered-stock');
  const fetched = await requests();
  assert(fetched > previous);
  assert.equal(fetched, afterPicking, 'Selecting an element must use the same rendered snapshot');
  const blocked = await page.request.post(base + '/api/extraction/preview', {
    data: { ...preview, url: catalog + '/private' },
  });
  assert.equal((await blocked.json()).status, 'unavailable');
  assert.equal(await requests(), fetched, 'Preview checks robots.txt before requesting disallowed paths');
  const data = await addRule('Data', 'json-ld', '/@graph/*/name', { multiple: true });
  assert.deepEqual(await testRule(data, '<script type="application/ld+json">{"@graph":[{"name":"A  B"},{"name":"C"}]}</script>',
    'matched', /2 matches/), ['A  B', 'C']);
  await data.getByRole('button', { name: 'Remove rule Data' }).click();
  await addRule('Sheet text', 'css', '.sheet-text');
  await saveProfile().press('Enter');
  await editProfile().waitFor();
  const savedProfile = await profile();
  assert.equal(savedProfile.config.custom.extract.length, 7);
  assert.equal(savedProfile.config.custom.extract.find((item) => item.name === 'Rendered stock').source, 'rendered');
  await page.reload();
  await editProfile().waitFor();
  assert.deepEqual(await profile(), savedProfile);

  const saved = await runAudit({ id: savedProfile.id });
  const measuredRequests = await requests();
  assert(measuredRequests > previous, 'The audit requests the fixture pages');
  await page.goto(base + saved + '#crawl-explorer');
  await main.locator('#crawl-search').fill('Extraction catalog');
  await main.getByText('Showing 1 of 1 URL', { exact: true }).waitFor();
  await main.getByRole('button', { name: 'Columns', exact: true }).press('Enter');
  await main.getByRole('checkbox', { name: 'Custom extraction', exact: true }).check();
  await main.getByRole('cell').filter({ hasText: 'Collection title: Extraction catalog' }).waitFor();
  await capture('saved-inventory', main.getByRole('cell').filter({ hasText: 'Collection title: Extraction catalog' }));
  const csv = main.getByRole('link', { name: 'Page inventory CSV', exact: true });
  const workbook = main.getByRole('link', { name: 'Page inventory XLSX', exact: true });
  await open(main.locator('#crawl-exports summary'));
  const csvRows = readTabular(await download(csv, 'filtered.csv'));
  assert.equal(csvRows.length, 1);
  assert.equal(csvRows[0].url, catalog);
  assert.equal(csvRows[0]['Extraction: Rendered stock [rendered] values'], 'Available after rendering');
  assert.equal(csvRows[0]['Extraction: Original stock [original] status'], 'missing');
  assert.deepEqual(JSON.parse(csvRows[0]['Extraction: SKU captures [original] values']), ['X-101', 'X-202']);
  assert.equal(csvRows[0]['Extraction: Sheet text [original] values'], "'=2+2");
  await open(main.locator('#crawl-exports summary'));
  const workbookRows = readTabular(await download(workbook, 'filtered.xlsx'));
  assert.equal(workbookRows.length, 7);
  assert(workbookRows.every((row) => row.URL === catalog));
  assert.equal(workbookRows.find((row) => row.Extraction === 'Sheet text')['Recorded values'], '=2+2');
  assert.deepEqual(JSON.parse(workbookRows.find((row) => row.Extraction === 'Product codes')['Recorded values']), ['X-101', 'X-202']);

  await catalogLink().press('Enter');
  await main.getByRole('heading', { name: catalog, exact: true }).waitFor();
  await open(main.locator('.url-detail-sections details > summary').filter({ hasText: /^Custom extraction/ }));
  const evidence = main.getByRole('region', { name: 'Recorded custom extraction' });
  const evidenceRow = (text) => evidence.getByRole('row').filter({ hasText: text });
  await evidenceRow('Rendered stock').getByText('Available after rendering', { exact: true }).waitFor();
  await evidenceRow('Original stock').getByText('No match', { exact: true }).waitFor();
  await evidenceRow('Product markup').getByText(fragment, { exact: true }).waitFor();
  assert.equal(await evidence.locator('.product-markup').count(), 0, 'URL detail renders markup as literal text');
  await checkAxe('.url-detail-sections');
  await capture('saved-url-detail', evidence);
  await page.keyboard.press('Escape');
  await main.locator('#crawl-url-view').waitFor({ state: 'hidden' });
  assert(await catalogLink().evaluate(link => link === document.activeElement),
    'Closing URL evidence returns focus to the selected inventory row before exporting');

  const exports = () => main.getByText('Export report', { exact: true });
  const reportJson = async (label) => {
    await open(exports());
    const path = await download(main.getByRole('link', { name: 'JSON', exact: true }), label + '.json');
    const downloadData = JSON.parse(await readFile(path, 'utf8'));
    return downloadData.result ?? downloadData;
  };
  const report = await reportJson('saved');
  const savedRoot = results(report, catalog);
  assert.deepEqual(savedRoot['Rendered stock'].values, ['Available after rendering']);
  assert.equal(savedRoot['Original stock'].status, 'missing');
  assert.deepEqual(savedRoot['Product codes'].values, ['X-101', 'X-202']);
  assert.deepEqual(savedRoot['Collection title'].values, ['Extraction catalog']);
  assert.deepEqual(results(report, alternate)['SKU captures'].values, ['X-303']);
  assert.equal(await requests(), measuredRequests, 'Viewing or downloading recorded extractions does not revisit the site');

  await showProfiles();
  await page.setViewportSize({ width: 390, height: 844 });
  await editProfile().press('Enter');
  await open(extraction());
  const first = rule('Collection title');
  await open(first.locator(':scope > summary'));
  await first.getByLabel('Expression', { exact: true }).fill('main .short-name');
  assert.deepEqual(await testRule(first, '<main><p class="short-name">Edited selection</p></main>', 'matched', /1 match/i), ['Edited selection']);
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await checkAxe('#crawl-profiles');
  await capture('edit-preview-mobile', first.getByRole('status'));
  await saveProfile().press('Enter');
  await editProfile().waitFor();
  assert.equal((await profile()).config.custom.extract[0].expression, 'main .short-name');
  const savedDetail = await json('/api' + saved + '/crawl?' + new URLSearchParams({ view: 'detail', url: catalog }));
  assert.deepEqual(savedDetail.row.customExtraction.find((item) => item.name === 'Collection title').values, ['Extraction catalog']);

  await page.setViewportSize({ width: 1360, height: 900 });
  const retained = await runAudit({ id: savedProfile.id, save: false, rendered: false });
  const retainedReport = await reportJson('retained');
  const retainedRoot = results(retainedReport, catalog);
  assert.deepEqual(retainedRoot['Collection title'].values, ['Edited selection']);
  assert.equal(retainedRoot['Rendered stock'].status, 'unavailable');
  assert.equal(retainedRoot['Original stock'].status, 'missing');
  assert(Object.values(results(retainedReport, new URL('/healthy', target).href)).every((entry) => entry.status === 'unavailable'),
    'Known sitemap URLs outside the crawl limit have explicit unavailable extraction evidence');
  await open(exports());
  const retainedWorkbook = readTabular(await download(main.getByRole('link', { name: 'Excel workbook', exact: true }), 'retained.xlsx'));
  const expectedRows = retainedReport.extras.crawlIndex.rows
    .flatMap((row) => row.customExtraction.map((entry) => [row.url, entry.name, entry.status]));
  assert.deepEqual(retainedWorkbook.map((row) => [row.URL, row.Extraction, row.Status]).sort(), expectedRows.sort());
  await page.goto(base + retained + '#crawl-explorer');
  await catalogLink().press('Enter');
  await main.getByRole('heading', { name: catalog, exact: true }).waitFor();
  await open(main.locator('.url-detail-sections details > summary').filter({ hasText: /^Custom extraction/ }));
  await evidenceRow('Rendered stock').getByText('Source unavailable', { exact: true }).waitFor();

  await showProfiles();
  const single = await runAudit({ id: savedProfile.id, rendered: false, single: true, replace: retained });
  await page.goto(base + single);
  await open(main.locator('summary').filter({ hasText: /^Custom extraction$/ }));
  await evidenceRow('Collection title').getByText('Edited selection', { exact: true }).waitFor();
  const singleReport = await reportJson('single-page');
  assert.equal(singleReport.page.customExtraction.length, 7);
  assert.deepEqual(errors, [], 'No uncaught errors across the extraction workflow');
  console.log('Playwright verified profile editing and reuse, all extraction methods, real rendered data, safe local preview, URL evidence and CSV/XLSX/JSON exports.');
} finally {
  await browser.close();
  if (!artifacts) await rm(output, { recursive: true, force: true });
}
