import { writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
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
    categories: ['mobile'], save: true, captureMiB: 8, warc: true };
  const start = data => client.post(base + '/api/runs', { data });
  for (const invalid of [{ save: false }, { captureMiB: 300 }, { staging: true }]) {
    const rejected = await start({ ...settings, ...invalid });
    assert.equal(rejected.status(), 400, await rejected.text());
  }
  async function run(options) {
    const created = await start(options);
    assert.equal(created.status(), 202, await created.text());
    const { runId } = await created.json();
    for (let i = 0; i < 360; i++) {
      const state = await (await client.get(base + '/api/runs/' + runId)).json();
      if (state.status === 'complete') return '/audits/' + state.auditId;
      assert.equal(state.status, 'running', JSON.stringify(state));
      await page.waitForTimeout(250);
    }
    assert.fail('Crawl timed out');
  }
  const audit = await run(settings);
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
  const wacz = await client.get(endpoint + '?export=wacz');
  assert.equal(wacz.headers()['content-type'], 'application/wacz');
  const packaged = await wacz.body();
  assert(packaged.includes('archive/crawl.warc.gz') && packaged.includes('indexes/index.cdx'));
  if (process.env.CAPTURE_WACZ) await writeFile(process.env.CAPTURE_WACZ, packaged);
  const archive = await client.get(endpoint + '?export=warc');
  assert.equal(archive.headers()['content-type'], 'application/warc', await archive.statusText());
  const bytes = await archive.body();
  if (process.env.CAPTURE_WARC) await writeFile(process.env.CAPTURE_WARC, bytes);
  let offset = 0;
  const responses = [];
  while (offset < bytes.length) {
    const end = bytes.indexOf('\r\n\r\n', offset);
    assert(end > offset);
    const header = bytes.subarray(offset, end).toString();
    assert.match(header, /^WARC\/1\.1\r\n/);
    const length = Number(header.match(/Content-Length: (\d+)/)[1]);
    const block = bytes.subarray(end + 4, end + 4 + length);
    assert(header.includes('WARC-Block-Digest: sha256:' + createHash('sha256').update(block).digest('hex')));
    if (header.includes('WARC-Type: response')) {
      const body = block.subarray(block.indexOf('\r\n\r\n') + 4);
      assert(header.includes('WARC-Payload-Digest: sha256:' + createHash('sha256').update(body).digest('hex')));
      responses.push({ header, body });
    }
    offset = end + 8 + length;
  }
  assert.equal(offset, bytes.length);
  assert(responses.some(({header,body}) => header.includes('warc-http') && body.includes('Crawl branch')));
  for (const device of ['desktop','mobile']) {
    assert(responses.some(({header,body}) => header.includes('warc-' + device) && header.includes('/crawl-fixture.png') && body.subarray(1,4).toString() === 'PNG'));
  }
  const inventory = await (await client.get(api + '/crawl')).json();
  assert.equal(inventory.rows.filter(row => row.mobileLayout?.viewportWidth).length, 2, JSON.stringify(inventory.rows.slice(0,2)));
  await page.goto(base + audit + '#crawl-url=' + encodeURIComponent(url));
  await page.locator('#crawl-url-view summary').getByText('Private captures', { exact: true }).click();
  await page.getByRole('link', { name: 'Export crawl WARC' }).waitFor();
  const liveRequests = [];
  page.on('request', request => { if (new URL(request.url()).origin === new URL(url).origin) liveRequests.push(request.url()); });
  await page.getByRole('button', { name: 'Replay crawl' }).click();
  const replay = page.getByRole('dialog', { name: 'Archived crawl' });
  await replay.getByRole('heading', { name: url }).waitFor();
  await replay.getByRole('button', { name: /First/ }).getByRole('img', { name: 'Fixture' }).waitFor();
  const source = replay.getByRole('combobox', { name: 'Page source' });
  assert.equal(await source.inputValue(), 'desktop-dom');
  await page.setViewportSize({ width: 360, height: 740 });
  for (const kind of ['http-html', 'mobile-dom', 'desktop-dom']) {
    await source.selectOption(kind);
    const article = replay.getByRole('article');
    await article.getByRole('button', { name: /First/ }).waitFor();
    assert.doesNotMatch(await article.textContent(), /Crawl branch/);
    assert(await replay.evaluate(dialog => dialog.scrollWidth <= dialog.clientWidth));
    const image = article.getByRole('img', { name: 'Fixture' });
    await image.scrollIntoViewIfNeeded();
    assert(await image.evaluate(async img => { await img.decode(); return img.naturalWidth > 0; }));
  }
  await page.setViewportSize({ width: 1280, height: 720 });
  if (process.env.ARCHITECTURE_SCREENSHOTS) await page.screenshot({ path: process.env.ARCHITECTURE_SCREENSHOTS + '/replay.png' });
  await replay.getByRole('button', { name: 'Second' }).click();
  await replay.getByText(/Page unavailable in this crawl/).waitFor();
  await replay.getByRole('button', { name: 'Back' }).click();
  await replay.getByRole('button', { name: 'First' }).click();
  await replay.getByRole('heading', { name: url + 'first' }).waitFor();
  await replay.getByRole('article').waitFor();
  await replay.getByRole('button', { name: 'All pages' }).click();
  await replay.getByRole('button', { name: url, exact: true }).waitFor();
  await page.keyboard.press('Escape');
  await replay.waitFor({ state: 'detached' });
  assert(await page.getByRole('button', { name: 'Replay crawl' }).evaluate(button => document.activeElement === button));
  assert.deepEqual(liveRequests, []);
  const history = await browser.newPage();
  await history.goto(base + '/history');
  await history.getByRole('button', { name: 'Replay crawl', exact: true }).click();
  const saved = history.getByRole('dialog', { name: 'Archived crawl' });
  await saved.getByRole('button', { name: url, exact: true }).click();
  await saved.getByRole('heading', { name: url, exact: true }).waitFor();
  await saved.getByRole('article').waitFor();
  await history.goto(base + audit + '#crawl-explorer');
  const social = history.locator('#social-tags');
  await social.locator('summary').click();
  const row = social.getByRole('row').filter({ has: history.getByRole('link', { name: url, exact: true }) });
  history.on('request', request => {
    if (!request.url().startsWith(base + '/') || request.url().includes('draft.png')) liveRequests.push(request.url());
  });
  await row.getByRole('button', { name: 'Preview & edit' }).click();
  const editor = history.getByRole('dialog', { name: 'Social preview & HTML' });
  const image = editor.locator('.social-card img');
  assert(await image.evaluate(async img => { await img.decode(); return img.naturalWidth > 0; }));
  assert((await image.evaluate(img => img.src)).startsWith(endpoint + '?resource='));
  await editor.getByLabel('og:image').fill(url + 'draft.png');
  await editor.getByText('Image not captured').waitFor();
  await editor.getByRole('button', { name: 'Reset edits' }).click();
  await editor.getByLabel('Preview platform').selectOption('X');
  await image.waitFor();
  assert.deepEqual(liveRequests, []);
  await history.close();
  await page.getByRole('button', { name: 'Inspect HTTP HTML' }).click();
  await page.locator('#crawl-url-view pre').filter({ hasText: 'Crawl branch' }).waitFor();
  await page.locator('#crawl-url-view summary').getByText('Mobile lab diagnostics', { exact: true }).click();
  await page.locator('#crawl-url-view input[type=file]').setInputFiles({
    name: 'lab.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({
      lighthouseVersion: '13', finalDisplayedUrl: url, configSettings: { formFactor: 'mobile' },
      audits: { 'target-size': { scoreDisplayMode: 'binary', score: 0 } },
    })),
  });
  await page.getByText('target-size', { exact: true }).waitFor();
  await page.getByText('Manage captures for this audit', { exact: true }).click();
  await page.getByRole('button', { name: 'Delete all captures for this audit' }).click();
  const deletion = page.getByRole('dialog', { name: 'Delete all private captures for this audit?' });
  assert(await deletion.getByRole('button', { name: 'Cancel' }).evaluate(node => node === document.activeElement));
  await deletion.getByRole('button', { name: 'Delete captures' }).click();
  await page.getByText('Private captures deleted.').waitFor();
  assert.equal((await client.get(endpoint + '?item=1')).ok(), false);
  assert((await client.get(api + '/crawl')).ok());
  assert(!(await client.get(endpoint + '?export=warc')).ok());
  assert(!(await client.get(endpoint + '?export=wacz')).ok());
  assert(!(await client.get(endpoint + '?replay=1')).ok());
  const redirect = new URL('/page-inventory/redirect', url).href;
  const secret = new URL('/url-detail/article?note=excluded-private-value', url).href;
  const privateRedirects = ['private', 'cookie'].map(kind => new URL('/page-inventory/' + kind + '-redirect', url).href);
  const list = await run({ url: redirect, urlList: [redirect, secret, ...privateRedirects].join('\n'), save: true, measureCwv: false,
    categories: ['core'], captureMiB: 1, warc: true });
  const result = await client.get(base + '/api' + list + '/captures?export=warc');
  const raw = await result.text();
  assert.match(raw, /WARC-Truncated: unspecified/);
  assert.match(raw, /HTTP\/1\.1 302 Found\r\nlocation: http:\/\/[^/]+\/page-inventory\/alpha/);
  assert.match(raw, /Alpha catalog/);
  assert(!raw.includes('excluded-private-value'));
  for (const address of privateRedirects) {
    assert(!raw.includes('WARC-Target-URI: ' + address + '\r\n'), 'Archived private redirect ' + address);
  }
} finally {
  await browser.close();
}
