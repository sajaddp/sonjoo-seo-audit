import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const target = process.env.TARGET_URL;
assert(base && target, 'Start the dashboard and a test website first');
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.CHROMIUM_PATH,
  args: ['--no-sandbox'],
});

try {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 320, height: 790 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.setDefaultTimeout(15000);

  async function audit(save) {
    await page.getByRole('link', { name: 'New audit' }).click();
    await page.getByLabel('Website URL').fill(target);
    await page.getByRole('checkbox', { name: 'Save to history' }).setChecked(save);
    await page.getByRole('button', { name: 'Run audit' }).click();
    await page.waitForURL(save ? '**/audits/*' : '**/runs/*', { timeout: 30000 });
    await page.getByRole('heading', { name: 'Audit report' }).waitFor();
    assert.match(await page.locator('#report-url').innerText(), /127\.0\.0\.1/);
    assert.match(await page.locator('#score').innerText(), /^\d+ \/ 100$/);
    assert.equal(await page.locator('footer').innerText(), 'Created by Sajad Dehshiri');
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    return page.url();
  }

  await page.goto(base);
  const first = await audit(true);
  await page.getByText('Export report', { exact: true }).click();
  for (const type of ['HTML', 'JSON', 'Markdown', 'LLM']) {
    const next = page.waitForEvent('download');
    await page.getByRole('link', { name: type, exact: true }).click();
    const download = await next;
    assert.equal(await download.failure(), null);
    const body = await readFile(await download.path(), 'utf8');
    if (type === 'HTML') {
      assert.match(body, /<h1>SEO Audit Report<\/h1>/);
      assert.match(body, /Created by Sajad Dehshiri/);
    } else if (type === 'JSON') {
      const { result } = JSON.parse(body);
      assert.equal(result.url, target);
      assert(result.categoryResults.flatMap((category) => category.results).length > 0);
    } else if (type === 'Markdown') {
      assert.match(body, /^# SEO Audit Report/);
    } else {
      assert.match(body, /^<seo-audit\b/);
    }
  }

  const second = await audit(true);
  assert.notEqual(second, first);
  await page.reload();
  await page.getByRole('heading', { name: 'Audit report' }).waitFor();
  assert.equal(page.url(), second);
  await page.getByLabel('Status', { exact: true }).selectOption('not-measured');
  assert(await page.locator('.finding').count() > 0);
  assert.equal(await page.locator('.finding .tag:not(.not-measured)').count(), 0);

  await audit(false);
  await page.getByRole('button', { name: 'Save result' }).click();
  await page.waitForURL('**/audits/*');
  const savedLater = new URL(page.url()).pathname;

  await page.getByRole('link', { name: 'History' }).click();
  await page.getByRole('heading', { name: 'Audit history' }).waitFor();
  for (const path of [new URL(first).pathname, new URL(second).pathname, savedLater]) {
    await page.locator(`a[href="${path}"]`).waitFor();
  }
  assert.deepEqual(errors, []);
  console.log('Dashboard: two saved audits, four downloads, reload, filtering, save later and history passed at 320 px.');
} finally {
  await browser.close();
}
