/** End-to-end browser regression for the unchanged upstream dashboard workflow.
 * The orchestrator must start the API and target site in this process namespace.
 * BASE_URL=http://127.0.0.1:7360 TARGET_URL=http://... node tests/dashboard.mjs
 */
import assert from 'node:assert/strict';
import { readFile, mkdir, writeFile } from 'node:fs/promises';
import { chromium } from '../web/node_modules/playwright/index.mjs';
const base = process.env.BASE_URL || 'http://127.0.0.1:7360';
const target = process.env.TARGET_URL;
assert(target, 'TARGET_URL must be the same controlled site used for reference parity');
const report = { base, target, steps: [], consoleErrors: [], pageErrors: [] };
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'], ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}) });
try {
  const context = await browser.newContext({ acceptDownloads: true });
  const page = await context.newPage();
  page.on('pageerror', error => report.pageErrors.push(error.message));
  page.on('console', message => { if (message.type() === 'error') report.consoleErrors.push(message.text()); });
  const response = await page.goto(`${base}/run`);
  assert.equal(response.status(), 200);
  await page.getByRole('textbox', { name: 'URL to audit' }).waitFor();
  report.steps.push('URL entry form loaded');
  await page.getByRole('textbox', { name: 'URL to audit' }).fill(target);
  await page.getByRole('button', { name: 'Run audit', exact: true }).click();
  await page.waitForURL(/\/audits\/\d{4}-\d{2}-\d{2}-[a-z0-9]+$/, { timeout: 180_000 });
  const auditId = new URL(page.url()).pathname.split('/').pop();
  report.auditId = auditId;
  const detail = await page.evaluate(async id => {
    const response = await fetch(`/api/audits/${id}`);
    if (!response.ok) throw new Error(`Audit detail HTTP ${response.status}`);
    return response.json();
  }, auditId);
  if(process.env.PLAYWRIGHT_DETAIL) await writeFile(process.env.PLAYWRIGHT_DETAIL,JSON.stringify(detail,null,2)+'\n');
  assert(detail.result.categoryResults.length > 0);
  assert.equal(typeof detail.result.overallScore, 'number');
  report.score = detail.result.overallScore;
  report.ruleCount = detail.result.categoryResults.reduce((sum, category) => sum + category.results.length, 0);
  report.steps.push('Audit completed and navigated to persisted report');
  await page.getByRole('button', { name: 'Export', exact: true }).waitFor();
  if (process.env.EXPECT_RUST !== 'false') {
    assert.match(await page.locator('footer').innerText(), /Created by Sajad Dehshiri/);
    assert.match(await page.title(), /SEO Audit with Rust/);
  }
  report.exports = [];
  for (const [label, format] of [['HTML', 'html'], ['Markdown', 'markdown'], ['JSON', 'json'], ['LLM', 'llm']]) {
    await page.getByRole('button', { name: 'Export', exact: true }).click();
    const item = page.getByRole('menuitem', { name: new RegExp(`^${label}`) });
    const downloadPromise = page.waitForEvent('download', { timeout: 30_000 });
    await item.click();
    const download = await downloadPromise;
    assert.equal(await download.failure(), null);
    const text = await readFile(await download.path(), 'utf8');
    assert(text.length > 0);
    if (format === 'json') {
      const exported = JSON.parse(text);
      assert.equal((exported.result || exported).overallScore, detail.result.overallScore);
    } else if (format === 'html') assert.match(text, /<!DOCTYPE html>/i);
    else if (format === 'markdown') assert.match(text, /^# SEO Audit Report/);
    else assert.match(text, /^<seo-audit\b/);
    report.exports.push({ format, filename: download.suggestedFilename(), bytes: Buffer.byteLength(text) });
    await page.getByRole('button', { name: 'Export', exact: true }).waitFor();
  }
  report.steps.push('Downloaded HTML, Markdown, JSON and LLM reports');
  await page.reload();
  await page.getByRole('button', { name: 'Export', exact: true }).waitFor();
  assert.equal(new URL(page.url()).pathname, `/audits/${auditId}`);
  report.steps.push('Report survived a page reload');
  await page.getByRole('link', { name: 'History', exact: true }).click();
  await page.waitForURL(`${base}/`);
  await page.locator(`a[href="/audits/${auditId}"]`).first().waitFor();
  report.steps.push('Saved audit appeared in history');
  assert.deepEqual(report.pageErrors, [], 'No uncaught browser exceptions');
  report.ok = true;
  const output = process.env.PLAYWRIGHT_REPORT || 'parity-artifacts/dashboard.json';
  await mkdir(new URL('.', `file://${process.cwd()}/${output}`).pathname, { recursive: true });
  await writeFile(output, JSON.stringify(report, null, 2) + '\n');
  console.log(JSON.stringify(report));
} finally {
  await browser.close();
}
