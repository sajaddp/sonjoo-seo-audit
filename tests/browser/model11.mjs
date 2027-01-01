import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { chromium } from 'playwright';

const { BASE_URL: base, MODEL11_URL: fixture, MODEL11_SCREENSHOTS: screenshots } = process.env;
assert(base && fixture, 'Start Sonjoo and tests/fixtures/model11_site.py on isolated loopback ports');
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });

try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(base);

  async function json(path) {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }

  async function audit(mode) {
    const url = new URL(`/${mode}/`, fixture).href;
    const response = await page.request.post(`${base}/api/runs`, { data: {
      url, crawl: true, maxPages: 10, save: true,
      // The fixture sitemap lists every scenario. Keep each scoring population separate.
      discoverSitemaps: false, measureCwv: false,
      config: { external_links: { enabled: false } },
    } });
    assert.equal(response.status(), 202, await response.text());
    const { runId } = await response.json();
    for (let attempt = 0; attempt < 160; attempt++) {
      const state = await json(`/api/runs/${runId}`);
      if (state.status === 'complete') {
        const path = `/audits/${state.auditId}`;
        const { result } = await json(`/api${path}`);
        assert.equal(result.scoringVersion, 11);
        assert.equal(result.crawledPages, 10);
        assert.equal(result.ruleCoverage.selectedRules, 402);
        return { result, path, runId };
      }
      assert.equal(state.status, 'running', JSON.stringify(state));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
    assert.fail(`${mode} audit did not finish`);
  }

  const healthy = await audit('healthy');
  const metadata = await audit('metadata');
  const security = await audit('security');
  const defective = await audit('defective');
  const score = ({ result }) => {
    const value = result.overallScoreExact;
    assert(Number.isFinite(value));
    return value;
  };
  assert(score(healthy) > score(metadata), 'Restoring the descriptions must improve the score');
  assert(score(healthy) > score(security), 'Restoring the verified headers must improve the score');
  assert(score(defective) <= Math.min(score(metadata), score(security)));
  for (const { result } of [healthy, metadata, security, defective]) {
    assert.equal(result.scoreReliability.state, 'incomplete');
    assert.equal(result.scoreReliability.unknownApplicabilityPages, 2);
    assert.equal(result.scoreReliability.notApplicablePages, 1);
  }
  const scoreGapPoints = score(healthy) - score(defective);
  assert(scoreGapPoints >= 2, `Expected a gap of at least 2 points, got ${scoreGapPoints}`);
  const repairs = defective.result.reportSummary.repairQueue;
  for (const id of ['content-word-count', 'core-canonical-present', 'schema-present']) {
    assert(!repairs.some((item) => item.ruleId === id), `${id} must remain evidence without a universal repair`);
  }
  for (const [id, failedPages] of [['core-description-present', 3], ['security-x-content-type-options', 7]]) {
    const saved = await json(`/api${defective.path}/rules/${id}/pages?status=issues`);
    const retained = await json(`/api/runs/${defective.runId}/rules/${id}/pages?status=issues`);
    assert.equal(saved.pages.filter((row) => row.status === 'fail').length, failedPages);
    assert.deepEqual(saved, retained);
    assert(repairs.some((item) => item.ruleId === id));
  }

  const download = await page.request.get(`${base}/api${defective.path}/export?format=llm`);
  assert(download.ok(), await download.text());
  const xml = await download.text();
  const presentation = await page.evaluate((source) => {
    const root = new DOMParser().parseFromString(source, 'application/xml').documentElement;
    return { tag: root.tagName, score: root.getAttribute('score'), grade: root.getAttribute('grade'),
      health: root.getAttribute('health'), coverage: root.getAttribute('coverage'),
      firstChild: root.firstElementChild.tagName };
  }, xml);
  assert.deepEqual(presentation, { tag:'sonjoo-seo-audit', score:null, grade:null,
    health:'Poor', coverage:'Partial', firstChild:'instructions' });
  assert.doesNotMatch(xml, /provisionalScore|score-bounds| score="/);

  await page.goto(base + defective.path);
  const main = page.locator('main');
  await main.getByRole('heading', { name: 'Audit report', exact: true }).waitFor();
  await main.locator('.report-health').getByText('Poor', { exact: true }).waitFor();
  await main.getByText('Coverage · Partial', { exact: true }).waitFor();
  const snapshot = main.locator('.report-snapshot');
  assert.doesNotMatch(await snapshot.textContent(), /Score details|Provisional measured subset|Estimated range/);
  // Checked URL history contains page ratios, including crawls of exactly 100 pages.
  const summary = await snapshot.locator(':scope > :not(.metric-history)').allTextContents();
  assert.doesNotMatch(summary.join(' '), /\/\s*100\b/);
  if (screenshots) {
    await mkdir(screenshots, { recursive: true });
    await page.screenshot({ path: join(screenshots, 'provisional-desktop.png') });
  }
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
  if (screenshots) await page.screenshot({ path: join(screenshots, 'provisional-mobile.png') });

  const blockedEntry = await audit('blocked-entry');
  assert(score(blockedEntry) <= 49, 'A verified noindex entry cannot receive a passing score');
  assert(score(healthy) > 49, 'The intentional login exclusion must leave the entry uncapped');
  assert.equal(blockedEntry.result.scoreCap.caps[0].reason, 'The intended public entry page declares noindex.');
  await page.goto(base + blockedEntry.path);
  await main.locator('.report-health').getByText('Critical', { exact: true }).waitFor();
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ healthy: score(healthy), metadata: score(metadata), security: score(security),
    defective: score(defective), scoreGapPoints, entryBlocked: score(blockedEntry) }));
} finally {
  await browser.close();
}
