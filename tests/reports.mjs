/** Verify a standalone HTML report in Playwright.
 * REPORT_HTML=... CHROMIUM_PATH=... node tests/reports.mjs
 */
import { chromium } from '../web/node_modules/playwright/index.mjs';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';
import { mkdir, writeFile } from 'node:fs/promises';
import assert from 'node:assert/strict';
const file = process.env.REPORT_HTML;
assert(file, 'REPORT_HTML must point to a report with failed and unmeasured findings');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'], ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}) });
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(pathToFileURL(resolve(file)).href);
  const cards = page.locator('.rule-card');
  const total = await cards.count();
  for (const status of ['fail', 'notmeasured']) {
    const expected = await cards.and(page.locator(`[data-status=${status}]`)).count();
    assert(expected > 0 && expected < total, `Test report needs mixed findings including ${status}`);
    await page.locator(`.filter-tab[data-filter=${status}]`).click();
    const visible = page.locator('.rule-card:not(.hidden)');
    assert.equal(await visible.count(), expected);
    assert.equal(await visible.and(page.locator(`:not([data-status=${status}])`)).count(), 0);
  }
  assert((await page.locator('details.quiet-rules[open]').count()) > 0);
  const html = page.locator('html');
  const before = await html.getAttribute('data-theme');
  await page.locator('.theme-toggle').click();
  const after = await html.getAttribute('data-theme');
  assert(['dark', 'light'].includes(after));
  assert.notEqual(after, before);
  assert.deepEqual(errors, []);
  const result = { ok: true, cards: total, checks: ['failure filter', 'not-measured filter', 'quiet sections auto-open', 'theme toggle', 'no browser exceptions'] };
  await page.close();
  const output = resolve(process.env.PLAYWRIGHT_REPORT || 'parity-artifacts/reports-browser.json');
  await mkdir(resolve(output, '..'), { recursive: true });
  await writeFile(output, JSON.stringify(result, null, 2) + '\n');
  console.log(JSON.stringify(result));
} finally {
  await browser.close();
}
