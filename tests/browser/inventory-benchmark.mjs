// Manual benchmark only. Use an isolated saved healthy 50k crawl (docs/INVENTORY_BENCHMARK.md).
import assert from 'node:assert/strict';
import { chromium } from 'playwright';

const { BASE_URL: base, CHROMIUM_PATH: executablePath } = process.env;
assert(base && /^http:\/\/127\.0\.0\.1:\d+$/.test(base));
const browser = await chromium.launch({ executablePath });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  page.setDefaultTimeout(60000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('response', response => {
    if (response.status() >= 400) errors.push(response.status() + ' ' + response.url());
  });
  await page.goto(base);
  const audits = await page.evaluate(async () => (await fetch('/api/audits?limit=2')).json());
  assert.equal(audits.length, 1);
  const { auditId, pagesAudited, startUrl } = audits[0];
  assert.equal(pagesAudited, 50000);
  assert.match(startUrl, /^http:\/\/127\.0\.0\.1:\d+\/$/);
  const report = '/audits/' + auditId;

  // Derive the expected windows from the fixture, independently of the dashboard.
  const sections = ['category', 'listing', 'article', 'product'];
  const urls = Array.from({ length: pagesAudited }, (_, i) =>
    i ? startUrl + sections[(i - 1) % 4] + '/' + String(i).padStart(5, '0') : startUrl);
  const ordered = urls.toSorted();
  const articles = ordered.filter(url => url.includes('/article/'));
  const byTitle = urls.map((_, i) => String(i)).filter(i => i !== '1').sort().map(i => urls[i]);
  const descending = [...byTitle.toReversed(), urls[1]];
  const search = page.locator('#crawl-search');
  const apply = page.locator('#crawl-filters [type=submit]');
  const sort = page.locator('th[data-column=title] .inventory-sort');
  const rows = '#crawl-table tbody [data-crawl-url]';

  // Record from the input event, excluding Playwright's scroll and actionability waits.
  await page.evaluate(() => localStorage.setItem('sonjoo.inventory.page-size', '100'));
  await page.addInitScript(() => {
    for (const event of ['click', 'input', 'keydown']) {
      document.addEventListener(event, () => { window.started = performance.now(); }, true);
    }
  });

  const samples = {};
  async function measure(name, action, ready, expected, total = pagesAudited) {
    await action();
    await (await page.waitForFunction(ready)).dispose();
    const timing = await page.evaluate(async ({ name, endpoint }) => {
      // Allow a paint between the result becoming ready and the final timestamp.
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const start = name === 'summary' ? 0 : window.started;
      const end = performance.now();
      const requests = performance.getEntriesByType('resource').filter(entry =>
        entry.startTime >= start && new URL(entry.name).pathname === endpoint);
      return { elapsed: end - start, api: requests.map(entry => entry.duration) };
    }, { name, endpoint: '/api' + report + (name === 'summary' ? '' : '/crawl') });
    assert.equal(timing.api.length, 1, name);
    assert(timing.elapsed >= timing.api[0], name);
    if (expected) {
      assert.deepEqual(await page.locator(rows).evaluateAll(items => items.map(a => a.dataset.crawlUrl)), expected);
      const notice = await page.locator('#crawl-notice').innerText();
      assert(notice.endsWith('of ' + total.toLocaleString('en-US') + (total === 1 ? ' URL' : ' URLs')), notice);
    }
    assert.deepEqual(errors, []);
    (samples[name] ??= []).push([timing.elapsed, timing.api[0]]);
  }

  function next(name, list) {
    return measure(name, () => page.locator('#crawl-next').click(),
      () => document.querySelector('#crawl-page-number').value === '2', list.slice(100, 200), list.length);
  }

  for (let round = 0; round <= 10; round++) {
    await page.goto('about:blank');
    await measure('summary', () => page.goto(base + report), () => document.querySelector('.report-snapshot'));
    await measure('pages', () => page.keyboard.press('Control+k'),
      () => document.querySelectorAll('#crawl-table tbody tr').length === 100, ordered.slice(0, 100));
    await next('next', ordered);
    for (const n of [25000, 50000]) {
      await page.getByRole('button', { name: 'Jump to row' }).click();
      const input = page.locator('#crawl-row-number');
      await input.fill(String(n));
      await measure('row' + n, () => input.press('Enter'),
        () => document.activeElement.hasAttribute('data-crawl-url'), ordered.slice(n - 100, n));
      assert.equal(await page.locator(':focus').getAttribute('data-crawl-url'), ordered[n - 1]);
    }
    await measure('inspect', () => page.locator(rows).last().click(),
      () => document.querySelector('#crawl-url-view[open] .url-detail #crawl-url-title'));
    assert.equal(await page.locator('#crawl-url-title').innerText(), ordered.at(-1));
    await page.locator('#crawl-return').click();
    await page.locator('#crawl-url-view[open]').waitFor({ state: 'hidden' });

    await measure('search', () => search.fill('/article/49999'),
      () => document.querySelectorAll('#crawl-table tbody tr').length === 1, [urls[49999]], 1);
    await measure('clearSearch', () => search.fill(''),
      () => document.querySelectorAll('#crawl-table tbody tr').length === 100, ordered.slice(0, 100));
    await page.locator('[aria-controls=crawl-filter-panel]').click();
    await page.locator('#crawl-path').fill('/article/');
    await measure('path', () => apply.click(),
      () => document.querySelector('#crawl-page-number').max === '125', articles.slice(0, 100), articles.length);
    await next('filteredNext', articles);
    await page.locator('#crawl-path').fill('');
    await page.locator('#crawl-title-state').selectOption('missing');
    await measure('missingTitle', () => apply.click(),
      () => document.querySelectorAll('#crawl-table tbody tr').length === 1, [urls[1]], 1);
    await measure('clearFilters', () => page.locator('#crawl-filters [type=reset]').click(),
      () => document.querySelectorAll('#crawl-table tbody tr').length === 100, ordered.slice(0, 100));
    await measure('titleAsc', () => sort.click(),
      () => document.querySelector('th[data-column=title][aria-sort=ascending]'), byTitle.slice(0, 100));
    await measure('titleDesc', () => sort.click(),
      () => document.querySelector('th[data-column=title][aria-sort=descending]'), descending.slice(0, 100));
    await next('sortedNext', descending);
    console.error('Verified round', round, round === 0 ? '(warm-up)' : '');
  }
  console.log('action,round,elapsedMs,apiMs');
  for (const [name, values] of Object.entries(samples)) {
    values.forEach(([elapsed, api], i) =>
      console.log([name, i || 'warmup', elapsed.toFixed(1), api.toFixed(1)].join(',')));
  }
} finally {
  await browser.close();
}
