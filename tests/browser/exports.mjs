import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const {
  BASE_URL: base, TARGET_URL: target, CHROMIUM_PATH: chromiumPath, EXPORT_ARTIFACTS: artifacts,
  EXPORT_TEST_PYTHON: python = 'python3',
} = process.env;
assert(base && target && artifacts, 'Start the dashboard and fixture, then choose a test output directory');
await mkdir(artifacts, { recursive: true });
const browser = await chromium.launch({ executablePath: chromiumPath, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1360, height: 900 } });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  const main = page.locator('main');
  const missing = new URL('/healthy?remove-title=1', target).href;
  const otherMissing = new URL('/page-inventory/missing-metadata', target).href;
  const healthy = new URL('/page-inventory/alpha', target).href;
  await page.goto(base);
  const info = await (await page.request.get(base + '/api/info')).json();
  assert.equal(info.capabilities.browserRender, true);

  async function audit(save, urls = [missing, otherMissing, healthy], categories = ['core']) {
    const response = await page.request.post(base + '/api/runs', {
      data: { urlList: urls.join('\n'), categories, save },
    });
    assert.equal(response.status(), 202, await response.text());
    const { runId } = await response.json();
    for (let attempt = 0; attempt < 160; attempt++) {
      const state = await (await page.request.get(base + '/api/runs/' + runId)).json();
      if (state.status === 'complete') return save ? `/audits/${state.auditId}` : `/runs/${runId}`;
      assert.equal(state.status, 'running', JSON.stringify(state));
      await new Promise(resolve => setTimeout(resolve, 125));
    }
    assert.fail('The export fixture audit did not finish');
  }

  async function download(control, fixtureName, extension) {
    const pending = page.waitForEvent('download');
    await control.click();
    const file = await pending;
    assert.equal(await file.failure(), null);
    assert(file.suggestedFilename().endsWith(`.${extension}`));
    if (extension === 'html') assert(file.suggestedFilename().endsWith('-client.html'));
    const path = join(artifacts, `${fixtureName}.${extension}`);
    await file.saveAs(path);
    const bytes = await readFile(path);
    assert(bytes.length > 500);
    const signature = Buffer.from({ pdf: '%PDF-', xlsx: 'PK', html: '<!doctype html>' }[extension]);
    assert(bytes.subarray(0, signature.length).equals(signature));
    return path;
  }

  function issueWorkbook(path) {
    const parse = `
from sys import argv
from zipfile import ZipFile
from xml.etree import ElementTree as ET
import json

ns = {'x': 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
with ZipFile(argv[1]) as archive:
    sheet = ET.fromstring(archive.read('xl/worksheets/sheet2.xml'))
    rows = sheet.findall('x:sheetData/x:row', ns)
    print(json.dumps([[cell.findtext('x:is/x:t', cell.findtext('x:v', '', ns), ns) for cell in row] for row in rows]))
`;
    return JSON.parse(execFileSync(python, ['-c', parse, path], { encoding: 'utf8' }));
  }

  async function checkSheets(source, fixture) {
    const dialog = page.getByRole('dialog', { name: 'Export to Google Sheets' });
    const create = dialog.getByRole('button', { name: 'Create spreadsheet' });
    const endpoint = base + '/api' + source + '/export?format=sheets';
    async function open() {
      await exportReport.click();
      await main.getByRole('button', { name: 'Google Sheets', exact: true }).click();
    }
    async function close() {
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached' });
      assert(await exportReport.evaluate(node => document.activeElement === node));
    }
    if (fixture === 'report') {
      await open();
      await dialog.getByRole('button', { name: 'Choose JSON file' }).waitFor();
      assert.equal(await create.count(), 0);
      await close();
      assert.equal((await page.request.post(endpoint, { data: { title: '  ' } })).status(), 400);
      assert.equal((await page.request.post(endpoint + '&ruleId=core-title-present', { data: { title: 'Test' } })).status(), 400);
    }
    const uploads = [];
    await page.route('**/api/sheets', route => {
      const body = route.request().postDataJSON();
      if (body.action === 'status') return route.fulfill({ json: { connected: true } });
      assert.equal(body.action, 'upload');
      uploads.push(body);
      return route.fulfill({ json: { url: 'https://docs.google.com/spreadsheets/d/example' } });
    });
    const pending = page.waitForResponse(endpoint);
    await open();
    const response = await pending;
    assert(response.ok(), await response.text());
    const preview = await response.json();
    await create.waitFor();
    assert.equal(preview.pages, 3);
    // The sitemap contributes a fourth, unvisited URL to the inventory.
    assert.equal(preview.tabs.find(tab => tab.name === 'Page inventory')?.rows, 4);
    for (const name of ['Summary', 'Categories', 'Issues', 'Page inventory']) {
      await dialog.getByText(name, { exact: true }).waitFor();
    }
    assert.equal(await dialog.getByLabel('New spreadsheet name').inputValue(), preview.title);
    assert(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth));
    await page.screenshot({ path: join(artifacts, fixture + '-sheets.png') });
    const refused = await page.request.post(base + '/api/sheets', {
      data: { action: 'upload', id: preview.id, confirm: false },
    });
    assert.equal(refused.status(), 400);
    assert.equal(uploads.length, 0);
    await create.click();
    await dialog.getByRole('link', { name: 'Open spreadsheet' }).waitFor();
    assert.deepEqual(uploads, [{ action: 'upload', id: preview.id, confirm: true }]);
    await close();
    await page.unroute('**/api/sheets');
  }

  const saved = await audit(true);
  await page.goto(base + saved);
  const exportReport = main.getByText('Export report', { exact: true });
  async function checkMenu(toggle) {
    const menu = toggle.locator('..');
    await toggle.press('Enter');
    await menu.locator('a').first().press('Escape');
    assert(await toggle.evaluate(node => node === document.activeElement && !node.parentElement.open));
    await toggle.press('Enter');
    await menu.locator('a,button').last().press('Tab');
    assert(await menu.evaluate(node => !node.open && !node.contains(document.activeElement)));
  }
  await checkMenu(exportReport);
  await exportReport.press('Enter');
  await download(main.getByRole('link', { name: 'Excel workbook', exact: true }), 'report', 'xlsx');
  await checkSheets(saved, 'report');
  await exportReport.click();
  const client = await download(main.getByRole('link', { name: 'Client HTML', exact: true }), 'report', 'html');
  const standard = await readFile(client, 'utf8');
  assert(standard.includes('SEO audit report | Sonjoo') && standard.includes('Executive summary'));
  assert(standard.includes('@page') && standard.includes('script-src \'none\''));
  await exportReport.click();
  await main.getByRole('button', { name: 'Branded HTML', exact: true }).click();
  const htmlDialog = main.getByRole('dialog', { name: 'Brand the HTML report' });
  assert.equal(await htmlDialog.getByRole('button', { name: 'Preview PDF' }).count(), 0);
  await htmlDialog.getByLabel('Agency name').fill('Morgan & Birch <SEO>');
  await htmlDialog.getByLabel('Client name').fill('بازار مشتری');
  await htmlDialog.getByLabel('White label', { exact: false }).check();
  await htmlDialog.getByLabel('Prioritized findings').uncheck();
  assert(await htmlDialog.getByLabel('HTTP status class Chart').isHidden());
  await htmlDialog.getByText('Charts and tables', { exact: true }).click();
  for (const section of ['HTTP status class Chart', 'Indexability Table', 'Followed incoming occurrences Chart',
    'Followed incoming occurrences Table', 'Distinct referring pages · all link types Table']) {
    const option = htmlDialog.getByLabel(section);
    assert(!await option.isChecked());
    await option.check();
  }
  await htmlDialog.getByText('Charts and tables · 5 selected', { exact: true }).click();
  await htmlDialog.getByLabel('Keep settings for a PDF copy').check();
  const branded = await download(htmlDialog.getByRole('button', { name: 'Download HTML' }), 'branded', 'html');
  const white = await readFile(branded, 'utf8');
  assert(white.includes('Morgan &amp; Birch &lt;SEO&gt;') && white.includes('بازار مشتری'));
  assert(!white.includes('Sonjoo') && !white.includes('Prioritized findings') && !white.includes('<script'));
  const inventory = await (await page.request.get(base + '/api' + saved + '/crawl?limit=1')).json();
  assert(inventory.total > 1);
  assert.equal(white.split('Full inventory · ' + inventory.total + ' of ' + inventory.total + ' URLs').length - 1, 4);
  const linksOnly = await page.request.post(base + '/api' + saved + '/export?format=client-html&path=alpha',
    { data: { sections: ['incomingTable'], whiteLabel: true } });
  assert(linksOnly.ok());
  const partial = await linksOnly.text();
  assert(partial.includes('Filtered Pages · 1 of ' + inventory.total + ' URLs'));
  assert(partial.includes('Followed incoming occurrences') && !partial.includes('<h2>Indexability</h2>'));
  const nextCopy = main.getByRole('dialog', { name: 'Brand the PDF report' });
  assert(await nextCopy.getByLabel('HTTP status class Chart').isChecked());
  assert(await nextCopy.getByLabel('White label', { exact: false }).isChecked());
  await nextCopy.getByText('Custom summary or repair plan', { exact: true }).click();
  await nextCopy.getByLabel('Report text', { exact: true }).fill('[pages: 999999]');
  await nextCopy.getByLabel('I reviewed these statements.').check();
  await nextCopy.press('Escape');
  await nextCopy.waitFor({ state: 'hidden' });
  await htmlDialog.waitFor({ state: 'hidden' });
  await exportReport.click();
  await download(main.getByRole('link', { name: 'Client PDF', exact: true }), 'report', 'pdf');
  await exportReport.click();
  await main.getByRole('button', { name: 'Branded PDF', exact: true }).click();
  const dialog = main.getByRole('dialog', { name: 'Brand the PDF report' });
  assert(!await dialog.getByLabel('White label', { exact: false }).isChecked());
  assert(await dialog.getByLabel('Prioritized findings').isChecked());
  assert(!await dialog.getByLabel('HTTP status class Chart').isChecked());
  assert.equal(await dialog.getByLabel('Report text', { exact: true }).inputValue(), '');
  assert(!await dialog.getByLabel('I reviewed these statements.').isChecked());
  await dialog.getByLabel('Agency name').fill('Morgan & Birch <SEO>');
  await dialog.getByLabel('Client name').fill('Northwind Market');
  await dialog.getByText('Charts and tables', { exact: true }).click();
  await page.setViewportSize({ width: 375, height: 812 });
  for (const section of ['Check outcomes', 'Rule coverage', 'HTTP status class', 'Indexability', 'Followed incoming occurrences']) {
    const chart = await dialog.getByLabel(section + ' Chart').boundingBox();
    const table = await dialog.getByLabel(section + ' Table').boundingBox();
    assert.equal(chart.y, table.y, section + ' choices stay on the same row');
  }
  await page.setViewportSize({ width: 1360, height: 900 });
  await page.screenshot({ path: join(artifacts, 'branding-dialog.png') });
  const axe = await page.evaluate(async () => (await window.axe.run('dialog[open]', {
    runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] },
  })).violations.map(({ id }) => id));
  assert.deepEqual(axe, []);
  await dialog.getByText('Custom summary or repair plan', { exact:true }).click();
  const narrative = dialog.getByLabel('Report text', { exact:true });
  await narrative.fill('[pages: 999999] [obsolete-action]');
  await dialog.getByRole('button', { name: 'Download PDF', exact: true }).click();
  assert(await narrative.isVisible());
  assert.match(await dialog.locator('.pdf-narrative').innerText(), /Contradiction/);
  assert.match(await dialog.locator('.pdf-narrative').innerText(), /Missing action ID/);
  await narrative.fill('');
  await dialog.getByLabel('Insert evidence').selectOption({ index:1 });
  assert.match(await narrative.inputValue(), /^\[.+\]$/);
  assert.equal(await dialog.locator('.pdf-narrative [role=status]').innerText(), '');
  await narrative.fill('');
  await dialog.getByLabel('Agency logo').setInputFiles({ name: 'not-an-image.png', mimeType: 'image/png', buffer: Buffer.from('<svg></svg>') });
  const previewButton = dialog.getByRole('button', { name: 'Preview PDF' });
  await previewButton.click();
  await dialog.getByRole('status').filter({ hasText: /must be a PNG/i }).waitFor();
  await previewButton.and(page.locator(':focus')).waitFor();
  await dialog.getByRole('button', { name: 'Download PDF', exact: true }).click();
  await dialog.getByRole('status').filter({ hasText: /must be a PNG/i }).waitFor();
  await dialog.getByLabel('Agency logo').setInputFiles({ name: 'logo.png', mimeType: 'image/png',
    buffer: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAG0lEQVR4nGMQ0XUnCTGMahiiGn4czCcJjUgNAPv3JBBW1uukAAAAAElFTkSuQmCC', 'base64') });
  await dialog.getByLabel('Keep settings for an HTML copy').check();
  await download(dialog.getByRole('button', { name: 'Download PDF', exact: true }), 'branded', 'pdf');
  await htmlDialog.getByText(/Download started/).waitFor();
  assert.equal(await htmlDialog.getByLabel('Client name').inputValue(), 'Northwind Market');
  assert.equal(await htmlDialog.getByLabel('Agency logo').evaluate(input => input.files.length), 1);
  assert(!await htmlDialog.getByLabel('Keep settings for a PDF copy').isChecked());
  const copy = await download(htmlDialog.getByRole('button', { name: 'Download HTML' }), 'copy', 'html');
  assert((await readFile(copy, 'utf8')).includes('Northwind Market'));
  await htmlDialog.waitFor({ state: 'hidden' });
  await dialog.waitFor({ state: 'hidden' });
  assert.equal(await exportReport.evaluate(node => document.activeElement === node), true);

  await exportReport.click();
  await main.getByRole('button', { name: 'Branded PDF', exact: true }).click();
  assert.equal(await dialog.getByLabel('Client name').inputValue(), '');
  assert.equal(await dialog.getByLabel('Agency logo').evaluate(input => input.files.length), 0);
  await dialog.getByText('Charts and tables', { exact: true }).click();
  await dialog.getByLabel('White label', { exact: false }).check();
  await dialog.getByLabel('Agency name').fill('استودیو ' + 'Bright '.repeat(12));
  await dialog.getByLabel('Client name').fill('بازار مشتری');
  for (const section of await dialog.locator('[name="sections"]').all()) await section.uncheck();
  await dialog.getByRole('button', { name: 'Download PDF' }).click();
  await dialog.getByText('Choose at least one report section.').waitFor();
  await dialog.getByLabel('Prioritized findings').check();
  await dialog.getByLabel('HTTP status class Chart').check();
  await dialog.getByLabel('Indexability Table').check();
  await dialog.getByLabel('Followed incoming occurrences Chart').check();
  await dialog.getByRole('button', { name: 'Preview PDF' }).click();
  const openPreview = dialog.getByRole('link', { name: 'Open PDF preview' });
  await openPreview.waitFor();
  assert((await openPreview.getAttribute('href')).startsWith('blob:'));
  await dialog.getByLabel('Agency name').fill('استودیو ' + 'Design '.repeat(12));
  assert(await openPreview.isHidden());
  const whitePath = await download(dialog.getByRole('button', { name: 'Download PDF' }), 'white-label', 'pdf');
  const checkOutline = (pdf, included, omitted) => {
    const data = pdf.toString('latin1');
    for (const title of ['SEO audit report', 'Scope and measurement coverage', included]) {
      assert(data.includes('/Title (' + title + ')'), 'Missing PDF outline entry ' + title);
    }
    assert(!data.includes('/Title (' + omitted + ')'));
    assert(!data.includes('SEO audit report | Sonjoo'));
  };
  checkOutline(await readFile(whitePath), 'Prioritized findings', 'Results by category');
  checkOutline(await readFile(whitePath), 'HTTP status class', 'Rule coverage');
  await dialog.waitFor({ state: 'hidden' });
  const empty = await page.request.post(base + '/api' + saved + '/export?format=pdf',
    { data: { whiteLabel: true, sections: [] } });
  assert.equal(empty.status(), 400);
  const logoReport = await page.request.post(base + '/api' + saved + '/export?format=pdf',
    { data: { whiteLabel: true, agency: 'Sonjoo customer', sections: ['categories'],
      logo: 'iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAG0lEQVR4nGMQ0XUnCTGMahiiGn4czCcJjUgNAPv3JBBW1uukAAAAAElFTkSuQmCC' } });
  assert(logoReport.ok());
  const logoBytes = await logoReport.body();
  checkOutline(logoBytes, 'Results by category', 'Prioritized findings');
  await writeFile(join(artifacts, 'white-logo.pdf'), logoBytes);
  await page.goto(base + saved + '#fix-core-title-present');
  const exportIssue = main.getByText('Export issue', { exact: true });
  await checkMenu(exportIssue);
  await page.setViewportSize({ width: 320, height: 700 });
  await exportIssue.click();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await download(main.getByRole('link', { name: 'Issue Excel workbook', exact: true }), 'issue', 'xlsx');
  await exportIssue.click();
  await download(main.getByRole('link', { name: 'Issue PDF', exact: true }), 'issue', 'pdf');
  const unknown = await page.request.get(base + '/api' + saved + '/export?format=xlsx&ruleId=nonexistent-rule');
  assert.equal(unknown.status(), 404);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(base + saved + '#crawl-explorer');
  await main.locator('#crawl-search').fill('Alpha catalog');
  await main.getByText('Showing 1 of 1 URL', { exact: true }).waitFor();
  await main.locator('#crawl-exports summary').click();
  const workbook = main.getByRole('link', { name: 'Page inventory XLSX', exact: true });
  const query = new URL(await workbook.getAttribute('href'), base).searchParams;
  assert.equal(query.get('q'), 'Alpha catalog');
  assert.equal(query.has('limit'), false);
  await download(workbook, 'filtered', 'xlsx');
  await download(main.getByRole('link', { name: 'Page inventory PDF', exact: true }), 'filtered', 'pdf');

  const retained = await audit(false);
  await page.goto(base + retained);
  await exportReport.click();
  await download(main.getByRole('link', { name: 'Excel workbook', exact: true }), 'retained', 'xlsx');
  await checkSheets(retained, 'retained');
  await exportReport.click();
  await download(main.getByRole('link', { name: 'Client HTML', exact: true }), 'retained', 'html');

  await page.setViewportSize({ width: 1360, height: 900 });
  const found = new URL('/healthy', target).href;
  const brokenReference = new URL('/answers/plan', target).href;
  for (const save of [true, false]) {
    const source = await audit(save, [found, brokenReference], ['geo']);
    const format = save ? 'saved' : 'retained';
    await page.goto(base + source + '#finding-geo-ai-bot-access');
    await main.getByText('Export evidence', { exact: true }).press('Enter');
    assert.equal(await main.getByText('Export issue', { exact: true }).count(), 0);
    const name = `advisory-${format}`;
    const workbook = await download(main.getByRole('link', { name: 'Evidence Excel workbook', exact: true }), name, 'xlsx');
    const [headers, ...records] = issueWorkbook(workbook);
    assert.deepEqual(headers.slice(0, 5), ['Recorded URL', 'Outcome', 'Recorded status', 'Recorded observation', 'Guidance']);
    assert.deepEqual(records.map(([url, outcome, status]) => [url, outcome, status]).sort(),
      [[brokenReference, 'Advisory', 'warn'], [found, 'Advisory', 'pass']].sort());
    await main.getByText('Export evidence', { exact: true }).press('Enter');
    await download(main.getByRole('link', { name: 'Evidence PDF', exact: true }), name, 'pdf');

    const response = await page.request.get(base + '/api' + source + '/rules/geo-llms-txt/pages');
    assert(response.ok(), await response.text());
    const { total, pages } = await response.json();
    assert.equal(total, 2);
    const byUrl = new Map(pages.map((row) => [row.pageUrl, row]));
    const optional = byUrl.get(found);
    assert.equal(optional?.status, 'pass');
    assert.equal(optional.scoringRole, 'not-applicable');
    assert.equal(optional.score, null);
    assert.equal(optional.details.direct.state, 'title-detected');
    const broken = byUrl.get(brokenReference);
    assert.equal(broken?.status, 'warn');
    assert.equal(broken.scoringRole, 'measured');
    assert.equal(broken.score, 90);
    assert.equal(broken.details.originalAdvisory, true);
    assert(broken.details.references.some(({ state }) => state === 'missing'));

    await page.goto(base + source + '#finding-geo-llms-txt');
    await main.getByText('Export issue', { exact: true }).press('Enter');
    assert.equal(await main.getByText('Export evidence', { exact: true }).count(), 0);
    const scored = await download(main.getByRole('link', { name: 'Issue Excel workbook', exact: true }), `authored-reference-${format}`, 'xlsx');
    const [scoredHeaders, ...scoredRecords] = issueWorkbook(scored);
    assert.deepEqual(scoredHeaders.slice(0, 5), ['Affected URL', 'Outcome', 'Check type', 'Recorded observation', 'Recommended fix']);
    assert.deepEqual(scoredRecords.map((record) => record.slice(0, 3)), [[brokenReference, 'warn', 'Measured']]);
  }
  console.log('Playwright verified Google Sheets previews, client and branded HTML and PDF, scored issues, advisory evidence, filtered inventory and retained exports.');
} finally {
  await browser.close();
}
