import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const { BASE_URL: base, TARGET_URL: target, CHROMIUM_PATH: chromiumPath, EXPORT_ARTIFACTS: artifacts } = process.env;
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

  async function audit(save) {
    const response = await page.request.post(base + '/api/runs', {
      data: { urlList: [missing, otherMissing, healthy].join('\n'), categories: ['core'], save },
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
    const path = join(artifacts, `${fixtureName}.${extension}`);
    await file.saveAs(path);
    const bytes = await readFile(path);
    assert(bytes.length > 500);
    assert(bytes.subarray(0, extension === 'pdf' ? 5 : 2).equals(Buffer.from(extension === 'pdf' ? '%PDF-' : 'PK')));
  }

  const saved = await audit(true);
  await page.goto(base + saved);
  const exportReport = main.getByText('Export report', { exact: true });
  await exportReport.press('Enter');
  await download(main.getByRole('link', { name: 'Excel workbook', exact: true }), 'report', 'xlsx');
  await exportReport.click();
  await download(main.getByRole('link', { name: 'Client PDF', exact: true }), 'report', 'pdf');
  await exportReport.click();
  await main.getByRole('button', { name: 'Branded PDF…', exact: true }).click();
  const dialog = main.getByRole('dialog', { name: 'Brand the PDF report' });
  await dialog.getByLabel('Agency name').fill('Morgan & Birch <SEO>');
  await dialog.getByLabel('Client name').fill('Northwind Market');
  await page.screenshot({ path: join(artifacts, 'branding-dialog.png') });
  const axe = await page.evaluate(async () => (await window.axe.run('dialog[open]', {
    runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] },
  })).violations.map(({ id }) => id));
  assert.deepEqual(axe, []);
  await dialog.getByLabel('Agency logo').setInputFiles({ name: 'not-an-image.png', mimeType: 'image/png', buffer: Buffer.from('<svg></svg>') });
  await dialog.getByRole('button', { name: 'Download PDF', exact: true }).click();
  await dialog.getByRole('status').filter({ hasText: /must be a PNG/i }).waitFor();
  await dialog.getByLabel('Agency logo').setInputFiles({ name: 'logo.png', mimeType: 'image/png',
    buffer: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAG0lEQVR4nGMQ0XUnCTGMahiiGn4czCcJjUgNAPv3JBBW1uukAAAAAElFTkSuQmCC', 'base64') });
  await download(dialog.getByRole('button', { name: 'Download PDF', exact: true }), 'branded', 'pdf');
  await dialog.waitFor({ state: 'hidden' });
  assert.equal(await exportReport.evaluate(node => document.activeElement === node), true);

  await page.goto(base + saved + '#fix-core-title-present');
  await main.getByText('Export issue', { exact: true }).click();
  await download(main.getByRole('link', { name: 'Issue Excel workbook', exact: true }), 'issue', 'xlsx');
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
  console.log('Playwright verified report, branded PDF, issue, filtered inventory and retained exports.');
} finally {
  await browser.close();
}
