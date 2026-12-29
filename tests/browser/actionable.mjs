import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const { BASE_URL: base, ACTIONABLE_SCREENSHOTS: screenshots } = process.env;
assert(base, 'Start an isolated Dashboard before running this test');
const linkRule = 'links-broken-internal';
const diagnosticRule = 'core-canonical-to-homepage';
const titleRule = 'core-title-unique';
let restored = false;
let review = false;
let blocked = false;
let origin;
const fixture = createServer((req, res) => {
  const { pathname } = new URL(req.url, origin);
  if (blocked && pathname === '/') return res.writeHead(200, { 'Content-Type': 'text/html' })
    .end('<html lang="en"><title>Guides</title><meta name="robots" content="noindex"><main><a href="/reference">Articles</a><a href="/handbook">Handbook</a></main></html>');
  if (review) {
    if (pathname === '/sitemap.xml') return res.writeHead(200, { 'Content-Type': 'application/xml' })
      .end(`<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>${origin}/other</loc></url></urlset>`);
    if (pathname === '/other') return res.writeHead(200, { 'Content-Type': 'text/html' })
      .end('<html lang="en"><title>Account</title><meta name="robots" content="noindex"><main>Sign in</main></html>');
    if (pathname === '/reference') return res.writeHead(200, { 'Content-Type': 'text/html' })
      .end('<html lang="en"><title>404 | Brand</title><main><h1>Not found</h1><p>This page does not exist.</p></main></html>');
  }
  const pages = {
    '/': '<a href="/reference">Reference</a><a href="/handbook">Handbook</a><a href="/other">Other</a>',
    '/other': '<img src="/removed" alt="Glossary">',
    '/reference': '<a href="/removed">Reference glossary</a>',
    '/handbook': '<a href="/removed">Handbook glossary</a>',
    '/removed': 'Glossary',
  };
  if (!Object.hasOwn(pages, pathname)) {
    res.writeHead(404).end();
    return;
  }
  const title = pathname === '/' ? 'A practical editorial guide for site owners' : 'Practical editorial reference resources';
  res.writeHead(pathname === '/removed' && !restored ? 410 : 200, { 'Content-Type': 'text/html' });
  res.end(`<!doctype html><html lang="en"><title>${title}</title><link rel="canonical" href="${origin + (pathname === '/other' ? '/' : pathname)}">
    <main><h1>${title}</h1><p>Editorial teams can make a website easier to use by repairing its navigation links.</p>${pages[pathname]}</main></html>`);
});
fixture.listen(0, '127.0.0.1');
await once(fixture, 'listening');
origin = `http://127.0.0.1:${fixture.address().port}`;

let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ['--no-sandbox'] });
  const context = await browser.newContext({ viewport: { width: 1360, height: 980 }, colorScheme: 'light', reducedMotion: 'reduce' });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const main = page.locator('main');

  async function capture(name, focus) {
    if (!screenshots) return;
    await mkdir(screenshots, { recursive: true });
    await focus?.scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(screenshots, `actionable-${name}.png`), animations: 'disabled' });
  }

  async function checkAccessibility(selector) {
    const violations = await page.evaluate(async (scope) => (await axe.run(scope, {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] },
    })).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })), selector);
    assert.deepEqual(violations, [], selector);
  }

  async function json(path) {
    const response = await page.request.get(base + path);
    assert(response.ok(), `${path}: ${response.status()} ${await response.text()}`);
    return response.json();
  }

  const disclosure = (scope, label) => scope.locator('summary').filter({ hasText: new RegExp(`^${label}$`) });

  async function preference(scope, id, value, temporary = false, classification = null) {
    await disclosure(scope, temporary ? 'Repair priorities and classification for this audit' : 'Repair priorities and classification').press('Enter');
    const rule = scope.getByRole('combobox', { name: 'Rule to configure', exact: true });
    await rule.locator(`option[value="${id}"]`).waitFor({ state: 'attached' });
    await rule.selectOption(id);
    await scope.getByRole('combobox', { name: 'Repair priority', exact: true }).selectOption(value);
    if (classification) await scope.getByRole('combobox', { name: 'Report classification', exact: true }).selectOption(classification);
    await scope.getByRole('button', { name: 'Apply rule settings', exact: true }).press('Enter');
  }

  const profilesUrl = '/sites?' + new URLSearchParams({ profileSite: origin }) + '#crawl-profiles';
  await page.goto(base + profilesUrl);
  const profileName = 'Editorial repairs';
  const profilePanel = main.getByRole('region', { name: 'Crawl profiles', exact: true });
  await profilePanel.getByRole('button', { name: 'New crawl profile', exact: true }).press('Enter');
  const form = profilePanel.locator('.profile-editor');
  await form.getByLabel('Profile name').fill(profileName);
  await disclosure(form, 'Fetch and network settings').press('Enter');
  await form.getByRole('spinbutton', { name: 'Crawl depth limit', exact: true }).fill('2');
  await disclosure(form, 'Rule selection').press('Enter');
  await form.getByLabel('Include rule patterns').fill([linkRule, diagnosticRule, titleRule].join('\n'));
  await preference(form, diagnosticRule, 'high', false, 'opportunity');
  await disclosure(form, 'CI policy').press('Enter');
  assert.equal(await form.getByLabel('Minimum score').inputValue(), '70');
  await form.getByLabel('Minimum score').fill('85');
  await checkAccessibility('#crawl-profiles');
  await capture('profile-priorities', disclosure(form, 'Repair priorities and classification'));
  await form.getByRole('button', { name: 'Save profile', exact: true }).press('Enter');
  await profilePanel.getByRole('button', { name: `Edit ${profileName}`, exact: true }).waitFor();
  const [profile] = await json('/api/profiles?' + new URLSearchParams({ url: origin }));
  assert.equal(profile.options.maxDepth, 2);
  assert.equal(profile.config.ci.fail_under, 85);
  assert.deepEqual(profile.config.rules.override, { [diagnosticRule]: { priority: 'high', classification: 'opportunity' } });

  const runUrl = '/run?' + new URLSearchParams({ url: origin, profileId: profile.id });
  const setup = main.locator('#audit-setup');
  const report = main.locator('#report');
  const fixQueue = main.locator('#fix-queue');
  async function prepareAudit() {
    await page.goto(base + runUrl);
    const selector = setup.getByRole('combobox', { name: 'Crawl profile', exact: true });
    await selector.locator(`option[value="${profile.id}"]`).waitFor({ state: 'attached' });
    assert.equal(await selector.inputValue(), String(profile.id));
    assert.equal(await setup.getByRole('spinbutton', { name: 'Crawl depth limit', exact: true }).inputValue(), '2');
  }

  async function audit() {
    await setup.getByRole('button', { name: 'Run audit', exact: true }).press('Enter');
    await page.waitForURL(/\/audits\/[^/#]+$/, { timeout: 50000 });
    const path = new URL(page.url()).pathname;
    await main.getByRole('heading', { name: 'Audit report', exact: true }).waitFor();
    return { path, result: (await json('/api' + path)).result };
  }

  await prepareAudit();
  await checkAccessibility('#audit-setup');
  await capture('audit-setup');
  await capture('audit-depth-settings', setup.getByRole('spinbutton', { name: 'Crawl depth limit', exact: true }));
  const baseline = await audit();
  assert.equal(baseline.result.coverage.browser.state, 'partial');
  assert.equal(await report.locator('.report-support').count(), 0, 'Skip the prompt when browser evidence is incomplete');
  assert.equal(await page.evaluate(() => localStorage.getItem('sonjoo-donation-prompt')), null);
  const editor = disclosure(report, 'Customize summary');
  const widgets = report.locator('.summary-layout > [data-widget]');
  const widgetOrder = () => widgets.evaluateAll(nodes => nodes.map(node => node.dataset.widget));
  await editor.press('Enter');
  const defaults = await widgetOrder();
  assert.deepEqual(defaults, ['score', 'repairs', 'http', 'indexability', 'severity', 'coverage']);
  await report.getByRole('button', { name: 'Move HTTP status up' }).press('Enter');
  const showCoverage = report.getByRole('checkbox', { name: 'Show Rule coverage' });
  await showCoverage.press('Space');
  await disclosure(report, 'Review rule coverage').press('Enter');
  await disclosure(report, 'Coverage details').waitFor();
  await page.reload();
  await editor.waitFor();
  assert.deepEqual(await widgetOrder(), ['score', 'http', 'repairs', 'indexability', 'severity']);
  await page.setViewportSize({ width: 320, height: 800 });
  await editor.press('Enter');
  await showCoverage.press('Space');
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
  assert.equal((await widgetOrder()).at(-1), 'coverage');
  await report.getByRole('button', { name: 'Reset layout' }).press('Enter');
  assert.deepEqual(await widgetOrder(), defaults);
  assert.equal(await page.evaluate(() => localStorage.getItem('sonjoo.summary.layout')), null);
  await page.evaluate(() => localStorage.setItem('sonjoo.summary.layout',
    JSON.stringify({ order: ['retired', 'score', 'score'], hidden: ['obsolete'] })));
  await page.reload();
  await editor.waitFor();
  assert.deepEqual(await widgetOrder(), defaults);
  await page.evaluate(() => localStorage.removeItem('sonjoo.summary.layout'));
  await page.setViewportSize({ width: 1360, height: 980 });
  const queue = baseline.result.reportSummary.repairQueue;
  assert.equal(await report.locator('.report-metrics a').first().getAttribute('href'), '#crawl-explorer?measurement=measured');
  await page.getByRole('link', { name: 'Search this report', exact: true }).press('Enter');
  const prompt = report.locator('#ask-sonjoo');
  await report.locator('#ask-sonjoo:focus').waitFor();
  const answer = report.locator('.ask-response');
  const sent = [];
  const onRequest = request => {
    if (request.method() !== 'GET' || request.url().includes('private-test-prompt')) sent.push(request.url());
  };
  page.on('request', onRequest);
  await report.getByRole('button', { name: 'What should I fix first?' }).press('Enter');
  await answer.locator('a').first().waitFor();
  assert.equal(await answer.locator('a').first().getAttribute('href'), '#fix-' + queue[0].ruleId);
  if (queue.length > 3) {
    await answer.locator('a[href="#fix-queue?all"]').getByText('First 3 of ' + queue.length).waitFor();
  }
  await prompt.fill('private-test-prompt');
  await prompt.press('Enter');
  await answer.getByText('No matching results.', { exact: false }).waitFor();
  await prompt.fill(linkRule);
  await prompt.press('Enter');
  const evidenceLink = answer.locator('a[href="#finding-' + linkRule + '"]');
  await evidenceLink.waitFor();
  page.off('request', onRequest);
  assert.deepEqual(sent, [], 'Local report queries must stay in the dashboard');
  await evidenceLink.press('Enter');
  await main.locator('h3#finding-' + linkRule).waitFor();
  await page.goBack();
  await report.locator('#ask-sonjoo:focus').waitFor();
  await answer.getByRole('button', { name: 'Clear' }).press('Enter');
  assert.equal(await answer.locator('a').count(), 0);
  // The chat is opt-in. No local query, page bodies or URLs belong in its context.
  const ask = report.locator('.report-ask');
  const chatCalls = [];
  let model = null;
  const providerRoute = async route => {
    const body = route.request().postDataJSON();
    if (body.action === 'prompt-status') {
      return route.fulfill({ contentType: 'application/json', body: JSON.stringify(model) });
    }
    assert.equal(body.action, 'report-chat');
    chatCalls.push(body);
    return route.fulfill({ json: { answer: chatCalls.length === 1
      ? 'Check the evidence. <img src=x>' : 'Review ' + linkRule + ' and unknown-rule.' } });
  };
  await page.route('**/api/measurements', providerRoute);
  await prompt.fill('private-test-prompt');
  await ask.getByRole('button', { name: 'Ask AI' }).click();
  await ask.getByRole('link', { name: 'AI settings' }).waitFor();
  model = { provider: 'gemini', model: 'example', connectionId: 'session', ratePerMillion: 5 };
  await ask.getByRole('button', { name: 'Refresh connection' }).click();
  const chatInput = ask.getByRole('textbox');
  const approve = ask.getByRole('checkbox');
  const send = ask.getByRole('button', { name: 'Send' });
  assert.equal(await chatInput.inputValue(), '');
  await chatInput.fill('Fix?');
  await approve.check();
  await chatInput.fill('What failed?');
  assert(!await approve.isChecked() && await send.isDisabled());
  assert.equal(chatCalls.length, 0);
  await approve.check();
  await send.click();
  const chatLog = ask.getByRole('log');
  await chatLog.getByText('Check the evidence. <img src=x>').waitFor();
  assert.equal(await chatLog.locator('img').count(), 0);
  assert(!await approve.isChecked());
  assert.equal(chatCalls[0].consent, 'gemini/example');
  assert.equal(chatCalls[0].summary.topFixes[0].id, queue[0].ruleId);
  assert.doesNotMatch(JSON.stringify(chatCalls[0]), /private-test-prompt|https?:\/\/|pageText/);
  await chatInput.fill('Why?');
  await approve.check();
  await send.click();
  await chatLog.locator('p').nth(1).waitFor();
  assert.deepEqual(chatCalls[1].previous, { question: 'What failed?', answer: 'Check the evidence. <img src=x>' });
  const citation = chatLog.getByRole('link', { name: linkRule });
  assert.equal(await chatLog.getByRole('link').count(), 1);
  assert.equal(await citation.getAttribute('href'), '#fix-' + linkRule);
  await citation.press('Enter');
  await main.locator('h3#fix-' + linkRule).waitFor();
  // Two visits to Summary should remember two separate origins, even for the same issue.
  await page.locator('.report-nav a[href="#report"]').click();
  const priorityLink = report.locator('.report-priority-list a').first();
  await priorityLink.waitFor();
  await priorityLink.press('Enter');
  await fixQueue.waitFor();
  await page.goBack();
  await report.locator('.report-priority-list a:focus').waitFor();
  await page.goBack();
  await main.locator('h3#fix-' + linkRule).waitFor();
  await page.goBack();
  await chatLog.locator('a:focus').waitFor();
  await editor.press('Enter');
  const showRepairs = report.getByRole('checkbox', { name: 'Show Repair priorities' });
  await showRepairs.uncheck();
  await citation.waitFor();
  await showRepairs.check();
  await editor.press('Enter');
  assert.equal(await chatLog.locator('p').count(), 2);
  assert.equal(chatCalls.length, 2);
  await chatInput.fill('Unsent draft');
  await approve.check();
  await ask.getByRole('button', { name: 'Clear chat' }).click();
  assert.equal(await chatLog.innerText(), '');
  assert.equal(await chatInput.inputValue(), 'Unsent draft');
  assert(!await approve.isChecked() && await send.isDisabled());
  assert(await chatInput.evaluate(node => document.activeElement === node));
  await ask.getByRole('button', { name: 'Search this report' }).click();
  assert.equal(await prompt.inputValue(), 'private-test-prompt');
  await prompt.clear();
  await page.unroute('**/api/measurements', providerRoute);

  const diagnostic = queue.find(({ ruleId }) => ruleId === diagnosticRule);
  const brokenLink = queue.find(({ ruleId }) => ruleId === linkRule);
  assert.equal(diagnostic.scoringRole, 'diagnostic');
  assert.equal(diagnostic.estimatedPoints, null);
  assert.equal(diagnostic.priority, 'high');
  assert.equal(diagnostic.classification, 'opportunity');
  assert(['fail', 'warn'].includes(diagnostic.status));
  await report.locator('a[href="#report-findings?classification=opportunity"]').click();
  const findings = main.locator('#report-findings');
  await findings.getByText('Classified as Opportunity', { exact: true }).waitFor();
  assert.equal(await findings.getByRole('combobox', { name: 'Classification', exact: true }).inputValue(), 'opportunity');
  assert.equal(await findings.locator('.report-issue-row').count(), 1);
  await page.getByRole('navigation', { name: 'Report sections' }).getByRole('link', { name: 'Summary' }).click();
  const titleRepair = queue.find(({ ruleId }) => ruleId === titleRule);
  assert.equal(titleRepair.scoringRole, 'measured');
  assert.match(titleRepair.hypothesis, /template/);
  assert(!titleRepair.sharedCause);
  assert.equal(baseline.result.gate.failUnder, 85);
  await disclosure(report, 'Recorded rule and CI settings').press('Enter');
  assert.equal(brokenLink.affectedUrls, 2);
  const sharedReach = '1 broken destination · 2 referring pages';
  await report.locator('.report-priority-list').getByText(sharedReach, { exact: true }).waitFor();
  assert.deepEqual(brokenLink.sharedCause, { kind: 'broken-link-target', url: origin + '/removed', statusCode: 410 });
  assert(baseline.result.coverage.pages.includes(origin + '/reference'));
  assert(baseline.result.coverage.pages.includes(origin + '/handbook'));
  await capture('audit-summary', report.getByRole('heading', { name: 'Start with these fixes', exact: true }));
  await report.getByRole('link', { name: 'All issues', exact: true }).press('Enter');
  const search = fixQueue.getByRole('searchbox', { name: 'Search prioritized fixes' });
  await fixQueue.getByRole('combobox', { name: 'Classification', exact: true }).selectOption('opportunity');
  await fixQueue.getByText('Classified as Opportunity', { exact: true }).waitFor();
  assert.equal(await fixQueue.locator('.report-issue-row').count(), 1);
  await search.fill('no-such-repair');
  await fixQueue.getByText('No matching fixes', { exact: true }).waitFor();
  await fixQueue.getByRole('button', { name: 'Reset filters' }).click();
  assert.equal(await search.inputValue(), '');
  await search.fill('no-such-repair');
  await page.getByRole('navigation', { name: 'Report sections' }).getByRole('link', { name: 'Summary' }).click();
  await report.getByRole('link', { name: 'All issues', exact: true }).click();
  await fixQueue.locator('.report-issue-row').first().waitFor();
  assert.equal(await search.inputValue(), '');
  await search.fill('broken page');
  assert.equal(await fixQueue.locator('.report-issue-row').count(), 1);
  const rank = queue.indexOf(brokenLink) + 1;
  assert.equal(await fixQueue.locator('.report-issue-rank').innerText(), String(rank));
  assert.equal(await fixQueue.locator('.report-issue-rank').getAttribute('aria-label'), 'Priority ' + rank);
  await search.clear();
  await fixQueue.locator(`a[href="#fix-${diagnosticRule}"]`).press('Enter');
  await fixQueue.locator('.report-issue-meta').getByText('Diagnostic only', { exact: true }).waitFor();
  assert.equal(await fixQueue.getByText('Estimated score impact', { exact: true }).count(), 0);
  await fixQueue.locator(`a[href="#fix-${titleRule}"]`).press('Enter');
  await fixQueue.getByRole('heading', { name: 'Give pages distinct titles', exact: true }).waitFor();
  await fixQueue.getByText(/Hypothesis .*shared template/).waitFor();
  await fixQueue.locator(`a[href="#fix-${linkRule}"]`).press('Enter');
  await fixQueue.getByRole('heading', { name: 'Fix links to a broken page', exact: true }).waitFor();
  await fixQueue.getByRole('heading', { name: 'Verified shared destination', exact: true }).waitFor();
  for (const name of ['Why it matters', 'Suggested fix']) {
    await fixQueue.getByRole('heading', { name, exact: true }).waitFor();
  }
  await fixQueue.locator('.report-issue-list').getByText(sharedReach, { exact: true }).waitFor();
  await fixQueue.locator('.report-issue-details').getByText(sharedReach, { exact: true }).waitFor();
  await fixQueue.locator('.link-map .link-target').getByText('HTTP 410').waitFor();
  assert.match(await fixQueue.locator(".report-issue-row[aria-current=true]").innerText(), /Pages measured 3 · 66.67%/);
  const reach = fixQueue.locator('.reach');
  await reach.locator('summary').press('Enter');
  await reach.getByRole('button', { name: 'All affected pages · 2' }).waitFor();
  await reach.getByRole('button', {name:'Indexable · 2',exact:true}).press('Enter');
  const groupExport = reach.getByRole('link', {name:'Download CSV · Indexable'});
  await groupExport.waitFor();
  const csvReach = await page.request.get(await groupExport.evaluate(link=>link.href));
  assert(csvReach.ok());
  const content = await csvReach.text();
  for (const path of ['/reference','/handbook']) assert(content.includes(origin+path));
  assert(!content.includes(origin+'/removed'));
  await capture('reach', reach);
  await checkAccessibility('#fix-queue');
  await reach.locator('summary').press('Enter');
  await disclosure(fixQueue, 'Inspect referring pages').click();
  const referring = fixQueue.getByRole('list', { name: 'Page evidence' });
  await referring.getByRole('listitem').nth(1).waitFor();
  assert.equal(await referring.locator(':scope > li').count(), brokenLink.affectedUrls);
  for (const path of ['/reference', '/handbook']) {
    await referring.getByRole('link', { name: 'Inspect URL ' + origin + path, exact: true }).waitFor();
  }
  await disclosure(fixQueue, 'Inspect referring pages').click();
  await disclosure(fixQueue, 'Export issue').click();
  const csv = fixQueue.getByRole('link', { name: 'All broken inlinks CSV' });
  const inlinks = await page.request.get(await csv.evaluate(anchor => anchor.href));
  assert(inlinks.ok());
  const csvText = await inlinks.text();
  for (const path of ['/reference', '/handbook']) assert(csvText.includes(origin + path));
  await disclosure(fixQueue, 'Export issue').click();
  await fixQueue.getByText('Validate fix', { exact: true }).waitFor();
  await checkAccessibility('#fix-queue');
  await capture('repairs');
  await fixQueue.getByRole('button', { name: 'Copy for writer or AI', exact: true }).press('Enter');
  const brief = fixQueue.getByLabel('English brief', { exact: true });
  await brief.waitFor();
  const instructions = await brief.textContent();
  assert.match(instructions, /Why it matters/);
  assert.match(instructions, /Verified shared destination/);
  assert.match(instructions, /How to verify/);
  assert(instructions.includes(origin + '/reference'));
  assert(instructions.includes(origin + '/handbook'));
  await capture('developer-brief', brief);
  const persian = await browser.newPage({ locale: 'fa-IR', permissions: ['clipboard-read', 'clipboard-write'] });
  await persian.addInitScript(() => localStorage.setItem('sonjoo-language', 'fa'));
  await persian.goto(base + baseline.path + '#fix-' + linkRule);
  await persian.getByRole('button', { name: 'کپی برای نویسنده یا AI', exact: true }).click();
  await persian.getByText('خلاصهٔ انگلیسی کپی شد.', { exact: true }).waitFor();
  assert.equal(await persian.evaluate(() => navigator.clipboard.readText()), instructions);
  assert.equal(await persian.locator('.report-brief pre[lang="en"][dir="ltr"]').textContent(), instructions);
  await persian.setViewportSize({width:390,height:844});
  await persian.emulateMedia({colorScheme:'dark'});
  await persian.locator('#fix-queue .reach summary').click();
  await persian.locator('#fix-queue .reach a[download]').waitFor();
  assert(await persian.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
  if (screenshots) await persian.screenshot({path:join(screenshots,'reach-rtl.png')});
  await persian.close();
  const evidencePath = base + '/api' + baseline.path + '/rules/' + linkRule + '/pages?**';
  let loaded = 0;
  await page.route(evidencePath, route => {
    const request = new URL(route.request().url());
    const limit = Number(request.searchParams.get('limit'));
    const offset = Number(request.searchParams.get('offset'));
    assert.equal(offset, loaded);
    assert.equal(limit, 50);
    loaded += limit;
    return route.fulfill({ json: { total: 1000000, pages: Array.from({ length: limit }, (_, i) =>
      ({ pageUrl: origin + '/referrer-' + (offset + i), status: 'fail' })) } });
  }, { times: 2 });
  await fixQueue.getByRole('button', { name: 'Copy for writer or AI', exact: true }).click();
  await fixQueue.locator('.report-inline-status').getByText(/100 rows included/).waitFor();
  assert.equal(loaded, 100);
  assert.match(await brief.textContent(), /referrer-99[\s\S]+Page evidence limited/);
  await page.unroute(evidencePath);
  await disclosure(fixQueue, 'Validate fix').press('Enter');
  const start = fixQueue.getByRole('button', { name: 'Start validation', exact: true });
  await start.waitFor();
  await capture('validation-scope', start);
  await page.setViewportSize({ width: 360, height: 800 });
  await capture('repairs-mobile', fixQueue.getByRole('heading', { name: 'Why it matters', exact: true }));
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
  const navigation = main.getByRole('combobox', { name: 'Report section', exact: true });
  for (const width of [360, 320]) {
    await page.setViewportSize({ width, height: 800 });
    assert.equal(await navigation.inputValue(), 'fix-queue');
    assert(await navigation.evaluate(control => {
      const box = control.getBoundingClientRect();
      return box.width > 0 && box.left >= 0 && box.right <= innerWidth && document.documentElement.scrollWidth <= innerWidth + 1;
    }), `Report navigation fits within the ${width} px viewport`);
  }
  await checkAccessibility('#fix-queue');
  await navigation.selectOption({ label: 'Summary' });
  await report.getByRole('heading', { name: 'Summary', exact: true }).waitFor();
  await navigation.selectOption({ label: 'Issues' });
  await fixQueue.locator('.report-issue-row[aria-current]').click();
  await start.waitFor();

  await page.setViewportSize({ width: 1360, height: 980 });
  restored = true;
  await start.press('Enter');
  await page.waitForURL((url) => url.pathname !== baseline.path && url.hash === '#fix-validation', { timeout: 50000 });
  await main.locator('#fix-validation').getByText('Resolved', { exact: true }).first().waitFor();

  restored = false;
  await prepareAudit();
  await preference(setup, linkRule, 'ignore', true);
  await setup.getByLabel('Require this rule in CI').check();
  await setup.getByRole('button', { name: 'Apply rule settings', exact: true }).press('Enter');
  await setup.getByRole('combobox', { name: 'Rule to configure', exact: true }).selectOption(diagnosticRule);
  assert.equal(await setup.getByRole('combobox', { name: 'Report classification', exact: true }).inputValue(), 'opportunity');
  await setup.getByRole('combobox', { name: 'Report classification', exact: true }).selectOption('default');
  await setup.getByRole('button', { name: 'Apply rule settings', exact: true }).press('Enter');
  const hidden = await audit();
  assert.equal(hidden.result.gate.exitCode, 1);
  const defaultRepair = hidden.result.reportSummary.repairQueue.find(({ ruleId }) => ruleId === diagnosticRule);
  assert.equal(defaultRepair.classification, diagnostic.status === 'fail' ? 'issue' : 'warning');
  assert.equal(defaultRepair.priority, 'high');
  assert(hidden.result.gate.failedCiRules.some(rule => rule.ruleId === linkRule));
  assert.equal(hidden.result.overallScore, baseline.result.overallScore);
  assert.deepEqual([...hidden.result.coverage.pages].sort(), [...baseline.result.coverage.pages].sort());
  assert(!hidden.result.reportSummary.repairQueue.some(({ ruleId }) => ruleId === linkRule));
  assert(hidden.result.categoryResults.flatMap(({ results }) => results)
    .some(({ ruleId, status, failedPages }) => ruleId === linkRule && status === 'fail' && failedPages === 2));
  assert.deepEqual((await json('/api/profiles?' + new URLSearchParams({ url: origin })))[0].config.rules.override,
    profile.config.rules.override, 'One-off preferences do not rewrite the saved profile');
  await prepareAudit();
  await disclosure(setup, 'CI policy for this audit').press('Enter');
  page.once('dialog', dialog => dialog.accept());
  await setup.getByRole('button', { name: 'Restore rule and CI defaults' }).click();
  assert.equal(await setup.getByLabel('Minimum score').inputValue(), '70');
  assert.equal((await json('/api' + baseline.path)).result.gate.failUnder, 85);
  await disclosure(setup, 'Rule selection for this audit').press('Enter');
  await setup.getByLabel('Include rule patterns').fill([linkRule, 'images-broken'].join('\n'));
  const grouped = await audit();
  const [repair] = grouped.result.reportSummary.repairQueue;
  assert.equal(grouped.result.reportSummary.repairQueue.length, 1);
  assert.deepEqual(repair.affectedRuleIds, ['images-broken', linkRule]);
  assert.equal(repair.affectedUrls, 3);
  assert.equal(repair.estimatedPoints, null);
  await report.getByRole('link', { name: 'All issues', exact: true }).press('Enter');
  for (const id of repair.affectedRuleIds) await fixQueue.locator(`a[href="#finding-${id}"]`).first().waitFor();
  await fixQueue.getByRole('button', { name: 'Copy for writer or AI', exact: true }).press('Enter');
  await brief.waitFor();
  const shared = await brief.textContent();
  for (const part of [...repair.affectedRuleIds, '/other', '/reference', '/handbook']) assert(shared.includes(part));
  review = true;
  await prepareAudit();
  await disclosure(setup, 'Rule selection for this audit').press('Enter');
  const reviewRules = ['technical-soft-404', 'crawl-noindex-in-sitemap'];
  await setup.getByLabel('Include rule patterns').fill(reviewRules.join('\n'));
  const reviews = (await audit()).result.reportSummary.repairQueue;
  assert.equal(reviews.length, 2, JSON.stringify(reviews));
  assert.equal(await report.getByText('Needs verification', { exact: true }).count(), 2);
  await report.getByRole('link', { name: 'All issues', exact: true }).press('Enter');
  const issueSearch = fixQueue.getByRole('searchbox', { name: 'Search prioritized issues' });
  await issueSearch.fill('Needs verification');
  assert.equal(await fixQueue.locator('.report-issue-row').count(), 2);
  await issueSearch.clear();
  for (const id of reviewRules) {
    const item = fixQueue.locator(`a[href="#fix-${id}"]`);
    await item.getByText('Needs verification').waitFor();
    await item.press('Enter');
    const detail = fixQueue.locator(`.report-issue-details:has(h3#fix-${id})`);
    await detail.getByText('What to check', { exact: true }).waitFor();
    assert((await detail.innerText()).includes(reviews.find(row => row.ruleId === id).recommendation));
    assert.equal(await detail.getByText('Estimated score impact').count(), 0);
    await detail.getByRole('link', { name: 'Review finding evidence' }).press('Enter');
    const finding = main.locator(`#report-findings .report-issue-details:has(h3#finding-${id})`);
    await finding.getByText('What to check', { exact: true }).waitFor();
    assert((await finding.innerText()).includes(reviews.find(row => row.ruleId === id).recommendation));
    await report.getByRole('link', { name: 'Prioritized issues', exact: true }).press('Enter');
  }
  await capture('review', fixQueue.getByText('What to check'));
  await checkAccessibility('#fix-queue');
  review = false;
  blocked = true;
  await prepareAudit();
  await disclosure(setup, 'Rule selection for this audit').press('Enter');
  await setup.getByLabel('Include rule patterns').fill('core-robots-meta\nsecurity-x-frame-options\nsecurity-x-content-type-options');
  const ordered = (await audit()).result.reportSummary.repairQueue;
  assert.equal(ordered[0].ruleId, 'core-robots-meta');
  assert(ordered[1].affectedUrls > ordered[0].affectedUrls);
  await report.getByText(ordered[0].priorityReason, { exact: true }).waitFor();
  await report.getByRole('link', { name: 'All issues', exact: true }).press('Enter');
  await fixQueue.locator('.report-issue-row').first().waitFor();
  assert.deepEqual(await fixQueue.locator('.report-issue-row').evaluateAll(rows => rows.map(row => row.hash)),
    ordered.map(item => '#fix-' + item.ruleId));
  assert.equal(ordered.length, 2, 'The same server policy is one repair');
  assert.equal((await page.locator('.report-nav a[href="#fix-queue"]').textContent()).trim(), 'Issues');
  assert.equal(await report.getByRole('link', { name: 'Prioritized fixes', exact: true }).innerText(), 'Prioritized fixes (2)');
  const headers = ['security-x-content-type-options', 'security-x-frame-options'];
  assert.deepEqual(ordered[1].affectedRuleIds, headers);
  await search.fill('X-Frame-Options');
  assert.equal(await fixQueue.locator('.report-issue-row').count(), 1);
  const group = fixQueue.locator('.report-issue-details');
  await group.getByRole('heading', { name: 'Review server security headers' }).waitFor();
  await group.getByText('Validate fix', { exact: true }).waitFor();
  for (const id of headers) {
    await group.getByRole('link', { name: id, exact: true }).click();
    await main.locator('#finding-' + id).waitFor();
    await main.locator('#report-findings').getByText('Validate fix', { exact: true }).waitFor();
    await report.getByRole('link', { name: 'Prioritized fixes', exact: true }).click();
    await group.locator('h3#fix-' + ordered[1].ruleId).waitFor();
  }
  await search.clear();
  await capture('priority', fixQueue.locator('.report-issue-details'));

  // The new audit keeps compatible filters and drops the unavailable category.
  const filter = fixQueue.getByRole('combobox', { name: 'Category', exact: true });
  await filter.selectOption('security');
  await fixQueue.getByRole('combobox', { name: 'Status', exact: true }).selectOption('fail');
  await search.fill('header');
  await main.locator('.report-picker summary').click();
  await main.locator(`.report-picker a[href="${baseline.path}#fix-queue"]`).click();
  await fixQueue.getByText(/selected category is unavailable/).waitFor();
  assert.equal(await filter.inputValue(), '');
  assert.equal(await search.inputValue(), 'header');
  assert.equal(await fixQueue.getByRole('combobox', { name: 'Status', exact: true }).inputValue(), 'fail');
  assert(!page.url().includes('header'));

  await page.goto(base + baseline.path + '#crawl-explorer');
  const social = main.locator('#social-tags');
  await social.locator('summary').click();
  await social.locator('#social-platform').selectOption('twitter');
  await social.locator('#social-problem').selectOption('missing');
  await social.locator('a[href*="platform=twitter"][href*="problem=missing"]').waitFor();
  await main.locator('.report-picker summary').click();
  await main.locator(`.report-picker a[href="${grouped.path}#crawl-explorer"]`).click();
  await page.waitForURL(base + grouped.path + '#crawl-explorer');
  await main.locator('a[data-crawl-url]').first().waitFor();
  assert(await social.evaluate(node => node.open), 'Switching audits keeps social evidence open');
  assert.equal(await social.locator('#social-platform').inputValue(), 'twitter');
  assert.equal(await social.locator('#social-problem').inputValue(), 'missing');
  await social.locator(`a[href^="/api${grouped.path}/crawl?"][href*="platform=twitter"][href*="problem=missing"]`).waitFor();
  assert(!page.url().includes('twitter'));

  const sitePath = await page.locator('#project-link').getAttribute('href');
  const domain = new URL(sitePath, base).searchParams.get('domain');
  await page.route(base + '/api/schedules', route => route.fulfill({ json: [
    { domain, enabled: true, intervalHours: 168, nextAt: '2030-01-04T00:00:00Z' },
    { domain, enabled: false, intervalHours: 24, nextAt: '2030-01-01T00:00:00Z' },
    { domain, enabled: true, intervalHours: 24, nextAt: '2030-01-02T00:00:00Z' },
  ] }));
  await page.goto(base + sitePath);
  const schedule = main.getByRole('status').filter({ hasText: 'Next audit' });
  await schedule.waitFor();
  assert.match(await schedule.innerText(), /Daily · 2 active · 1 paused/);
  assert.equal(await schedule.locator('time').getAttribute('datetime'), '2030-01-02T00:00:00Z');
  await main.getByRole('link', { name: 'Manage schedules' }).waitFor();
  // A repeated site check must not turn the crawled pages into an affected URL list.
  await page.route(base + '/api' + baseline.path, async route => {
    const payload = await (await route.fetch()).json();
    payload.result.reportSummary.repairQueue.push({
      ruleId: 'crawl-sitemap-non-200', ruleName: 'Sitemap response codes', categoryId: 'crawl',
      status: 'warn', targetScope: 'site', affectedUrls: 1, checkedUrls: 9, evidence: 'One affected target.',
    });
    return route.fulfill({ json: payload });
  }, { times: 1 });
  await page.goto(base + baseline.path + '#fix-crawl-sitemap-non-200');
  await fixQueue.getByText('Site-wide · 1 affected target · 9 URLs checked').waitFor();
  await fixQueue.getByRole('button', { name: 'Copy for writer or AI', exact: true }).click();
  await brief.waitFor();
  assert.match(await brief.textContent(), /Site-wide evidence · One affected target/);
  assert.doesNotMatch(await brief.textContent(), /Affected URLs and evidence|referring page/);
  // A representative sample is not a measured URL population.
  await page.goto('about:blank');
  await page.route(base + '/api' + baseline.path, async route => {
    const payload = await (await route.fetch()).json();
    const row = payload.result.categoryResults.flatMap(category => category.results).find(row => row.ruleId === linkRule);
    delete row.pageReach;
    row.measuredPages = row.affectedPages = 1;
    return route.fulfill({ json: payload });
  }, { times: 1 });
  await page.goto(base + baseline.path + '#finding-' + linkRule);
  const facts = main.locator('#report-findings .report-small-facts');
  for (const label of ['Referring pages','Pages measured','Share of measured pages']) {
    await facts.locator('div').filter({ hasText:label }).getByText('Unavailable',{ exact:true }).waitFor();
  }
  assert.deepEqual(errors, [], 'No uncaught errors across the repair workflow');
  console.log('Repair queue: profile priorities, diagnostic scope, shared evidence, developer brief, validation, mobile and axe');
} finally {
  await browser?.close();
  fixture.close();
}
