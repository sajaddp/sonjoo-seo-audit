// Run only against an isolated workspace seeded with the /inventory fixture.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { chromium } from 'playwright';

const { BASE_URL: base, CAPTURE_DIR: output, CHROMIUM_PATH: executablePath } = process.env;
assert(base && output, 'Set BASE_URL and CAPTURE_DIR for an isolated test dashboard');
await mkdir(output, { recursive: true });
const browser = await chromium.launch({ executablePath });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 960 } });
  page.setDefaultTimeout(10000);
  await page.goto(base);
  const audits = await page.evaluate(async () => (await fetch('/api/audits?limit=10')).json());
  assert(audits.length && audits.every(row => /^http:\/\/(127\.0\.0\.1|localhost):\d+\//.test(row.startUrl)));
  const crawl = audits.find(row => row.startUrl.endsWith('/inventory') && row.pagesAudited > 1);
  assert(crawl, 'Save an audit of tests/fixtures/sites.py /inventory first');
  const report = '/audits/' + crawl.auditId;
  for (const [view, route, ready] of [
    ['home', '/', '.overview-priorities a'],
    ['sites', '/sites', '.lib-identity a'],
    ['history', '/history?domain=' + crawl.domain, '.lib-trend-details'],
    ['setup', '/run', 'main form'],
    ['summary', report, '#report-overview h2'],
    ['issue', report + '#fix-links-broken-internal', '#fix-links-broken-internal'],
    ['pages', report + '#crawl-explorer', 'a[data-crawl-url]'],
    ['logs', '/logs', 'main h1'],
  ]) {
    // Give each fragment its own navigation and performance time origin.
    await page.goto('about:blank');
    await page.goto(base + route);
    await page.locator(ready).first().waitFor();
    const metrics = await page.evaluate(() => ({
      readyMs: Math.round(performance.now()), nodes: document.getElementsByTagName('*').length,
      requests: performance.getEntriesByType('resource').length,
      heapMiB: Math.round(performance.memory.usedJSHeapSize / 1048576),
    }));
    console.log(view, metrics);
    await page.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: output + '/' + view + '.png' });
  }
} finally {
  await browser.close();
}
