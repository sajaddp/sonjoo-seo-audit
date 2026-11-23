/** Verify both generated standalone HTML reports in Playwright.
 * REFERENCE_REPORT=... RUST_REPORT=... CHROMIUM_PATH=... node tests/reports.mjs
 */
import { chromium } from '../web/node_modules/playwright/index.mjs';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';
import { mkdir, writeFile } from 'node:fs/promises';
import assert from 'node:assert/strict';
const inputs = [['reference', process.env.REFERENCE_REPORT], ['rust', process.env.RUST_REPORT]];
assert(inputs.every(([, path]) => path), 'REFERENCE_REPORT and RUST_REPORT are required');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'], ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}) });
const outcomes = [];
try {
  for (const [implementation, file] of inputs) {
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(pathToFileURL(resolve(file)).href);
    const cards = await page.locator('.rule-card').count();
    assert(cards > 0);
    await page.locator('.filter-tab[data-filter=fail]').click();
    assert.equal(await page.locator('.rule-card:not(.hidden):not([data-status=fail])').count(), 0);
    await page.locator('.filter-tab[data-filter=notmeasured]').click();
    assert.equal(await page.locator('.rule-card:not(.hidden):not([data-status=notmeasured])').count(), 0);
    assert((await page.locator('details.quiet-rules[open]').count()) > 0);
    await page.locator('.theme-toggle').click();
    assert(['dark', 'light'].includes(await page.locator('html').getAttribute('data-theme')));
    assert.deepEqual(errors, []);
    outcomes.push({ implementation, cards, checks: ['failure filter', 'not-measured filter', 'quiet sections auto-open', 'theme toggle', 'no browser exceptions'] });
    await page.close();
  }
  assert.equal(outcomes[0].cards, outcomes[1].cards);
  const output = resolve(process.env.PLAYWRIGHT_REPORT || 'parity-artifacts/reports-browser.json');
  await mkdir(resolve(output, '..'), { recursive: true });
  await writeFile(output, JSON.stringify({ ok: true, reports: outcomes }, null, 2) + '\n');
  console.log(JSON.stringify({ ok: true, reports: outcomes }));
} finally {
  await browser.close();
}
