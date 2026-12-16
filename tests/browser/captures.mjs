import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const url = new URL('/crawl-branch/', process.env.TARGET_URL).href;
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });
try {
  const page = await browser.newPage();
  await page.goto(base);
  const client = page.request;
  const settings = { url, crawl: true, maxPages: 2, measureCwv: true, mobile: true,
    categories: ['mobile'], save: true, captureMiB: 8 };
  const start = data => client.post(base + '/api/runs', { data });
  for (const invalid of [{ save: false }, { captureMiB: 300 }, { staging: true }]) {
    const rejected = await start({ ...settings, ...invalid });
    assert.equal(rejected.status(), 400, await rejected.text());
  }
  const created = await start(settings);
  assert.equal(created.status(), 202, await created.text());
  const { runId } = await created.json();
  let audit;
  for (let i = 0; i < 360; i++) {
    const state = await (await client.get(base + '/api/runs/' + runId)).json();
    if (state.status === 'complete') { audit = '/audits/' + state.auditId; break; }
    assert.equal(state.status, 'running', JSON.stringify(state));
    await page.waitForTimeout(250);
  }
  assert(audit);
  const api = base + '/api' + audit;
  const endpoint = api + '/captures';
  const data = await (await client.get(endpoint + '?' + new URLSearchParams({ url }))).json();
  assert(data?.used > 0 && data.used <= data.budget, JSON.stringify(data));
  for (const kind of ['http-html', 'desktop-dom', 'desktop-png', 'mobile-dom', 'mobile-png']) {
    const item = data.items.find(entry => entry.kind === kind);
    assert.equal(item?.state, 'saved', JSON.stringify(data));
    const file = await client.get(endpoint + '?item=' + item.id + '&download=1');
    assert.match(file.headers()['content-disposition'], /attachment/);
    if (kind.endsWith('-png')) assert.equal((await file.body()).subarray(1,4).toString(), 'PNG');
    else assert.match(await file.text(), /Crawl branch/);
  }
  const inventory = await (await client.get(api + '/crawl')).json();
  assert.equal(inventory.rows.filter(row => row.mobileLayout?.viewportWidth).length, 2, JSON.stringify(inventory.rows.slice(0,2)));
  await page.goto(base + audit + '#crawl-url=' + encodeURIComponent(url));
  await page.getByText('Private captures', { exact: true }).click();
  await page.getByRole('button', { name: 'Inspect HTTP HTML' }).click();
  await page.locator('#crawl-url-view pre').filter({ hasText: 'Crawl branch' }).waitFor();
  await page.getByText('Mobile lab diagnostics', { exact: true }).click();
  await page.locator('#crawl-url-view input[type=file]').setInputFiles({
    name: 'lab.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({
      lighthouseVersion: '13', finalDisplayedUrl: url, configSettings: { formFactor: 'mobile' },
      audits: { 'target-size': { scoreDisplayMode: 'binary', score: 0 } },
    })),
  });
  await page.getByText('target-size', { exact: true }).waitFor();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Delete all captures for this audit' }).click();
  await page.getByText('Private captures deleted.').waitFor();
  assert.equal((await client.get(endpoint + '?item=1')).ok(), false);
  assert((await client.get(api + '/crawl')).ok());
} finally {
  await browser.close();
}
