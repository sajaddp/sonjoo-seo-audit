import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
const fixtureOrigin = process.env.TARGET_URL;
assert(base && fixtureOrigin, 'Start an isolated dashboard and its fixture site first');
const fixture = (path = '') => new URL('/page-inventory' + path, fixtureOrigin).href;
const alpha = fixture('/alpha');
const zulu = fixture('/zulu');
const missing = fixture('/missing-metadata');
const redirected = fixture('/redirect');
const queued = fixture('/queued-00');
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });

try {
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1360, height: 900 } });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const main = page.locator('main');
  const table = main.getByRole('region', { name: 'Crawl URL inventory' });
  const resize = table.getByRole('separator', { name: 'Resize URL', exact: true });
  const search = main.getByRole('searchbox', { name: 'Search pages' });
  const filters = main.getByRole('button', { name: 'Filter URLs', exact: true });
  const apply = main.getByRole('button', { name: 'Apply filters', exact: true });
  const columns = main.getByRole('button', { name: 'Columns', exact: true });
  const columnSettings = main.getByRole('region', { name: 'Columns', exact: true });
  const pageNumber = main.getByRole('spinbutton', { name: 'Page', exact: true });
  const pageSize = main.getByRole('combobox', { name: 'Rows per page', exact: true });
  const resultStatus = main.locator('#crawl-notice');
  const row = (url) => table.getByRole('row').filter({ has: page.getByRole('link', { name: url, exact: true }) });
  const matchResult = async (pattern) => {
    try { await resultStatus.filter({ hasText: pattern }).waitFor(); }
    catch (error) { throw new Error(`Expected inventory status ${pattern}, received ${await resultStatus.textContent()}.`, { cause: error }); }
  };
  const checkAccessibility = async (where) => {
    const violations = await page.evaluate(async () => (await axe.run('#crawl-list-view', {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] },
    })).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })));
    assert.deepEqual(violations, [], `No detected WCAG A/AA violations in ${where}`);
  };

  await page.goto(base);
  await main.getByRole('heading', { name: 'Audit overview', exact: true }).waitFor();
  const start = await page.request.post(base + '/api/runs', {
    data: { url: fixture(), crawl: true, maxPages: 12, categories: ['core'], config: { crawler: { record_text: true } }, save: true },
  });
  assert.equal(start.status(), 202, await start.text());
  const { runId } = await start.json();
  let auditId;
  for (let attempt = 0; attempt < 160; attempt++) {
    const state = await page.request.get(base + '/api/runs/' + runId);
    assert(state.ok(), await state.text());
    const data = await state.json();
    if (data.status === 'complete') {
      auditId = data.auditId;
      break;
    }
    assert.equal(data.status, 'running', JSON.stringify(data));
    await new Promise((resolve) => setTimeout(resolve, 125));
  }
  assert(auditId, 'The fixture crawl completed and was saved');
  const auditPath = '/audits/' + encodeURIComponent(auditId);
  const endpoint = base + '/api' + auditPath + '/crawl';
  const navigate = async () => {
    const url = base + auditPath + '#crawl-explorer';
    if (page.url() === url) await page.reload();
    else await page.goto(url);
    await table.waitFor();
  };
  // Setup loads model names only. Keys never enter the saved model selection.
  const setupCalls = [];
  const session = { provider: 'gemini', models: ['gemini-example', 'gemini-other'], connectionId: 'session' };
  await page.route('**/api/measurements', route => {
    const body = route.request().postDataJSON();
    setupCalls.push(body);
    const result = body.action === 'prompt-connect' ? session
      : body.action === 'prompt-select' ? { ...session, model: body.model, ratePerMillion: body.ratePerMillion } : null;
    return route.fulfill({ contentType: 'application/json', body: JSON.stringify(result) });
  });
  await page.goto(base + '/settings#ai');
  const ai = main.locator('#ai');
  await ai.getByText('Not connected').waitFor();
  await ai.getByText(/Use Ask AI in a report/).waitFor();
  const contentHelp = ai.getByText(/How long do customers have to return an order/);
  assert(await contentHelp.isHidden());
  await ai.getByText('AI content review', { exact: true }).press('Enter');
  await contentHelp.waitFor();
  const apiKey = ai.getByLabel('API key', { exact: true });
  assert(await apiKey.isHidden());
  await ai.getByLabel('Provider').selectOption('lmstudio');
  assert(await apiKey.isHidden());
  assert(await ai.getByText(/start the local server in Developer on port 1234/).isVisible());
  await ai.getByLabel('Provider').selectOption('gemini');
  await apiKey.fill('fixture-api-key');
  await ai.getByRole('button', { name: 'Connect', exact: true }).click();
  await ai.getByRole('combobox', { name: 'Model', exact: true }).selectOption('gemini-example');
  assert.equal(await apiKey.inputValue(), '');
  await ai.getByLabel('USD per million tokens').fill('5');
  await ai.getByText('Use this model').click();
  await ai.getByText(/Ready for review/).waitFor();
  assert.equal(await ai.getByRole('link', { name: 'Browse reports' }).getAttribute('href'), '/history');
  assert(!await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]).includes('fixture-api-key')));
  await ai.getByText('Disconnect', { exact: true }).click();
  await ai.getByText('Not connected').waitFor();
  assert.deepEqual(setupCalls, [
    { action: 'prompt-status' },
    { action: 'prompt-connect', provider: 'gemini', apiKey: 'fixture-api-key' },
    { action: 'prompt-select', connectionId: 'session', model: 'gemini-example', ratePerMillion: 5 },
    { action: 'prompt-disconnect' },
  ]);
  await page.unroute('**/api/measurements');

  // Check real loopback registration and denial without navigating to OpenAI.
  await ai.getByLabel('Provider').selectOption('chatgpt');
  assert(await apiKey.isHidden());
  await ai.getByText('Continue with ChatGPT', { exact: true }).waitFor();
  await contentHelp.waitFor();
  const method = ai.getByRole('combobox', { name: 'Connection method' });
  await method.selectOption('token');
  const accessToken = ai.getByLabel('ChatGPT access token', { exact: true });
  assert.equal(await accessToken.getAttribute('type'), 'password');
  await accessToken.fill('invalid-token');
  await ai.getByRole('button', { name: 'Connect', exact: true }).click();
  await ai.getByText(/Enter a valid ChatGPT plan access token/).waitFor();
  assert.equal(await accessToken.inputValue(), '');
  await method.selectOption('api');
  assert(await apiKey.isVisible());
  await apiKey.fill('api-secret');
  await method.selectOption('token');
  assert.equal(await accessToken.inputValue(), '');
  const planCalls = [];
  await page.route('**/api/measurements', route => {
    const body = route.request().postDataJSON();
    planCalls.push(body);
    return route.fulfill({ json: {
      provider: 'chatgpt', connectionId: 'token-session', models: ['text-model'],
      model: body.model, chatgpt: { index: null, labels: {} },
    } });
  });
  await accessToken.fill('fixture-token');
  await ai.getByRole('button', { name: 'Connect', exact: true }).click();
  await ai.getByText('Use this model').waitFor();
  assert(await ai.getByLabel('USD per million tokens').isHidden());
  await ai.getByText('Use this model').click();
  await ai.getByText(/Ready for review.*ChatGPT access token/).waitFor();
  assert.deepEqual(planCalls[0], { action: 'prompt-connect', provider: 'chatgpt', accessToken: 'fixture-token' });
  assert(!JSON.stringify(planCalls[1]).includes('fixture-token'));
  assert(!await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]).includes('fixture-token')));
  await page.unroute('**/api/measurements');
  const begin = await page.request.post(base + '/api/measurements', {
    data: { action: 'prompt-connect', provider: 'chatgpt' },
  });
  const auth = new URL((await begin.json()).authorizationUrl);
  assert.equal(auth.origin, 'https://auth.openai.com');
  assert.equal(auth.searchParams.get('code_challenge_method'), 'S256');
  const callback = new URL(auth.searchParams.get('redirect_uri'));
  assert.equal(callback.origin, new URL(base).origin);
  callback.searchParams.set('state', auth.searchParams.get('state'));
  callback.searchParams.set('error', 'access_denied');
  await page.goto(callback.href);
  await ai.getByText(/ChatGPT sign-in failed/).waitFor();
  assert(!page.url().includes('state='));

  await navigate();
  await matchResult('Showing 1–25 of 68 URLs');
  // Filtered samples are local until an explicit, per-batch submission.
  const review = main.locator('#ai-content-review');
  const sent = [];
  await page.route('**/api/measurements', async route => {
    const body = route.request().postDataJSON();
    if (body.action === 'prompt-status') return route.fulfill({ contentType: 'application/json', body: 'null' });
    sent.push(body);
    await route.fulfill({ json: { plan: body.plan, presetVersion: 1, reservedTokens: 2000, reservedCents: 2,
      results: [{ ...body.pages[0], outputTruncated: sent.length === 2, observations: sent.length === 2
        ? [{ id: 1, state: 'unassessed' }] : [{ id: 1, answer: '<img src=x onerror=alert(1)>', state: 'review' }] }] } });
  });
  await review.locator('summary').first().click();
  const enabled = review.getByLabel('Enable AI review');
  const submit = review.getByText('Review selected pages');
  assert(await submit.isHidden());
  await enabled.check();
  await review.getByText('Preview filtered pages').click();
  await review.locator('input[type=checkbox]:enabled').nth(1).check();
  await review.getByText('Manual model setup').click();
  await review.getByLabel('Provider').selectOption('lmstudio');
  await review.getByLabel('Model', { exact: true }).fill('local/model');
  // Hold the request in the browser until cancellation. No model server is needed.
  const pending = Promise.withResolvers();
  await page.route('**/api/measurements', async route => {
    await pending.promise;
    await route.abort();
  }, { times: 1 });
  try {
    await Promise.all([page.waitForRequest('**/api/measurements'), submit.click()]);
    await review.getByRole('button', { name: 'Cancel', exact: true }).click();
    await review.getByText('Review cancelled.', { exact: true }).waitFor();
    assert.equal(await review.locator('.prompt-samples input:checked').count(), 1);
    assert(await submit.isEnabled());
  } finally {
    pending.resolve();
  }
  await review.getByLabel('Provider').selectOption('openai');
  await review.getByLabel('Model', { exact: true }).fill('example');
  await review.getByLabel('USD per million tokens').fill('12');
  await review.getByText('Questions · preset v1').click();
  await review.getByLabel('Search intent').fill('What does the visitor need?');
  const consent = review.getByLabel('I authorize');
  assert(await submit.isDisabled());
  await consent.check();
  await review.getByText('Request and token limits').click();
  await review.getByLabel('Token budget').fill('26000');
  assert(!await consent.isChecked());
  assert.equal(sent.length, 0);
  await consent.check();
  await submit.click();
  await review.getByText('Needs human review').waitFor();
  assert.equal(sent.length, 1);
  assert.equal(sent[0].plan.questions[0], 'What does the visitor need?');
  assert.equal(sent[0].pages.length, 1);
  assert.equal(sent[0].pages[0].source, 'body');
  assert.equal(sent[0].consent, 'openai/example');
  assert.equal(await review.locator('img').count(), 0);
  assert(await review.getByText('<img src=x onerror=alert(1)>').isVisible());
  assert(!await consent.isChecked());
  await consent.check();
  await submit.click();
  await review.getByText('Unassessed', { exact: false }).waitFor();
  await review.getByText(/Model output was cut off/).waitFor();
  assert.match(await review.getByRole('status').innerText(), /could not be assessed/);
  assert(!await consent.isChecked());
  await enabled.uncheck();
  assert.equal(await review.getByText(/Model output was cut off/).count(), 0);
  assert(await submit.isHidden());
  assert.equal(sent.length, 2);
  await review.locator('summary').first().click();
  await page.unroute('**/api/measurements');

  // A connected model preloads samples locally and still needs fresh consent.
  await page.route('**/api/measurements', route => {
    const body = route.request().postDataJSON();
    if (body.action === 'prompt-status') return route.fulfill({ json: {
      provider: 'gemini', model: 'gemini-example', connectionId: 'session', ratePerMillion: 5,
    } });
    sent.push(body);
    return route.fulfill({ json: { plan: body.plan, reservedTokens: 2000, reservedCents: 2, presetVersion: 1,
      results: body.pages.map(({ url, source }) => ({ url, source, observations: [] })) } });
  });
  const previews = url => url.pathname === new URL(endpoint).pathname && url.searchParams.has('promptSource');
  await page.route(previews, route => {
    const params = new URL(route.request().url()).searchParams;
    const offset = Number(params.get('offset'));
    return route.fulfill({ json: { total: 20, rows: Array.from({ length: 10 }, (_, i) => ({
      url: fixture('/sample-' + (offset + i)), source: params.get('promptSource'),
      text: 'Sample ' + (offset + i), limited: false,
    })) } });
  });
  const sample = i => review.getByRole('checkbox', { name: fixture('/sample-' + i), exact: true });
  const selected = n => review.getByText('Selected pages: ' + n, { exact: true }).waitFor();
  const turn = async forward => {
    await review.getByRole('button', { name: forward ? 'Next' : 'Previous', exact: true }).click();
    await sample(forward ? 10 : 0).waitFor();
  };
  await review.locator('summary').first().click();
  await enabled.check();
  await review.getByText('Gemini / gemini-example', { exact: true }).waitFor();
  assert(await consent.isDisabled());
  assert(await review.getByLabel('USD per million tokens').isHidden());
  await sample(0).check();
  await sample(1).check();
  await turn(true);
  await sample(10).check();
  await selected(3);
  await turn(false);
  assert(await sample(0).isChecked() && await sample(1).isChecked());
  await consent.check();
  await sample(0).uncheck();
  await selected(2);
  assert(!await consent.isChecked());
  await consent.check();
  for (const order of ['descending', 'ascending']) {
    await table.getByRole('button', { name: 'Sort by URL', exact: true }).click();
    await table.locator(`th[data-column="url"][aria-sort="${order}"]`).waitFor();
    await selected(2);
    await review.locator('input[required][type=checkbox]:enabled').waitFor();
    assert(await sample(1).isChecked());
    assert(!await consent.isChecked());
  }
  const limit = review.getByLabel('Request limit', { exact: true });
  await limit.fill('1');
  assert(await review.getByText(/Request limit: 1/).isVisible());
  assert(await consent.isDisabled() && await submit.isDisabled());
  await limit.fill('3');
  assert(await submit.isDisabled());
  assert.equal(sent.length, 2);
  await consent.check();
  await submit.click();
  await review.getByText('Review complete.', { exact: true }).waitFor();
  assert.equal(sent[2].connectionId, 'session');
  assert.equal(sent[2].consent, 'gemini/gemini-example');
  assert.equal(sent[2].plan.ratePerMillion, 5);
  assert(!('apiKey' in sent[2]));
  const reviewUrls = [fixture('/sample-1'), fixture('/sample-10')];
  assert.deepEqual(sent[2].pages.map(row => row.url), reviewUrls);
  // Exercise the real preflight with the mock connection ID. No provider is connected.
  for (const [options, reason] of [[{ requestLimit: 1 }, /request limit/],
    [{ tokenLimit: 1 }, /Token budget exceeded/], [{ costCents: 1, ratePerMillion: 100000 }, /Cost budget exceeded/]]) {
    const rejected = await page.request.post(base + '/api/measurements', {
      data: { ...sent[2], plan: { ...sent[2].plan, ...options } },
    });
    assert.equal(rejected.status(), 400);
    assert.match((await rejected.json()).error.message, reason);
  }
  await turn(true);
  assert(await sample(10).isChecked());
  await turn(false);
  await review.getByText('Clear selection').click();
  await selected(0);
  assert(!await sample(1).isChecked());
  const download = page.waitForEvent('download');
  await review.getByText('Download review JSON').click();
  const json = JSON.parse(await readFile(await (await download).path(), 'utf8'));
  assert.deepEqual(json.results.map(row => row.url), reviewUrls);
  await limit.fill('10');
  for (let i = 0; i < 10; i++) await sample(i).check();
  await turn(true);
  await sample(10).click();
  assert(!await sample(10).isChecked());
  await selected(10);
  await consent.check();
  await review.getByLabel('Input source').selectOption('extract');
  await selected(0);
  assert(!await consent.isChecked());
  await review.getByLabel('Extraction name').fill('title');
  await review.getByText('Preview filtered pages').click();
  await sample(0).check();
  await consent.check();
  await review.getByLabel('Extraction name').fill('summary');
  await selected(0);
  assert(!await consent.isChecked());
  await review.getByText('Preview filtered pages').click();
  await sample(0).check();
  await consent.check();
  await search.fill('inventory-no-matching-page-fixture');
  await matchResult('0 URLs');
  await selected(0);
  assert(!await consent.isChecked());
  assert(await review.getByText('Download review JSON').isVisible());
  await search.fill('');
  await matchResult('Showing 1–25 of 68 URLs');
  // Plan usage still needs external consent, but no API pricing.
  await page.route('**/api/measurements', route => route.fulfill({ json: {
    provider: 'chatgpt', model: 'test-model', connectionId: 'plan-session', chatgpt: { index: 0 },
  } }), { times: 1 });
  await review.getByText('Refresh connection').click();
  await review.getByText('ChatGPT account 1 / test-model', { exact: true }).waitFor();
  await sample(0).check();
  assert(await review.getByLabel('Maximum cost (US cents)').isHidden());
  assert(await submit.isDisabled());
  await consent.check();
  await submit.click();
  await review.getByText('Review complete.').waitFor();
  assert.equal(sent.at(-1).consent, 'chatgpt/test-model');
  assert.equal(sent.at(-1).connectionId, 'plan-session');
  assert.equal(sent.at(-1).plan.ratePerMillion, 0);
  assert.equal(sent.at(-1).plan.costCents, 0);
  assert(!await consent.isChecked());
  await page.unroute(previews);
  await page.route('**/api/measurements', route => route.fulfill({
    status: 503, json: { error: { message: 'Connection unavailable.' } },
  }), { times: 1 });
  await review.getByText('Refresh connection').click();
  await review.getByText('Connection unavailable.').waitFor();
  await review.getByText('Manual model setup').click();
  assert.equal(await review.getByLabel('Provider').inputValue(), 'ollama');
  assert(await consent.isHidden());
  await review.getByLabel('Provider').selectOption('openai');
  assert(await review.getByLabel('USD per million tokens').isEditable());
  await review.getByLabel('Model', { exact: true }).fill('manual-example');
  await review.getByText('Manual model setup').click();
  assert(await review.getByText('OpenAI / manual-example', { exact: true }).isVisible());
  assert.equal(sent.length, 4);
  await enabled.uncheck();
  await review.locator('summary').first().click();
  await page.unroute('**/api/measurements');
  await main.getByText('Google data and local files', { exact: true }).click();
  const analytics = main.locator('summary', { hasText: 'Google Analytics 4' });
  await analytics.click();
  const ga = analytics.locator('..').locator('form');
  await page.route('**/api/measurements', route => route.fulfill({ json: { rows: null, total: null } }));
  await ga.getByLabel('GA4 property ID').fill('123');
  await ga.getByLabel('From', { exact: true }).fill('2026-01-01');
  await ga.getByLabel('Through', { exact: true }).fill('2026-01-31');
  await ga.getByText('Read organic landing pages').click();
  const organic = ga.getByRole('region', { name: 'Organic Search' });
  await organic.waitFor();
  assert.match(await ga.innerText(), /GA4 returned no organic landing pages for this period/);
  const firstLanding = await organic.locator('tbody tr').first().locator('td').allInnerTexts();
  assert.deepEqual(firstLanding.slice(1), ['Missing', '—', '—']);
  const desktop = page.viewportSize();
  await page.setViewportSize({ width: 375, height: 800 });
  assert(await organic.getByText('Sessions', { exact: true }).evaluate(cell => {
    const text = document.createRange();
    text.selectNodeContents(cell);
    return text.getClientRects().length === 1;
  }));
  await page.setViewportSize(desktop);
  assert.equal(await organic.locator('tbody tr').count(), 50);
  assert.doesNotMatch(await ga.innerText(), /false/);
  await ga.getByText('More results').press('Enter');
  assert.equal(await organic.locator('tbody tr').count(), 18);
  assert(await organic.evaluate(node => node === document.activeElement));
  assert.doesNotMatch(await ga.innerText(), /false/);
  await ga.getByText('Previous results').click();
  assert.equal(await organic.locator('tbody tr').count(), 50);
  await page.unroute('**/api/measurements');
  const mockCrawl = '**/api/audits/*/crawl?*';
  await page.route(mockCrawl, route => {
    const params = new URL(route.request().url()).searchParams;
    const start = Number(params.get('offset'));
    const length = Math.min(Number(params.get('limit')), 1001 - start);
    return route.fulfill({ json: { total: 1001, rows: Array.from({ length }, (_, i) =>
      ({ url: 'https://example.org/' + (start + i), measurement: 'measured' })) } });
  });
  const offsets = [];
  await page.route('**/api/measurements', route => {
    const { offset, property, start } = route.request().postDataJSON();
    assert.equal(property, '123');
    assert.equal(start, '2026-01-01');
    offsets.push(offset);
    const rows = Array.from({ length: offset ? 2 : 1000 }, (_, i) => ({
      dimensionValues: [{ value: 'example.org' }, { value: '/' + (offset ? 999 + i : i) }],
      metricValues: [{ value: '1' }, { value: '0' }],
    }));
    return route.fulfill({ json: { rows, total: 1002 } });
  });
  await ga.getByText('Read organic landing pages').click();
  await ga.getByText('Resume GA4', { exact: true }).click();
  await ga.getByText(/1001 matched · 0 missing/).waitFor();
  assert.deepEqual(offsets, [0, 1000]);
  assert.match(await ga.innerText(), /1 duplicate rows. Incomplete/);
  await page.unroute('**/api/measurements');
  await page.unroute(mockCrawl);
  await analytics.click();
  const landing = main.locator('#landing-pages');
  await landing.locator('summary').click();
  await page.route('**/api/audits/*/search-console', route => route.fulfill({ json: {
    performance: { source: 'Search Console', rows: [
      ['unmatched', '', '', '', '', alpha + '?utm_source=test#section'],
      ['unmatched', '', '', '', '', 'https://other.example/'],
    ] },
  } }));
  await page.evaluate(id => localStorage.removeItem('sonjoo.ga4./api/audits/' + id + '/crawl'), auditId);
  await landing.getByText('Preview landing pages').click();
  await landing.getByRole('checkbox', { name: alpha }).waitFor();
  assert.doesNotMatch(await landing.innerText(), /null|undefined/);
  await page.evaluate(({ auditId, alpha }) => {
    const { host, pathname } = new URL(alpha);
    localStorage.setItem('sonjoo.ga4./api/audits/' + auditId + '/crawl', JSON.stringify({
      property: '123', start: '2026-01-01', end: '2026-01-31',
      data: { rows: [{ dimensionValues: [{ value: host }, { value: pathname }] }] },
    }));
  }, { auditId, alpha });
  await landing.getByText('Preview landing pages').click();
  await landing.getByText('Unique URLs: 1 · Excluded: 1').waitFor();
  await landing.getByText('Search Console, GA4').waitFor();
  await landing.getByText('Unmatched', { exact: true }).waitFor();
  const launch = landing.getByRole('button', { name: 'Start linked crawl' });
  assert(await launch.isDisabled());
  await landing.getByRole('checkbox', { name: alpha }).check();
  assert(await launch.isEnabled());
  await checkAccessibility('landing page preview');
  await page.route('**/api/runs', route => route.fulfill({ status: 204 }));
  const posted = page.waitForResponse(response => response.url() === base + '/api/runs' && response.request().method() === 'POST');
  await launch.click();
  const response = await posted;
  assert.equal(response.status(), 204);
  const body = response.request().postDataJSON();
  assert.equal(body.sourceAuditId, auditId);
  assert.deepEqual(body.landingPages, { [alpha]: ['gsc', 'ga4'] });
  await page.unroute('**/api/runs');
  await page.unroute('**/api/audits/*/search-console');
  await page.evaluate(id => localStorage.removeItem('sonjoo.ga4./api/audits/' + id + '/crawl'), auditId);
  await landing.locator('summary').click();
  const inspections = main.locator('#inspection-batch');
  await inspections.locator('summary').click();
  const calls = [];
  let releaseInspection;
  const waiting = new Promise(resolve => { releaseInspection = resolve; });
  const observed = ['PASS', 'Indexed', 'Allowed', zulu, '2026-01-05', '2026-01-06'];
  await page.route('**/api/search-console', route => route.fulfill({ json: { properties: [fixtureOrigin] } }));
  await page.route('**/api/audits/*/search-console', route => {
    const input = route.request().postDataJSON();
    if (input.action === 'inspectionPreview') {
      assert.equal(input.property, fixtureOrigin);
      assert.equal(new Set(input.urls).size, input.urls.length);
      const pages = Object.fromEntries(input.urls.slice(0, 5).map((url, i) => [url, i === 0 ? observed : null]));
      return route.fulfill({ json: { pages, requests: 4, excluded: input.urls.slice(5) } });
    }
    assert.equal(input.action, 'inspect');
    assert.equal(input.pendingOnly, true);
    calls.push(input.url);
    if (calls.length === 2) return route.fulfill({ status: 429, json: { error: { message: 'Quota reached' } } });
    if (calls.length === 3) return route.fulfill({ status: 403, json: { error: { message: 'Access denied' } } });
    if (calls.length === 4) return waiting.then(() => route.fulfill({ json: {
      unavailable: true, values: ['Unavailable', 'Unavailable', 'Unavailable', 'Unavailable', 'Unavailable', '2026-01-06'],
    } }));
    if (calls.length === 5) return route.fulfill({ status: 503, json: { error: { message: 'Failed' } } });
    return route.fulfill({ json: { values: observed } });
  });
  await inspections.getByText('Load verified properties').click();
  await inspections.getByText('Preview inspections').click();
  await inspections.getByText('Retained', { exact: true }).waitFor();
  assert.equal(calls.length, 0);
  await inspections.getByLabel('Request limit per run').fill('1');
  await inspections.getByText('Send to Google').click();
  await inspections.getByText('Fresh', { exact: true }).waitFor();
  assert.equal(calls.length, 1);
  await inspections.getByText('Resume inspections').click();
  await inspections.getByText(/Quota reached/).waitFor();
  await inspections.getByText('Resume inspections').click();
  await inspections.getByText('Denied', { exact: true }).waitFor();
  assert.equal(calls.length, 3);
  assert.notEqual(calls[0], calls[1]);
  assert.equal(calls[1], calls[2]);
  await inspections.getByLabel('Request limit per run').fill('2');
  const nextRequest = page.waitForRequest(request => request.url().endsWith('/search-console') && request.method() === 'POST');
  await inspections.getByText('Resume inspections').click();
  await nextRequest;
  await inspections.getByRole('button', { name: 'Cancel', exact: true }).click();
  releaseInspection();
  await inspections.getByText('1 pending', { exact: true }).waitFor();
  assert.equal(calls.length, 4);
  await inspections.getByText('Resume inspections').click();
  await inspections.getByText('Failed', { exact: true }).waitFor();
  assert.equal(calls.length, 5);
  await inspections.getByText(/· 0 new requests$/).waitFor();
  const exported = page.waitForEvent('download');
  await inspections.getByText('Download results').click();
  const snapshot = JSON.parse(await readFile(await (await exported).path(), 'utf8'));
  assert.equal(snapshot.results[0]['Google-selected canonical'], zulu);
  assert.deepEqual(snapshot.results.slice(0, 6).map(row => row.Lookup),
    ['Retained', 'Fresh', 'Denied', 'Unavailable', 'Failed', 'Excluded']);
  await checkAccessibility('inspection batch');
  const batchSize = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await inspections.evaluate(node => node.scrollWidth <= node.clientWidth + 1));
  assert(await inspections.getByRole('region', { name: 'URL inspection' })
    .evaluate(node => node.scrollWidth > node.clientWidth && node.tabIndex === 0));
  await page.setViewportSize(batchSize);
  await page.unroute('**/api/audits/*/search-console');
  await page.unroute('**/api/search-console');
  await inspections.locator('summary').click();
  const lab = main.locator('details').filter({ has: page.locator('summary').filter({hasText:'Performance lab and field data'}) }).last();
  assert.equal(await lab.evaluate(node => node.open), false);
  const overviewButton = lab.getByRole('button', { name: 'Performance overview' });
  const panels = lab.locator('.band-charts section');
  assert(await lab.locator('.measurement-urls').isHidden());
  assert(await lab.getByText('Refresh results cached for one hour in this tab').isHidden());
  const providers = [];
  const trackProvider = request => {
    if (/\/api\/(crux|measurements)$/.test(request.url())) providers.push(request.url());
  };
  page.on('request', trackProvider);
  await page.route(mockCrawl, route => {
    const offset = Number(new URL(route.request().url()).searchParams.get('offset'));
    const rows = Array.from({ length: Math.min(200, 225 - offset) }, (_, index) => ({
      url: 'https://example.org/' + (offset + index), lcpMs: 1800, syntheticInpMs: offset + index >= 155 ? 320 : null,
    }));
    return route.fulfill({ json: { total: 225, rows } });
  });
  const shortcuts = main.getByRole('group', {name:'Page tools', exact:true});
  await shortcuts.getByRole('button', {name:'Performance', exact:true}).click();
  await lab.locator('summary:focus').waitFor();
  assert.equal(await overviewButton.getAttribute('aria-expanded'), 'true');
  await panels.first().getByText('225 of 225 measured').waitFor();
  await panels.first().getByRole('button', { name: 'Good · LCP · ms', exact: true }).waitFor();
  assert.equal(await panels.first().locator('progress').count(), 1);
  await panels.nth(1).getByText('100.0%', { exact: true }).waitFor();
  assert.equal(await panels.nth(1).locator('progress').count(), 0);
  await panels.last().getByText(/INP requires user interactions/).waitFor();
  assert.equal(await panels.last().locator('progress').count(), 0);
  await panels.last().getByRole('button', { name: 'Synthetic interaction' }).click();
  const syntheticDownload = page.waitForEvent('download');
  await lab.getByRole('button', { name: /Export JSON · 1–70/ }).click();
  const synthetic = JSON.parse(await readFile(await (await syntheticDownload).path(), 'utf8'));
  assert.equal(synthetic.rows.length, 70);
  assert.equal(synthetic.rows.at(-1).url, 'https://example.org/224');
  assert.deepEqual(providers, []);
  page.off('request', trackProvider);
  await overviewButton.click();
  await page.unroute(mockCrawl);
  await page.route(mockCrawl, route => route.fulfill({ json: { total: 3, rows:
    [{ inpMs: 120 }, { syntheticInpMs: 310 }, {}].map((row, i) => ({ ...row, url: 'https://example.org/' + i })) } }));
  await overviewButton.click();
  await panels.last().getByText('1 of 3 measured').waitFor();
  assert.equal(await panels.last().locator('progress').count(), 1);
  await overviewButton.click();
  await lab.getByText('Load filtered URLs').click();
  const urls = lab.locator('select[multiple]');
  await urls.selectOption(['0','1','2']);
  const measure = lab.getByRole('combobox', { name: 'Metric', exact: true });
  await measure.selectOption('interaction-to-next-paint');
  await lab.getByRole('button', { name: 'Show recorded results' }).click();
  await lab.getByText('310 · Synthetic interaction').waitFor();
  assert.equal(await lab.locator('.measurement-bands progress').count(), 1);
  assert.equal(await lab.locator('.measurement-bands').getByText('33.3%').count(), 3);
  await measure.selectOption('largest-contentful-paint');
  await page.unroute(mockCrawl);
  await lab.getByText('Load filtered URLs').click();
  await urls.locator('option').nth(1).waitFor({state:'attached'});
  assert(await lab.getByRole('button', { name: 'Show recorded results' }).isDisabled());
  await lab.getByRole('combobox', { name: 'Source', exact: true }).selectOption('local');
  await lab.getByText(/requires a saved crawl of a public domain/).waitFor();
  assert.equal(await urls.locator('option:enabled').count(), 0);
  assert(await lab.getByText('Measure selected URLs').isDisabled());
  await lab.getByRole('combobox',{name:'Source',exact:true}).selectOption('crux');
  const available = await urls.locator('option').evaluateAll(options =>
    [...new Map(options.map(o => [o.textContent.split('?')[0], o.value])).values()].slice(0,2));
  assert.equal(available.length, 2);
  await urls.selectOption(available);
  let cruxRequests = 0;
  let release;
  const hold = new Promise(resolve => {release = resolve;});
  await page.route('**/api/crux', async route => {
    if (++cruxRequests > 1) await hold;
    await route.fulfill({json:{scope:'page',address:route.request().postDataJSON().url,p75:[2000,100,0.1]}});
  });
  await lab.getByText('Measure selected URLs').click();
  await lab.getByRole('button', {name:'Good', exact:true}).waitFor();
  await lab.getByText('Cancel measurements').click();
  release();
  await lab.getByRole('button',{name:'Cancelled', exact:true}).waitFor();
  await lab.getByText('1 of 2 distinct page addresses measured.',{exact:false}).waitFor();
  await lab.getByRole('button', { name: 'Cancelled', exact: true }).click();
  assert.equal(await lab.locator('.measurement-results tbody tr').count(), 1);
  await lab.getByRole('button', { name: 'Show all results' }).click();
  assert.equal(await lab.locator('.measurement-results tbody tr').count(), 2);
  await page.unroute('**/api/crux');
  await urls.selectOption([available[0]]);
  assert.equal(await lab.getByText('Export measurements').count(), 0);
  await page.route(mockCrawl, route => route.fulfill({ json: { total: 6, rows: Array.from({ length: 6 }, (_, i) =>
    ({ url: 'https://example.org/' + i, measurement: 'measured' })) } }));
  await lab.getByText('Load filtered URLs').click();
  await lab.getByText(/6 of 6 URLs/).waitFor();
  await lab.getByRole('combobox', { name: 'Source', exact: true }).selectOption('psi');
  await urls.selectOption(['0','1','2','3','4','5']);
  const psiCalls = [];
  await page.route('**/api/measurements', route => {
    const input = route.request().postDataJSON();
    assert.equal(input.action, 'psi');
    assert.equal(input.device, 'mobile');
    psiCalls.push(input.url);
    return psiCalls.length === 2 ? route.fulfill({ status: 429, json: { error: { message: 'Quota reached.' } } })
      : route.fulfill({ json: { metrics: { 'largest-contentful-paint': 1200 } } });
  });
  page.once('dialog', dialog => dialog.dismiss());
  await lab.getByText('Measure selected URLs').click();
  assert.equal(psiCalls.length, 0);
  for (const result of [/Quota reached. Retry/, /Measurements finished/]) {
    page.once('dialog', dialog => { assert.match(dialog.message(), psiCalls.length ? /5 full URLs/ : /6 full URLs/); return dialog.accept(); });
    await lab.getByText('Measure selected URLs').click();
    await lab.getByText(result).waitFor();
  }
  await overviewButton.click();
  await panels.first().getByText('6 of 6 measured').waitFor();
  await overviewButton.click();
  assert.equal(psiCalls.length, 7);
  assert.equal(new Set(psiCalls).size, 6);
  await page.unroute(mockCrawl);
  await page.unroute('**/api/measurements');
  await lab.locator('summary').first().click();
  const headers = () => table.locator('thead th').evaluateAll((cells) => cells.map((cell) => cell.dataset.column));
  assert.deepEqual(await headers(), ['url', 'status', 'indexability', 'title']);
  const initialUrlWidth = await resize.getAttribute('aria-valuenow');
  assert.equal(await filters.getAttribute('aria-expanded'), 'false');
  assert.equal(await columns.getAttribute('aria-expanded'), 'false');

  await search.fill('inventory-no-matching-page-fixture');
  await matchResult('0 URLs');
  await main.getByText('No URLs match this search and filters.').waitFor();
  const share = main.getByText('Share page view', { exact: true });
  await share.click();
  const viewLink = main.getByLabel('View link', { exact: true });
  assert.doesNotMatch(await viewLink.inputValue(), /inventory-no-matching-page-fixture/);
  await share.click();
  await page.route((url) => url.pathname === new URL(endpoint).pathname && !url.searchParams.has('q'),
    (route) => route.fulfill({ status: 503, json: { error: { message: 'Fixture temporarily unavailable.' } } }),
    { times: 1 });
  await search.fill('');
  await matchResult('Previous results are shown');
  assert(await search.evaluate((input) => document.activeElement === input), 'Search retains focus when loading fails');
  assert(!await main.locator('#crawl-exports').isVisible(), 'The previous empty list has no export');
  await main.getByRole('button', { name: 'Retry loading URLs' }).click();
  await matchResult('Showing 1–25 of 68 URLs');

  const listed = await page.request.get(endpoint + '?limit=100');
  assert(listed.ok());
  const inventory = await listed.json();
  assert.equal(inventory.total, 68);
  const rows = new Map(inventory.rows.map((item) => [item.url, item]));
  assert.equal(rows.get(alpha).title, 'Alpha catalog');
  assert.equal(rows.get(alpha).metaDescription, 'SKU-482 summer essentials');
  assert.equal(rows.get(alpha).h1, 'First product collection');
  assert.equal(rows.get(alpha).h1Count, 1);
  assert.equal(rows.get(alpha).contentType, 'text/html');
  assert.equal(rows.get(alpha).canonicalState, 'self');
  assert(Number.isFinite(rows.get(alpha).responseTimeMs));
  assert.equal(rows.get(missing).title, '');
  assert.equal(rows.get(queued).title ?? null, null);
  assert.equal(rows.get(redirected).status, 302);
  assert.equal(rows.get(redirected).finalStatus, 200);
  assert.equal(rows.get(redirected).finalUrl, alpha);

  assert.equal(inventory.population, 68);
  await filters.click();
  await main.locator('#crawl-url-regex').fill('/alpha$');
  await apply.click();
  await main.locator('#crawl-membership').filter({ hasText: '1 of 68 inventory URLs selected' }).waitFor();
  await main.getByText('Saved segments and views', { exact: true }).click();
  await main.locator('#segment-name').fill('Alpha products');
  await main.getByLabel('Include columns and page size').check();
  await main.getByRole('button', { name: 'Save segment' }).click();
  await main.getByText('Saved on this browser.').waitFor();
  await navigate();
  await matchResult('Showing 1 of 1 URL');
  await row(alpha).waitFor();
  await filters.click();
  assert.equal(await main.locator('#crawl-url-regex').inputValue(), '/alpha$');
  await main.getByRole('button', { name: 'Clear filters' }).click();
  await matchResult('Showing 1–25 of 68 URLs');
  await main.getByText('Saved segments and views', { exact: true }).click();
  await main.locator('#segment-list').selectOption('Alpha products');
  await main.getByRole('button', { name: 'Apply segment' }).click();
  await main.locator('#crawl-membership').filter({ hasText: '1 of 68 inventory URLs selected' }).waitFor();
  await row(alpha).waitFor();
  await main.getByRole('button', { name: 'Remove segment' }).click();
  await main.getByRole('button', { name: 'Clear filters' }).click();
  await matchResult('Showing 1–25 of 68 URLs');
  await filters.click();
  const evidence = main.locator('#selection-evidence');
  await evidence.locator(':scope > summary').click();
  await evidence.getByRole('region', { name: 'Anchor totals' }).waitFor();
  await evidence.locator(':scope > summary').click();
  await shortcuts.getByRole('button', { name: 'Links', exact: true }).click();
  await evidence.getByRole('region', { name: 'Link occurrences' }).waitFor();
  const exportUrl = await evidence.getByRole('link', { name: 'Download evidence CSV' }).getAttribute('href');
  const links = await page.request.get(new URL(exportUrl, base).href);
  assert(links.ok());
  const linkCsv = await links.text();
  assert(linkCsv.includes(alpha) && linkCsv.includes('Page region'));
  const regions = evidence.getByRole('region', { name: 'Links by page region' });
  const firstRegion = regions.locator('tbody tr').first();
  const occurrences = Number(await firstRegion.locator('td').nth(2).innerText());
  await firstRegion.getByRole('button').click();
  const regional = evidence.locator('a[href*="linkRegion="][href*="linkScope="]');
  await regional.waitFor();
  const regionalCsv = await page.request.get(new URL(await regional.getAttribute('href'), base).href);
  assert.equal((await regionalCsv.text()).trim().split(/\r?\n/).length, occurrences + 1);
  await evidence.getByRole('button', { name: 'All regions' }).click();
  await firstRegion.getByRole('button').waitFor();
  await checkAccessibility('link regions');
  await evidence.locator('#selection-view').selectOption('link-ideas');
  await evidence.getByLabel('Include saved Search Console queries').check();
  await evidence.getByRole('button', { name: 'Find link suggestions' }).click();
  await evidence.getByRole('status').filter({ hasText: 'Verify links on the live page' }).waitFor();
  await checkAccessibility('link suggestions');
  await evidence.locator('#selection-view').selectOption('phrases');
  await evidence.getByRole('region', { name: 'Phrase frequencies' }).waitFor();
  await evidence.locator('#phrase-source').selectOption('title');
  await evidence.locator('#phrase-length').selectOption('1');
  await evidence.getByRole('region', { name: 'Phrase frequencies' }).waitFor();
  await evidence.locator('#selection-view').selectOption('editorial');
  await evidence.getByLabel('Review text').selectOption('headings');
  assert.equal(await evidence.getByLabel('Ignore words (optional)').getAttribute('spellcheck'), 'false');
  await evidence.getByLabel('Ignore words (optional)').fill('Sonjoo, نمونه');
  await evidence.getByRole('button', { name: 'Review selection' }).click();
  await evidence.getByRole('status').filter({ hasText: 'unsupported or unknown language' }).waitFor();
  await evidence.getByText(/Site dictionary ·/).click();
  await evidence.getByLabel('Import text file').setInputFiles({
    name: 'dictionary.txt', mimeType: 'text/plain', buffer: Buffer.from('Sonjoo'),
  });
  await evidence.getByText(/Check the words/).waitFor();
  await evidence.getByRole('button', { name: 'Save words' }).click();
  await evidence.getByText('Saved words · 1').waitFor();
  const dictionaryLanguage = evidence.getByLabel('Dictionary language');
  await dictionaryLanguage.selectOption('fa');
  assert.equal(await evidence.getByLabel('Accepted words').inputValue(), '');
  await dictionaryLanguage.selectOption('en');
  assert.equal(await evidence.getByLabel('Accepted words').inputValue(), 'Sonjoo');
  page.once('dialog', dialog => dialog.dismiss());
  await evidence.getByLabel('Accepted words').fill('');
  await evidence.getByRole('button', { name: 'Save words' }).click();
  assert.equal(await evidence.getByLabel('Accepted words').inputValue(), 'Sonjoo');
  page.once('dialog', dialog => { assert.match(dialog.message(), /English dictionary for/); return dialog.accept(); });
  await evidence.getByRole('button', { name: 'Remove dictionary' }).click();
  assert.equal(await evidence.getByLabel('Accepted words').inputValue(), '');
  await evidence.getByRole('button', { name: 'Review selection' }).click();
  await evidence.getByRole('status').filter({ hasText: 'unsupported or unknown language' }).waitFor();
  await checkAccessibility('editorial review');
  await evidence.locator('#selection-view').selectOption('semantic');
  const model = evidence.getByLabel('Local model', { exact: true });
  assert.equal(await model.inputValue(), 'word');
  await model.selectOption('sentence');
  await evidence.getByText(/Requires local MiniLM/).waitFor();
  await checkAccessibility('semantic setup');
  await evidence.locator('#selection-view').selectOption('findings');
  await evidence.getByText(/Exact page failures and warnings/).waitFor();
  await checkAccessibility('selection evidence');
  await evidence.locator(':scope > summary').click();

  const social = main.locator('#social-tags');
  await social.locator('summary').click();
  await social.getByRole('columnheader', { name: 'og:title', exact: true }).waitFor();
  for (const width of [390, 1360]) {
    await page.setViewportSize({ width, height: 900 });
    for (const select of await social.locator('select').all()) {
      const box = await select.boundingBox();
      assert(box.x >= 0 && box.x + box.width <= width, 'Social filters fit the viewport');
    }
    assert(await social.evaluate(node => node.scrollWidth <= node.clientWidth + 1));
  }
  const previewRow = social.getByRole('row').filter({ has: page.getByRole('link', { name: alpha, exact: true }) });
  await previewRow.getByText(/og:type missing/).waitFor();
  const remote = [];
  const track = request => { if (!request.url().startsWith(base + '/')) remote.push(request.url()); };
  page.on('request', track);
  const previewButton = previewRow.getByRole('button', { name: 'Preview & edit' });
  await previewButton.click();
  const editor = page.getByRole('dialog', { name: 'Social preview & HTML' });
  const network = editor.getByLabel('Preview platform');
  const output = editor.getByLabel('HTML preview');
  const initial = await output.inputValue();
  assert.equal(initial.match(/property="og:image"/g).length, 2);
  assert(!initial.includes('twitter:title'));
  assert(!initial.includes('name="twitter:image"'));
  await editor.getByRole('button', { name: 'Review Open Graph markup' }).click();
  await editor.getByText(/Recorded markup · Incomplete/).waitFor();
  const long = 'راهنمای سئو '.repeat(15) + 'Sonjoo & "<example>"';
  await editor.getByLabel('og:title', { exact: true }).fill(long);
  await editor.getByLabel('og:type', { exact: true }).fill('article');
  await network.selectOption('X');
  await editor.getByText(/Fallback · og:title/).waitFor();
  assert.equal(await editor.locator('.social-card strong').textContent(), long);
  assert.equal(await editor.locator('.social-card').getAttribute('data-layout'), 'square');
  await editor.getByLabel('twitter:card').fill('summary_large_image');
  assert.equal(await editor.locator('.social-card').getAttribute('data-layout'), 'X');
  await network.selectOption('LinkedIn');
  await editor.getByLabel('og:image', { exact: false }).fill('https://cdn.example.org/test.jpg');
  await editor.getByRole('checkbox', { name: 'Page metadata' }).check();
  await editor.getByRole('checkbox', { name: 'Mobile' }).check();
  const draft = await output.inputValue();
  assert(!draft.includes('rel="canonical"') && !draft.includes('name="robots"'));
  assert(draft.includes('name="viewport"'));
  assert.equal(await page.evaluate(text => new DOMParser().parseFromString(text, 'text/html')
    .querySelector('meta[property="og:title"]').content, draft), long);
  await context.grantPermissions(['clipboard-write', 'clipboard-read'], { origin: base });
  await editor.getByRole('button', { name: 'Copy HTML' }).click();
  await editor.getByRole('button', { name: 'Copied' }).waitFor();
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), draft);
  const htmlDownload = page.waitForEvent('download');
  await editor.getByRole('button', { name: 'Download HTML' }).click();
  assert.equal(await readFile(await (await htmlDownload).path(), 'utf8'), draft);
  await editor.evaluate(dialog => { dialog.scrollTop = 0; });
  for (const width of [320, 390, 1360]) {
    await page.setViewportSize({ width, height: 900 });
    assert(await editor.evaluate(node => node.scrollWidth <= node.clientWidth + 1), 'Editor fits viewport');
    if (process.env.INVENTORY_SCREENSHOTS) await page.screenshot({ path: join(process.env.INVENTORY_SCREENSHOTS, 'card-' + width + '.png') });
  }
  await checkAccessibility('social preview');
  await editor.getByRole('button', { name: 'Reset edits' }).click();
  assert.equal(await output.inputValue(), initial);
  await page.keyboard.press('Escape');
  await editor.waitFor({ state: 'detached' });
  assert(await previewButton.evaluate(node => document.activeElement === node));
  page.off('request', track);
  assert.deepEqual(remote, []);
  const saved = await page.request.get(endpoint + '?' + new URLSearchParams({ view: 'detail', url: alpha }));
  assert.deepEqual((await saved.json()).row.socialMeta, rows.get(alpha).socialMeta);
  await social.locator('#social-platform').selectOption('twitter');
  await social.locator('#social-problem').selectOption('missing');
  await social.getByRole('columnheader', { name: 'twitter:title', exact: true }).waitFor();
  assert.equal(await social.locator('th').count(), 5);
  const csvHref = await social.getByRole('link', { name: 'Download all matching tags CSV' }).getAttribute('href');
  assert(csvHref.includes('platform=twitter') && csvHref.includes('problem=missing'));
  const tags = await page.request.get(new URL(csvHref, base).href);
  assert(tags.ok() && (await tags.text()).includes('twitter:description'));
  await checkAccessibility('social tags');
  if (process.env.INVENTORY_SCREENSHOTS) {
    await mkdir(process.env.INVENTORY_SCREENSHOTS, { recursive: true });
    await page.screenshot({ path: join(process.env.INVENTORY_SCREENSHOTS, 'social.png') });
  }
  await social.locator('summary').click();

  await search.fill('SKU-482');
  await matchResult('Showing 1–3 of 3 URLs');
  await filters.click();
  await main.getByRole('combobox', { name: 'Indexability', exact: true }).selectOption('indexable');
  await main.getByRole('combobox', { name: 'HTTP status class', exact: true }).selectOption('2xx');
  await main.getByRole('combobox', { name: 'Canonical state', exact: true }).selectOption('self');
  await apply.click();
  await matchResult('Showing 1 of 1 URL');
  await row(alpha).getByText('Alpha catalog', { exact: true }).waitFor();
  assert.deepEqual(await table.locator('tbody a').evaluateAll((links) => links.map((link) => link.dataset.crawlUrl)), [alpha]);

  await main.locator('#crawl-exports summary').click();
  async function csv(name) {
    const downloaded = page.waitForEvent('download');
    await main.getByRole('link', { name, exact: true }).click();
    const file = await downloaded;
    assert.equal(await file.failure(), null);
    return readFile(await file.path(), 'utf8');
  }
  const comprehensive = await csv('Page inventory CSV');
  assert.match(comprehensive, /metaDescription/);
  assert.match(comprehensive, /linkCoverage/);
  assert.match(comprehensive, /SKU-482 summer essentials/);
  assert(!comprehensive.includes(fixture('/noindex')));
  const legacy = await csv('URL rows CSV');
  assert.equal(legacy.trim().split(/\r?\n/)[0], 'url,status,finalUrl,finalStatus,canonical,indexability,sources,depth,inlinkCount,orphanCandidate');
  assert(legacy.includes(alpha) && !legacy.includes('SKU-482'));
  await main.locator('#crawl-exports summary').click();

  const alphaLink = row(alpha).getByRole('link', { name: alpha, exact: true });
  await alphaLink.click();
  await main.getByRole('heading', { name: alpha, exact: true }).waitFor();
  await main.getByText('SKU-482 summer essentials', { exact: true }).waitFor();
  const snippet = main.getByText('Search result preview', { exact: true });
  await snippet.click();
  const proposed = main.getByLabel('Proposed description', {exact:true});
  await proposed.fill('توضیح <strong>جدید</strong> 🌱');
  await main.getByRole('combobox', {name:'Layout', exact:true}).selectOption({label:'Mobile'});
  await main.locator('.search-preview.mobile').getByText('توضیح <strong>جدید</strong> 🌱', {exact:true}).waitFor();
  await main.locator('.url-detail-summary').getByText('SKU-482 summer essentials', {exact:true}).waitFor();
  await main.getByRole('button', {name:'Reset draft'}).click();
  assert.equal(await proposed.inputValue(), 'SKU-482 summer essentials');
  await snippet.click();
  await main.getByRole('region', { name: 'Internal inlinks' }).getByRole('link', { name: fixture(), exact: true }).waitFor();
  await main.getByRole('link', { name: 'Back to URL list' }).click();
  await page.waitForFunction((url) => document.activeElement?.dataset.crawlUrl === url, alpha);
  await main.getByRole('button', { name: 'Clear filters' }).click();
  await matchResult('Showing 1–3 of 3 URLs');
  await search.fill('');
  await matchResult('Showing 1–25 of 68 URLs');
  await main.getByRole('combobox', { name: 'Title', exact: true }).selectOption('missing');
  await apply.click();
  await matchResult('Showing 1 of 1 URL');
  await row(missing).getByText('Missing', { exact: true }).waitFor();
  await main.getByRole('combobox', { name: 'Title', exact: true }).selectOption('unmeasured');
  await apply.click();
  await matchResult(/of 6[01] URLs/);
  await row(queued).getByText('Not measured', { exact: true }).waitFor();
  await main.getByRole('button', { name: 'Clear filters' }).click();
  await matchResult('Showing 1–25 of 68 URLs');
  await filters.click();

  const sortTitle = table.getByRole('button', { name: 'Sort by Page title' });
  const titleHeader = table.locator('th[data-column="title"]');
  await sortTitle.press('Enter');
  await page.waitForFunction(() => document.querySelector('#crawl-table th[data-column="title"]')?.getAttribute('aria-sort') === 'ascending');
  await row(alpha).waitFor();
  await sortTitle.press('Enter');
  await page.waitForFunction(() => document.querySelector('#crawl-table th[data-column="title"]')?.getAttribute('aria-sort') === 'descending');
  assert.equal(await table.locator('tbody a').first().getAttribute('data-crawl-url'), zulu);
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), 'Sort by Page title');
  assert.equal(await titleHeader.getAttribute('aria-sort'), 'descending');

  await share.click();
  const sharedUrl = new URL(await viewLink.inputValue());
  assert.equal(sharedUrl.pathname, auditPath);
  const view = new URLSearchParams(sharedUrl.searchParams.get('view'));
  assert.equal(view.get('sort'), 'title');
  assert.equal(view.get('order'), 'desc');
  view.set('columns', 'url,title');
  sharedUrl.searchParams.set('view', view.toString());
  const recipient = await context.newPage();
  const savedPrefs = await page.evaluate(() => localStorage.getItem('sonjoo-inventory-columns-v1'));
  await recipient.goto(sharedUrl.href);
  await recipient.locator('#crawl-table th[data-column="title"][aria-sort="descending"]').waitFor();
  assert.deepEqual(await recipient.locator('#crawl-table thead th').evaluateAll(cells => cells.map(c => c.dataset.column)), ['url', 'title']);
  assert.equal(await recipient.evaluate(() => localStorage.getItem('sonjoo-inventory-columns-v1')), savedPrefs);
  await recipient.close();
  await share.click();

  await pageSize.selectOption('50');
  await matchResult('Showing 1–50 of 68 URLs');
  assert.equal(await table.locator('tbody tr').count(), 50);
  await shortcuts.getByRole('button', { name: 'Page distributions' }).press('Enter');
  const chartSummary = main.locator('details[open] > summary:focus').filter({ hasText: 'Page distributions' });
  await chartSummary.waitFor();
  await chartSummary.press('Enter');
  await main.getByRole('button', {name:'Back to URL list'}).click();
  assert(await search.evaluate(node => node === document.activeElement));
  const depthToggle = main.locator('summary').filter({ hasText: 'URL distribution by depth' });
  const histogram = depthToggle.locator('..');
  await shortcuts.getByRole('button', { name: 'Depth', exact: true }).click();
  const depthTotal = async expected => {
    await histogram.getByText('Shares use all ' + expected + ' filtered URLs.', { exact: false }).waitFor();
    assert.equal(await histogram.locator('.band-charts td:nth-child(2)').evaluateAll(cells =>
      cells.reduce((sum, cell) => sum + Number(cell.textContent), 0)), expected);
  };
  await depthTotal(68);
  await histogram.getByRole('combobox').selectOption({ label: 'Shortest observed link distance' });
  await histogram.getByRole('button', { name: '0', exact: true }).click();
  await histogram.getByRole('button', { name: /Export JSON · 1–1/ }).waitFor();
  const depthResult = histogram.locator('[data-crawl-url]').first();
  await depthResult.press('Enter');
  const drawer = main.locator('#crawl-url-view');
  await drawer.locator('[data-analysis]').filter({ hasText: 'Shortest observed link distance · 0' }).waitFor();
  await drawer.getByRole('link', { name: 'Back to analysis' }).click();
  await depthResult.and(page.locator(':focus')).waitFor();
  await pageNumber.fill('2');
  await pageNumber.press('Enter');
  await matchResult('Showing 51–68 of 68 URLs');
  await depthTotal(68);
  assert(await histogram.getByRole('button', { name: /Export JSON · 1–1/ }).isVisible());
  assert.equal(await table.locator('tbody tr').count(), 18);
  assert.match(await table.locator('tbody td[data-column="title"]').first().innerText(), /Not measured/);
  await main.getByRole('button', { name: 'Previous URLs' }).click();
  await matchResult('Showing 1–50 of 68 URLs');

  await search.fill('SKU-482');
  await matchResult('Showing 1–3 of 3 URLs');
  await depthTotal(3);
  assert.equal(await histogram.locator('option:checked').innerText(), 'Shortest observed link distance');
  await histogram.locator('.band-charts button').first().click();
  const depthExport = page.waitForEvent('download');
  await histogram.getByRole('button', { name: /Export JSON/ }).click();
  const depthData = JSON.parse(await readFile(await (await depthExport).path(), 'utf8'));
  assert.equal(depthData.metric, 'Shortest observed link distance');
  assert.equal(depthData.total, 3);
  const filtered = await table.locator('tbody a').evaluateAll(nodes => nodes.map(n => n.dataset.crawlUrl));
  assert(depthData.rows.length && depthData.rows.every(row => filtered.includes(row.url)));
  const bandLink = histogram.locator('a[data-crawl-url]').first();
  await bandLink.press('Enter');
  await main.locator('#crawl-return').click();
  await bandLink.and(page.locator(':focus')).waitFor();
  await depthToggle.click();
  await search.fill('');
  await matchResult('Showing 1–50 of 68 URLs');

  await columns.click();
  const compact = columnSettings.getByRole('checkbox', { name: 'Compact rows' });
  await compact.check();
  assert(await table.getByRole('table').evaluate(node => node.classList.contains('dense')));
  await compact.uncheck();
  await columnSettings.getByRole('checkbox', { name: 'Meta description', exact: true }).check();
  assert((await headers()).includes('metaDescription'));
  await checkAccessibility('Crawl Explorer with Columns open');
  const sizeColumn = columnSettings.getByRole('combobox', { name: 'Column to resize' });
  await sizeColumn.selectOption('url');
  await columnSettings.getByRole('spinbutton', { name: 'Width (px)' }).fill('470');
  await columnSettings.getByRole('spinbutton', { name: 'Width (px)' }).press('Tab');
  assert.equal(await resize.getAttribute('aria-valuenow'), '470');
  await columnSettings.press('Escape');
  await resize.press('ArrowRight');
  assert.equal(await resize.getAttribute('aria-valuenow'), '482');
  const handle = await resize.boundingBox();
  assert(handle);
  await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
  await page.mouse.down();
  await page.mouse.move(handle.x + handle.width / 2 + 25, handle.y + handle.height / 2, { steps: 4 });
  await page.mouse.up();
  assert.equal(await resize.getAttribute('aria-valuenow'), '507');

  await navigate();
  await matchResult('Showing 1–50 of 68 URLs');
  assert((await headers()).includes('metaDescription'));
  assert.equal(await resize.getAttribute('aria-valuenow'), '507');
  await columns.click();
  await columnSettings.getByRole('button', { name: 'Reset columns', exact: true }).click();
  assert.deepEqual(await headers(), ['url', 'status', 'indexability', 'title']);
  assert.equal(await resize.getAttribute('aria-valuenow'), initialUrlWidth);
  await columnSettings.press('Escape');
  assert(await columns.evaluate((button) => document.activeElement === button));
  if (process.env.INVENTORY_SCREENSHOTS) {
    await mkdir(process.env.INVENTORY_SCREENSHOTS, { recursive: true });
    await main.locator('#crawl-results-title').scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(process.env.INVENTORY_SCREENSHOTS, 'inventory-desktop.png'), animations: 'disabled' });
  }

  await page.setViewportSize({ width: 390, height: 844 });
  await resize.evaluate((element) => element.scrollIntoView({ block: 'center', inline: 'nearest' }));
  assert(await table.evaluate((element) => element.scrollWidth > element.clientWidth));
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await table.evaluate((element) => { element.scrollLeft = element.scrollWidth; });
  assert((await table.evaluate((element) => element.scrollLeft)) > 0);
  await table.evaluate((element) => { element.scrollLeft = 0; });
  if (process.env.INVENTORY_SCREENSHOTS) {
    await main.locator('#crawl-results-title').scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(process.env.INVENTORY_SCREENSHOTS, 'inventory-mobile.png'), animations: 'disabled' });
  }
  await checkAccessibility('mobile Crawl Explorer');

  // The actual saved API is exercised above. Here isolate rendering and request bounds at scale.
  const requests = [];
  await page.route((url) => url.origin + url.pathname === endpoint && url.searchParams.has('limit'), async (route) => {
    const params = new URL(route.request().url()).searchParams;
    const limit = Number(params.get('limit'));
    const offset = Number(params.get('offset'));
    if (!limit || !Number.isInteger(offset)) return route.fallback();
    requests.push({ limit, offset });
    const rows = Array.from({ length: Math.min(limit, 10000 - offset) }, (_, index) => {
      const position = offset + index + 1;
      return { url: fixture('/scale-' + position), status: 200, indexability: 'indexable', title: 'Page ' + position };
    });
    await route.fulfill({ json: { rows, total: 10000, scope: { mode: 'linked' }, coverage: { measured: 10000 } } });
  });
  await page.goto(base + auditPath + '?inventory-scale=1#crawl-explorer');
  await table.waitFor();
  await matchResult(/Showing 1–50 of 10,000 URLs/);
  await pageSize.selectOption('100');
  await matchResult(/Showing 1–100 of 10,000 URLs/);
  await pageNumber.fill('100');
  await pageNumber.press('Enter');
  await matchResult(/Showing 9,901–10,000 of 10,000 URLs/);
  assert.equal(await table.locator('tbody tr').count(), 100);
  assert.equal(await table.locator('tbody a').last().getAttribute('data-crawl-url'), fixture('/scale-10000'));
  assert(requests.every(({ limit }) => limit <= 100), JSON.stringify(requests));
  assert(requests.some(({ limit, offset }) => limit === 100 && offset === 9900));
  await page.route(mockCrawl, route => route.fulfill({ json: { total: 1, rows:
    [{ url: alpha, status: 200, cls: 0.1001 }], scope: { mode: 'linked' }, coverage: { measured: 1 } } }));
  await page.evaluate(() => localStorage.setItem('sonjoo-language', 'fa'));
  await page.reload();
  await main.getByRole('button', { name: 'عملکرد', exact: true }).click();
  await main.locator('.band-charts section').nth(1).getByRole('button').click();
  await main.getByText('۰٫۱۰۰۱', { exact: true }).waitFor();
  await main.getByRole('button', { name: /خروجی JSON · ۱–۱/ }).waitFor();
  assert.equal(await main.locator('.band-charts').evaluate(n => getComputedStyle(n).direction), 'rtl');
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.deepEqual(errors, [], 'No dashboard JavaScript errors');
  await context.close();
} finally {
  await browser.close();
}

console.log('Playwright verified stored page evidence, search/filter/sort, paging and resize, preferences, CSVs, mobile, accessibility, and bounded 10,000-row navigation.');
