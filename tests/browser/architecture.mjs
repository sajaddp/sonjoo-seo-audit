import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const {
  BASE_URL: base, TARGET_URL: target, CHROMIUM_PATH: chromiumPath,
  ARCHITECTURE_DATABASE: database, ARCHITECTURE_PYTHON: python, ARCHITECTURE_SCREENSHOTS: screenshots,
} = process.env;
assert(base && target && database, 'Start the dashboard and its fixture with an isolated audit store');
const origin = new URL(target).origin;
const url = (path) => new URL('/architecture-' + path, origin).href;
const entry = url('home');
const guide = url('guides/start');
const topic = url('guides/topic');
const deep = url('guides/deep');
const catalog = url('shop/catalog');
const preview = url('shop/preview');
const broken = url('missing/expired');
const queued = url('guides/queued');
const orphan = url('guides/lost');
const browser = await chromium.launch({ executablePath: chromiumPath, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, hasTouch: true, colorScheme: 'light', reducedMotion: 'reduce' });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const main = page.locator('main');
  const heading = main.getByRole('heading', { name: 'Site Architecture Explorer', exact: true });
  const graph = main.getByRole('region', { name: 'Site architecture map' });
  const layouts = main.getByRole('group', { name: 'View by', exact: true });
  const switchView = label => layouts.locator('select').filter({ has: page.getByText(label, { exact: true }) }).selectOption({ label });
  const zoomControls = main.getByRole('group', { name: 'Map zoom controls' });
  const inspector = main.getByRole('region', { name: 'URL and links' });
  const results = main.getByRole('region', { name: 'URLs in this view' });
  const search = main.getByLabel('Search URLs');
  const nodes = graph.locator('[data-architecture-url]');
  const graphNode = (exactUrl) => graph.locator(`button[data-architecture-url=${JSON.stringify(exactUrl)}]`);
  const onlyGraphNode = (exactUrl) => graphNode(exactUrl).and(graph.locator('button[data-architecture-url]:only-of-type'));
  const fact = (name, value) => inspector.locator('.architecture-facts > div')
    .filter({ has: page.getByText(name, { exact: true }) }).getByText(value, { exact: true });

  async function json(path) {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }
  const architecture = (record, options = {}) => json(`/api${record}/crawl?${new URLSearchParams({ view: 'architecture', ...options })}`);
  async function start(options) {
    const response = await page.request.post(base + '/api/runs', { data: options });
    assert.equal(response.status(), 202, await response.text());
    const { runId } = await response.json();
    for (let attempt = 0; attempt < 160; attempt++) {
      const state = await json('/api/runs/' + runId);
      if (state.status === 'complete') return state;
      assert.equal(state.status, 'running', JSON.stringify(state));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
    assert.fail('The architecture fixture audit did not finish');
  }
  const capture = async (name) => {
    if (!screenshots) return;
    await mkdir(screenshots, { recursive: true });
    await page.screenshot({ path: join(screenshots, `${name}.png`) });
  };
  const accessibility = async () => {
    const violations = await page.evaluate(async () => (await window.axe.run('.architecture-explorer', {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] },
    })).violations.map(({ id, nodes: failures }) => [id, ...failures.map((failure) => failure.target)]));
    assert.deepEqual(violations, []);
  };
  const requestCount = async () => Number(await (await page.request.get(`${origin}/_fixture/architecture-requests`)).text());

  await page.goto(base);
  const crawl = await start({ url: entry, crawl: true, maxPages: 12, categories: ['core', 'links'], save: true });
  const saved = `/audits/${crawl.auditId}`;
  const capturedRequests = await requestCount();
  const overview = await architecture(saved);
  const byUrl = new Map(overview.nodes.map((node) => [node.url, node]));
  assert.equal(overview.coverage.graphAvailable, true);
  assert.equal(overview.summary.brokenTargets, 1);
  assert.equal(byUrl.get(deep).depth, 3);
  assert.equal(byUrl.get(entry).firstDiscovery.source, 'entry');
  assert.equal(byUrl.get(deep).firstDiscovery.parent, topic);
  assert([guide,catalog].includes(byUrl.get(topic).firstDiscovery.parent));
  const isolated = await architecture(saved, { depth:'3' });
  assert.equal(isolated.nodes[0].firstDiscovery.outsideWindow, true);
  assert.equal(isolated.nodes[0].firstDiscovery.parent, null);
  assert.equal(byUrl.get(deep).linkDistance, 3);
  assert.equal(byUrl.get(deep).crawlDepth, 3);
  assert.equal(byUrl.get(deep).reachability, 'reachable');
  assert.equal(byUrl.get(preview).indexability, 'noindex');
  assert.equal(byUrl.get(broken).finalStatus, 410);
  assert.equal(byUrl.get(broken).brokenInlinkCount, 1);
  assert.equal(byUrl.get(queued).finalStatus ?? null, null);
  assert.equal(byUrl.get(queued).brokenInlinkCount, 0);
  assert(Number.isFinite(byUrl.get(topic).linkScore));
  assert.deepEqual(await architecture(`/runs/${crawl.runId}`), overview, 'Saved and retained route projections match');
  assert.deepEqual((await architecture(saved, { issue: 'broken' })).nodes.map((node) => node.url), [broken]);
  assert.deepEqual((await architecture(saved, { indexability: 'noindex' })).nodes.map((node) => node.url), [preview]);
  assert.deepEqual((await architecture(saved, { depth: '3' })).nodes.map((node) => node.url), [deep]);
  assert.deepEqual((await architecture(saved, { linkDistance: '3' })).nodes.map((node) => node.url), [deep]);
  const focus = await architecture(saved, { focus: topic });
  const toTopic = focus.edges.filter((edge) => edge.targetUrl === topic);
  assert(toTopic.some((edge) => edge.sourceUrl === guide));
  assert(toTopic.some((edge) => edge.sourceUrl === catalog));
  assert(focus.edges.some((edge) => edge.sourceUrl === topic && edge.targetUrl === deep));
  assert.equal((await page.request.get(base + `/api${saved}/crawl?view=architecture&limit=400`)).status(), 400);

  await page.goto(base + saved + '#crawl-explorer');
  await page.getByRole('navigation', { name: 'Report sections' }).getByRole('link', { name: 'Architecture', exact: true }).click();
  await heading.waitFor();
  await graphNode(entry).waitFor();
  await main.getByRole('button', { name: 'Jump to URL table' }).press('Enter');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'architecture-urls-title');
  assert.equal(await layouts.getByRole('button', { name: 'Site overview' }).getAttribute('aria-pressed'), 'true');
  await switchView('Link distance');
  await main.getByRole('region', { name: 'Site overview' }).waitFor({ state: 'detached' });
  assert.equal(await layouts.getByLabel('Internal links').inputValue(), 'hierarchy');
  await inspector.getByText('Shortest observed link distance', { exact: true }).waitFor();
  await inspector.getByText('Crawl scheduling depth', { exact: true }).waitFor();
  const zoom = zoomControls.getByLabel('Map zoom');
  if (await page.evaluate(() => document.fullscreenEnabled)) {
    await main.getByRole('button', { name: 'Full screen', exact: true }).press('Enter');
    await page.waitForFunction(() => document.fullscreenElement?.classList.contains('architecture-explorer'));
    await main.getByRole('button', { name: 'Exit full screen', exact: true }).press('Enter');
    await page.waitForFunction(() => !document.fullscreenElement);
    await graphNode(entry).waitFor();
  }
  const initialZoom = await zoom.textContent();
  await zoomControls.getByRole('button', { name: 'Zoom in', exact: true }).press('Enter');
  assert.notEqual(await zoom.textContent(), initialZoom);
  await zoomControls.getByRole('button', { name: 'Fit map to view', exact: true }).click();
  await accessibility();
  assert.doesNotMatch(await inspector.textContent(), /\bfalse\b|\[object /);
  await capture('desktop-depth');
  const coloring = main.getByRole('combobox', { name: 'Color map by' });
  const positions = () => nodes.evaluateAll(items => items.map(b => [b.dataset.architectureUrl, b.style.left, b.style.top, b.getAttribute('aria-pressed')]));
  const original = await positions();
  for (const metric of ['score', 'depth', 'http', 'index']) {
    await coloring.selectOption(metric);
    assert.deepEqual(await positions(), original);
  }
  await graphNode(preview).getByText('Non-indexable', { exact: true }).waitFor();
  await graphNode(queued).getByText('Unknown', { exact: true }).waitFor();
  await accessibility();
  await switchView('Sunburst');
  const radial = main.getByRole('region', { name: 'Sunburst', exact: true });
  const folders = radial.getByRole('group', { name: 'Directory sizes' });
  await folders.getByRole('button', { name: /architecture-shop.*Mixed/ }).waitFor();
  assert((await radial.locator('svg path title').allTextContents()).some(label => /architecture-shop.*Mixed/.test(label)));
  await capture('sunburst');
  await accessibility();
  await folders.getByRole('button', { name: /architecture-guides/ }).press('Enter');
  await radial.getByRole('button', { name: 'Browse matching URLs' }).click();
  assert.equal(await results.locator('tbody tr').count(), overview.nodes.filter(node => node.url.includes('/architecture-guides/')).length);
  for (const format of ['SVG', 'HTML']) {
    const download = page.waitForEvent('download');
    await main.getByRole('button', { name: 'Export ' + format, exact: true }).click();
    const file = await download;
    assert.equal(file.suggestedFilename(), 'site-architecture.' + format.toLowerCase());
    const source = await (await import('node:fs/promises')).readFile(await file.path(), 'utf8');
    assert(source.includes('Indexability') && source.includes('Non-indexable') && source.includes('Mixed'));
    assert(source.includes('architecture-guides') && source.includes('<svg'));
    assert(source.includes('Vazirmatn') && source.includes('data:font/woff2;base64,'));
    if (format === 'HTML') {
      const offline = await context.newPage();
      await offline.setViewportSize({ width: 360, height: 740 });
      await offline.setContent(source);
      const map = offline.getByRole('region', { name: 'Architecture map' });
      const fits = () => offline.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
      assert(await fits());
      assert(await map.evaluate(view => view.scrollWidth === view.clientWidth));
      await offline.locator('summary').click();
      const inventory = await offline.locator('details').innerText();
      assert(inventory.includes(guide) && inventory.includes(topic) && inventory.includes(' → '), inventory);
      assert(!inventory.includes(catalog));
      assert(await fits());
      await offline.locator('summary').click();
      await offline.getByText('Zoom in').click();
      assert(await fits());
      assert(await map.evaluate(view => view.scrollWidth > view.clientWidth));
      await offline.getByText('Fit map').click();
      assert(await map.evaluate(view => view.scrollWidth === view.clientWidth));
      await offline.locator('path').first().focus();
      assert.equal(await offline.locator('output').textContent(), await offline.locator('path title').first().textContent());
      await offline.close();
    }
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await coloring.selectOption('status');
  await folders.getByRole('button', { name: /Pages here/ }).tap();
  await radial.locator('svg circle').waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await capture('sunburst-leaf');
  const leafDownload = page.waitForEvent('download');
  await main.getByRole('button', { name: 'Export SVG', exact: true }).tap();
  const leafFile = await leafDownload;
  assert((await (await import('node:fs/promises')).readFile(await leafFile.path(), 'utf8')).includes('<circle'));
  await page.setViewportSize({ width: 1440, height: 1000 });
  await radial.getByRole('button', { name: 'Reset' }).click();
  assert(await results.locator('tbody tr').count() > 3);
  await switchView('Radial crawl');
  const branches = main.getByRole('group', { name:'Discovery branches' });
  await branches.getByRole('button').first().press('Enter');
  const scope = main.getByRole('region', { name:'Radial crawl', exact:true });
  await scope.getByRole('button', { name:'Browse matching URLs' }).click();
  const displayed = await results.locator('tbody tr').count();
  assert(displayed > 0);
  assert((await scope.innerText()).includes(displayed + ' URLs in scope.'));
  await scope.getByRole('button', { name:'Reset', exact:true }).click();
  assert.equal(await results.locator('tbody tr').count(), overview.nodes.length);
  for (const view of ['Crawl tree', 'Directory tree', 'Directory map', 'Force diagram', 'Link distance']) {
    await Promise.all([page.waitForResponse((response) => response.url().includes('view=architecture')),
      switchView(view)]);
    await graphNode(entry).waitFor();
    await page.waitForFunction(() => !document.querySelector('.architecture-workspace[aria-busy]'));
    if (view === 'Directory map') {
      const selector = main.getByRole('combobox', { name: 'Virtual folder' });
      const expected = overview.nodes.filter(node => node.url.includes('/architecture-guides/'));
      await selector.selectOption('folder:' + origin + '/architecture-guides/');
      assert.equal(await nodes.count(), expected.length);
      await main.getByRole('status').filter({ hasText: 'URLs on map: ' + expected.length + ' · Window' }).waitFor();
      assert.equal(await results.locator('tbody tr').count(), expected.length);
      await graphNode(topic).press('Enter');
      await inspector.getByText(topic, { exact: true }).first().waitFor();
      await accessibility();
      for (const format of ['SVG', 'HTML']) {
        const download = page.waitForEvent('download');
        await main.getByRole('button', { name: 'Export ' + format, exact: true }).click();
        const file = await download;
        const text = await (await import('node:fs/promises')).readFile(await file.path(), 'utf8');
        assert(text.includes('contains virtual folder') && text.includes('contains URL ' + topic));
        assert(!text.includes('architecture-shop') && !text.includes('Links within this view'));
        if (format === 'HTML') assert(text.includes('Folder containment'));
      }
      await main.getByRole('button', { name: 'Reset', exact: true }).press('Enter');
      assert.equal(await nodes.count(), overview.nodes.length);
    }
    if (view === 'Crawl tree') {
      const requests = [];
      const record = request => requests.push(request.url());
      page.on('request', record);
      await inspector.getByRole('button', { name:'Start here' }).press('Enter');
      await inspector.getByText('Exploratory path', { exact:true }).waitFor();
      await inspector.getByRole('button', { name:'Reset to recorded tree' }).press('Enter');
      await inspector.getByText('First discovery', { exact:true }).waitFor();
      page.off('request', record);
      assert.deepEqual(requests, []);
    }
    const rects = await main.locator('.architecture-map-node').evaluateAll((buttons) =>
      buttons.map((b) => b.style.left + '/' + b.style.top));
    assert(rects.length && rects.length === new Set(rects).size);
  }

  const depths = main.getByRole('group', { name: 'URLs by link distance', exact: true });
  const threeClicks = depths.getByRole('button', { name: '1 URL 3 clicks', exact: true });
  await threeClicks.press('Enter');
  await graphNode(entry).waitFor({ state: 'hidden' });
  await graphNode(deep).waitFor();
  assert.equal(await threeClicks.getAttribute('aria-pressed'), 'true');
  assert(await threeClicks.evaluate(node => document.activeElement === node), 'The current depth retains keyboard focus');
  await threeClicks.press('Enter');
  await graphNode(entry).waitFor();
  assert.equal(await threeClicks.getAttribute('aria-pressed'), 'false');
  await main.getByText('Filters', { exact: true }).click();
  await main.getByLabel('URL folder', { exact: true }).selectOption('/architecture-guides');
  await main.getByRole('combobox', { name: 'Link distance', exact: true }).selectOption('3');
  await page.waitForFunction(() => document.querySelectorAll('.architecture-map-viewport [data-architecture-url]').length === 1);
  await graphNode(deep).waitFor();
  await page.reload();
  await graphNode(deep).waitFor();
  assert.equal(await nodes.count(), 1);
  assert.equal(await main.getByLabel('URL folder', { exact: true }).inputValue(), '/architecture-guides');
  assert.equal(await main.getByRole('combobox', { name: 'Link distance', exact: true }).inputValue(), '3');
  await main.getByRole('button', { name: 'Clear filters', exact: true }).click();
  await graphNode(entry).waitFor();
  await main.getByText('Filters', { exact: true }).click();

  // Inspect the same input turn, before the debounce timer can fire.
  assert(await search.evaluate(async input => {
    input.value = 'Topic guide';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await Promise.resolve();
    const buttons = document.querySelectorAll('.architecture-readout .architecture-actions button');
    return buttons.length === 2 && [...buttons].every(button => button.disabled);
  }), 'Export must wait for the typed filter');
  await page.waitForFunction(() => document.querySelectorAll('.architecture-map-viewport [data-architecture-url]').length === 1);
  await graphNode(topic).waitFor();
  assert(await main.getByRole('button', { name: 'Export HTML', exact: true }).isEnabled());
  assert.equal(await nodes.count(), 1);
  await graphNode(topic).press('Enter');
  await inspector.getByRole('button', { name: 'Explore this URL’s links', exact: true }).click();
  await graphNode(guide).waitFor();
  assert.equal(await layouts.getByLabel('Internal links').inputValue(), 'network');
  await graph.getByText('Links to the selected URL', { exact: true }).waitFor();
  await graph.getByText('Links in both directions', { exact: true }).waitFor();
  await graph.getByText('Links from the selected URL', { exact: true }).waitFor();
  await graphNode(topic).focus();
  await graphNode(topic).press('ArrowRight');
  assert.notEqual(await page.evaluate(() => document.activeElement?.dataset.architectureUrl), topic);
  await graphNode(topic).press('Enter');
  const topicHash = '#site-architecture?' + new URLSearchParams({ url: topic });
  await search.evaluate((input, hash) => {
    input.value = 'Guide';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    location.hash = hash;
  }, topicHash);
  const openDetail = inspector.getByRole('link', { name: 'Open URL details', exact: true });
  await openDetail.and(page.locator('a[href*="from=site-architecture%3F"]')).waitFor();
  await page.waitForTimeout(350); // Give the interrupted search its original debounce window.
  assert.equal(await layouts.getByLabel('Internal links').inputValue(), 'network');
  await openDetail.click();
  await page.waitForURL(/#crawl-url=/);
  await main.getByRole('heading', { name: topic, exact: true }).waitFor();
  await main.getByRole('link', { name: /Back to (Site )?Architecture/i }).click();
  // The map stays visible behind the inspector until the hash change restores focus.
  await openDetail.and(page.locator(':focus')).waitFor();
  assert(page.url().endsWith(topicHash));
  assert(await openDetail.evaluate((link) => document.activeElement === link), 'Back restores focus to the URL details link');
  await heading.waitFor();
  await graphNode(topic).waitFor();
  await capture('desktop-network');

  await page.goto(base + saved + '#site-architecture');
  await graphNode(entry).waitFor();
  await page.goto(base + saved + '#site-architecture?issue=broken');
  await onlyGraphNode(broken).waitFor();
  await page.goBack();
  await graphNode(entry).waitFor();
  await page.goto(base + saved + '#site-architecture?issue=broken');
  await onlyGraphNode(broken).waitFor();
  assert.equal(await nodes.count(), 1);
  await graphNode(broken).press('Enter');
  await fact('HTTP status', 'HTTP 410').waitFor();
  await inspector.getByRole('link', { name: 'Review broken-link fixes', exact: true }).click();
  await page.waitForURL(/#fix-links-broken-internal$/);
  assert.equal(await requestCount(), capturedRequests, 'Browsing a recorded graph never contacts the audited site');

  const limited = await start({ url: guide, crawl: true, maxPages: 1, discoverSitemaps: false, categories: ['links'], save: true });
  const limitedRecord = `/audits/${limited.auditId}`;
  const limitedGraph = await architecture(limitedRecord, { issue: 'broken' });
  const [unfetchedTarget] = limitedGraph.nodes;
  assert.equal(limitedGraph.summary.brokenTargets, 1);
  assert.equal(unfetchedTarget.url, broken);
  assert.equal(unfetchedTarget.brokenLinkStatus, 410);
  assert.equal(unfetchedTarget.status ?? null, null);
  assert.notEqual(unfetchedTarget.measurement, 'measured');
  const limitedFocus = await architecture(limitedRecord, { focus: broken });
  assert(limitedFocus.edges.some((edge) => edge.sourceUrl === guide && edge.targetUrl === broken && edge.broken
    && edge.brokenLinkStatus === 410));
  assert.deepEqual(await architecture(`/runs/${limited.runId}`, { issue: 'broken' }), limitedGraph);
  await page.goto(base + limitedRecord + '#fix-links-broken-internal');
  await main.getByRole('link', { name: 'View in Site Architecture', exact: true }).click();
  await graphNode(broken).waitFor();
  await fact('Recorded link check', 'HTTP 410').waitFor();
  await fact('HTTP status', 'Unavailable').waitFor();
  await fact('Evidence', 'Not fetched').waitFor();

  const linked = await start({ url: entry, crawl: true, maxPages: 20, discoverSitemaps: false, categories: ['links'], save: true });
  const linkedRecord = `/audits/${linked.auditId}`;
  const linkedReport = await json('/api' + linkedRecord);
  const sparse = linkedReport.result.categoryResults.flatMap((category) => category.results)
    .find((finding) => (finding.ruleId ?? finding.id) === 'links-orphan-pages');
  assert.equal(sparse.status, 'pass');
  assert.equal(sparse.affectedPages, 0);
  assert.equal(sparse.warningPages, 0);
  assert.equal(sparse.scoringRole, 'measured');
  assert.equal(sparse.score, 100, 'One observed inbound link establishes that this URL is not orphaned');
  const sparsePage = catalog;
  assert.equal(sparse.samplePages.find(row => row.pageUrl === sparsePage)?.status, 'pass');
  assert.equal((await architecture(linkedRecord)).nodes.find(node => node.url === sparsePage).inlinkCount, 1);
  await page.goto(base + linkedRecord + '#finding-links-orphan-pages');
  await main.getByRole('link', { name: 'Inspect URL ' + sparsePage, exact: true }).click();
  await main.getByRole('link', { name: 'View in Site Architecture', exact: true }).click();
  await page.waitForURL((address) => new URLSearchParams(address.hash.split('?')[1]).get('url') === sparsePage);
  await graphNode(sparsePage).waitFor();

  const temporary = await start({ urlList: [entry, guide, orphan].join('\n'), categories: ['core'], save: false });
  const transient = `/runs/${temporary.runId}`;
  const candidates = await architecture(transient, { issue: 'orphan' });
  assert(candidates.nodes.some((node) => node.url === orphan && node.orphanCandidate
    && node.linkDistance == null && node.reachability === 'orphan-candidate'));
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(base + transient + '#site-architecture');
  await main.getByRole('button', { name: /^Orphan candidates/ }).click();
  await results.getByRole('button', { name: orphan, exact: true }).waitFor();
  await accessibility();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1));
  await graph.scrollIntoViewIfNeeded();
  await capture('mobile-candidates');

  const variants = await start({ urlList: [guide + '?q=private-a', guide + '?q=private-b'].join('\n'), categories: ['core'], save: false });
  await page.goto(base + '/runs/' + variants.runId + '#site-architecture');
  await switchView('Directory map');
  await graph.getByText('architecture-guides/', { exact: true }).click();
  assert.deepEqual(await results.locator('tbody button').allTextContents(), ['#1 · ' + guide, '#2 · ' + guide]);
  const download = page.waitForEvent('download');
  await main.getByRole('button', { name: 'Export HTML', exact: true }).click();
  const content = await (await import('node:fs/promises')).readFile(await (await download).path(), 'utf8');
  assert(content.includes('contains URL #1 · ' + guide) && content.includes('contains URL #2 · ' + guide));
  assert(!content.includes('private-'));
  await switchView('Directory tree');
  await graph.locator('.architecture-folder').first().waitFor({ state: 'detached' });
  assert.deepEqual(await results.locator('tbody button').filter({ hasText: guide }).allTextContents(), ['#1 · ' + guide, '#2 · ' + guide]);

  const bounded = await start({ url: entry, crawl: true, maxPages: 12, maxDepth: 0, categories: ['links'], save: true });
  const boundedPath = `/audits/${bounded.auditId}`;
  const boundedGraph = await architecture(boundedPath);
  const beyondLimit = boundedGraph.nodes.find((node) => node.url === guide);
  assert.equal(beyondLimit.measurement, 'depth-limit');
  assert.equal(beyondLimit.linkDistance, 1, 'An observed path can lead to a URL beyond the crawl depth limit');
  assert.equal(beyondLimit.crawlDepth, null, 'The URL was never scheduled');
  await page.goto(base + boundedPath + '#site-architecture?' + new URLSearchParams({ url: guide }));
  await inspector.getByText('Beyond the crawl depth limit', { exact: true }).waitFor();

  const seed = fileURLToPath(new URL('./seed-architecture.py', import.meta.url));
  const scale = JSON.parse(execFileSync(python ?? 'python3', [seed, database, origin], { encoding: 'utf8' }));
  const legacy = `/audits/${scale.legacyId}`;
  const legacyGraph = await architecture(legacy, { focus: scale.entry });
  assert.equal(legacyGraph.coverage.graphAvailable, false);
  assert.deepEqual(legacyGraph.edges, []);
  await page.goto(base + legacy + '#site-architecture?' + new URLSearchParams({ url: scale.entry }));
  await main.getByRole('status').filter({ hasText: /^Showing the selected URL\. Link evidence is unavailable\.$/ }).waitFor();
  assert.equal(await layouts.locator('option[value="network"]').isDisabled(), true);

  assert(await coloring.locator('option[value=score]').evaluate(option => option.disabled));
  const archive = `/audits/${scale.auditId}`;
  const large = await architecture(archive, { focus: scale.entry });
  assert.equal(large.summary.urls, scale.count);
  assert.equal(large.focused.outgoing, scale.fanout);
  assert(large.nodes.length <= 80 && large.edges.length < 400);
  assert.equal((await architecture(archive, { q: 'Scale final marker' })).nodes[0].url, scale.last);
  await page.goto(base + archive + '#site-architecture');
  await results.locator('tbody button').nth(35).click();
  assert(await graph.locator('[aria-pressed=true]').evaluate(button => {
    const rect = button.getBoundingClientRect();
    const view = button.closest('.architecture-map-viewport').getBoundingClientRect();
    return rect.left >= view.left && rect.right <= view.right && rect.top >= view.top && rect.bottom <= view.bottom;
  }), 'Selecting a table row reveals its map node');
  await main.getByRole('button', { name: 'Next URLs', exact: true }).click();
  await main.getByRole('button', { name: 'Previous URLs', exact: true }).and(page.locator(':enabled')).waitFor();
  await switchView('Directory tree');
  await main.getByRole('region', { name: 'Site overview' }).waitFor({ state: 'detached' });
  await main.getByRole('button', { name: 'Site overview', exact: true }).press('Enter');
  const sections = main.getByRole('region', { name: 'Site overview', exact: true });
  await sections.getByText('10,000 URLs in crawl · 10,000 in groups · 36 on map').waitFor();
  const cluster = sections.getByRole('button', { name: /scale-3/ });
  await cluster.and(page.locator('[aria-disabled="false"]')).press('Enter');
  const members = results.locator('tbody button[data-architecture-url]');
  await main.getByRole('status').filter({ hasText: /1,250 matching URLs/ }).waitFor();
  assert.equal(await members.count(), 36);
  assert(await members.evaluateAll(rows => rows.every(b => b.dataset.architectureUrl.includes('/scale-3/'))));
  await inspector.getByRole('link', { name: 'Open URL details' }).press('Enter');
  await main.getByRole('link', { name: /Back to (Site )?Architecture/i }).click();
  await cluster.and(page.locator('[aria-pressed=true]')).waitFor();
  await search.fill('/scale-7/');
  await sections.getByText('10,000 URLs in crawl · 1,250 in groups · 36 on map').waitFor();
  assert.equal(await sections.getByRole('button').count(), 1);
  await switchView('Recorded crawl depth');
  await search.fill('Scale final marker');
  await graphNode(scale.last).waitFor();
  assert.equal(await nodes.count(), 1);
  const filteredPositions = await positions();
  await coloring.selectOption('score');
  assert.deepEqual(await positions(), filteredPositions);
  await graphNode(scale.last).press('Enter');
  await fact('Crawl scheduling depth', '9').waitFor();
  await fact('Shortest observed link distance', 'Unavailable').waitFor();
  await inspector.getByText('This URL has a recorded crawl scheduling depth of four or more.', { exact: false }).waitFor();
  await inspector.getByRole('button', { name: 'Explore this URL’s links', exact: true }).click();
  await graphNode(scale.entry).waitFor();
  assert(await nodes.count() <= 80);
  assert.deepEqual(errors, [], 'No application errors during the architecture workflow');
  console.log('Playwright verified saved and temporary architecture, directional links, coverage gaps, URL/issue navigation, accessibility and 10,000-URL browsing.');
} finally {
  await browser.close();
}
