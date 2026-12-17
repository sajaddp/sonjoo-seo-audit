import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const base = process.env.BASE_URL;
assert(base, 'Start the dashboard first');
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH,
  headless: true,
  args: ['--no-sandbox'],
});

try {
  const context = await browser.newContext({ colorScheme: 'light', permissions: ['clipboard-read', 'clipboard-write'] });
  await context.addInitScript({ path: fileURLToPath(new URL('../../assets/browser/axe.min.js', import.meta.url)) });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(base);
  await page.getByRole('heading', { name: 'Overview', exact: true }).waitFor();
  const saved = await page.evaluate(async () => (await fetch('/api/audits?limit=1')).json());
  assert(saved.length, 'The workflow should seed the dashboard with a real report');
  const report = `/audits/${saved[0].auditId}`;
  const routes = [
    ['/', 'Overview'], ['/run', 'New audit'], ['/sites', 'Sites'], ['/history', 'Reports'],
    ['/schedules', 'Schedules'], ['/activity', /Activity/i], ['/logs', 'Log File Analyser'], ['/settings', 'Settings'], [report, 'Audit report'],
    ['/runs/2026-01-01-404404', 'Report unavailable'], ['/donate', 'Support Sonjoo'], ['/license', 'MIT License'],
  ];

  for (const width of [320, 390, 760, 761, 1024, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    for (const [path, title] of routes) {
      const response = await page.goto(base + path);
      assert.equal(response.status(), 200, path);
      await page.getByRole('heading', { name: title, level: 1 }).waitFor();
      await page.evaluate(() => document.fonts.ready);
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${path} fits at ${width}px`);
      assert.equal(await page.locator('.route-loading').count(), 0, `Route finished loading: ${path}`);
      assert.equal(await page.locator('main').count(), 1);
    }
  }

  await page.goto(base + '/logs');
  await page.getByLabel('Project', { exact: true }).fill('fixture');
  await page.getByLabel('Access log filenames').fill('access.log');
  await page.getByRole('button', { name: 'Import logs' }).click();
  await page.getByText('fixture · complete').waitFor();
  await page.getByText(/1 saved events/).waitFor();
  await page.getByRole('button', { name: 'Import logs' }).click();
  await page.getByText(/1 duplicates skipped/).waitFor();
  const view = page.getByRole('button', { name: 'View activity' });
  await view.click();
  await page.getByRole('button', { name: 'Googlebot' }).click();
  await page.getByRole('button', { name: /^ip-/ }).click();
  await page.getByText(/^url-/).waitFor();
  assert.doesNotMatch(await page.locator('main').innerText(), /private-entry|SECRET|8\.8\.8\.8/);
  await page.getByLabel('Show private IP').check();
  await view.click();
  await page.getByText('/private-entry', { exact: true }).waitFor();
  const exported = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export redacted page' }).click();
  const body = await readFile(await (await exported).path(), 'utf8');
  assert.equal(JSON.parse(body).matched, 1);
  assert.doesNotMatch(body, /detail|private-entry|SECRET|8\.8\.8\.8/);
  await page.getByLabel('Group by').selectOption('day');
  await page.getByLabel('From (UTC)').fill('2000-10-10T00:00');
  await page.getByLabel('Until (UTC, exclusive)').fill('2000-10-12T00:00');
  await page.getByLabel('Recognized crawlers only').check();
  await view.click();
  await page.getByRole('cell', { name: /^2000-10-10.*Requests/ }).waitFor();
  await page.getByText(/1 days without matching records/).waitFor();
  await page.getByLabel('Analysis', { exact: true }).selectOption('responses');
  await page.getByRole('columnheader', { name: 'Permanent' }).waitFor();
  await page.getByLabel('Analysis', { exact: true }).selectOption('budget');
  await page.getByRole('columnheader', { name: 'Repeat visits' }).waitFor();
  await page.getByLabel('Analysis', { exact: true }).selectOption('cost');
  await page.getByRole('columnheader', { name: 'Mean bytes' }).waitFor();
  await page.getByRole('button', { name: 'Requests', exact: true }).click();
  await page.getByText(/File 1 · line 1 · Googlebot/).waitFor();
  await page.getByRole('button', { name: 'Use URL' }).click();
  await page.getByLabel('Observation source').selectOption('browser');
  await page.getByLabel('Observed at (UTC)').fill('2001-01-02T10:00');
  await page.getByLabel('Observed status').fill('404');
  await view.click();
  await page.getByText(/browser · 2001-01-02T10:00:00Z · HTTP 404/).waitFor();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Delete project' }).click();
  await page.getByText('fixture · deleted').waitFor();

  await page.goto(base);
  const nav = page.getByRole('navigation', { name: 'Main navigation' });
  assert.deepEqual(await nav.getByRole('link').allTextContents(), ['Overview', 'Sites', 'Reports', 'Schedules', 'Activity', 'Log File Analyser', 'Settings']);
  assert.equal(await nav.getByRole('link', { name: 'Overview' }).getAttribute('aria-current'), 'page');
  assert.equal(await page.getByRole('link', { name: 'Documentation' }).getAttribute('href'), 'https://sajaddehshiri.ir/sonjoo-seo-audit/');
  assert.equal(await page.getByRole('link', { name: 'GitHub' }).getAttribute('href'), 'https://github.com/sajaddp/sonjoo-seo-audit');
  const favicon = await page.locator('link[rel="icon"]').getAttribute('href');
  assert.equal(favicon, '/workbench/sonjoo-whiteboard.png');
  for (const selector of ['.wordmark img', '.mobile-wordmark img']) {
    assert(await page.locator(selector).evaluate(async (img, path) => {
      await img.decode();
      return new URL(img.currentSrc).pathname === path && img.naturalWidth === 160 && img.naturalHeight === 160;
    }, favicon));
  }
  await page.keyboard.press('Tab');
  const skip = page.getByRole('link', { name: 'Skip to content' });
  assert(await skip.evaluate((element) => document.activeElement === element && element.matches(':focus-visible')));
  await page.keyboard.press('Enter');
  assert(await page.locator('main').evaluate((main) => document.activeElement === main));

  await page.setViewportSize({ width: 320, height: 770 });
  const open = page.getByRole('button', { name: 'Open navigation' });
  await open.press('Enter');
  const close = page.getByRole('button', { name: 'Close navigation' });
  assert(await close.evaluate((button) => document.activeElement === button));
  await nav.getByRole('link', { name: 'Reports' }).focus();
  await page.keyboard.press('Escape');
  assert(await open.evaluate((button) => document.activeElement === button));
  assert.equal(await open.getAttribute('aria-expanded'), 'false');
  await open.press('Enter');
  await page.setViewportSize({ width: 980, height: 900 });
  await page.waitForFunction(() => document.activeElement?.matches('.sidebar-nav [aria-current="page"]')
    && !document.querySelector('.workarea').inert);
  await page.setViewportSize({ width: 320, height: 770 });
  await open.click();
  await nav.getByRole('link', { name: 'Sites' }).click();
  await page.getByRole('heading', { name: 'Sites', level: 1 }).waitFor();
  assert.equal(await open.getAttribute('aria-expanded'), 'false');

  const themeToggle = page.locator('.appearance summary');
  const anotherTab = await context.newPage();
  await anotherTab.goto(base + '/license');
  for (const theme of ['dark', 'light', 'system']) {
    await themeToggle.click();
    await page.locator(`.appearance label:has(input[value="${theme}"])`).click();
    await anotherTab.waitForFunction((theme) => document.documentElement.dataset.theme === (theme === 'system' ? undefined : theme), theme);
    assert(await themeToggle.evaluate((toggle) => document.activeElement === toggle));
  }
  await anotherTab.close();

  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    for (const [path, title] of routes.filter(([path]) => !path.startsWith('/runs/'))) {
      await page.goto(base + path);
      await page.getByRole('heading', { name: title, level: 1 }).waitFor();
      const violations = await page.evaluate(async () => {
        const result = await axe.run(document, { runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] } });
        return result.violations.map(({ id, nodes }) => `${id}: ${nodes.map(({ target }) => target.join(' ')).join(', ')}`);
      });
      assert.deepEqual(violations, [], `${scheme}: accessible ${path}`);
    }
  }

  await page.goto(base + '/donate');
  for (const [name, id] of [['USDT', 'recipient'], ['Bitcoin', 'bitcoin-recipient']]) {
    const wallet = page.locator(`#${id}`);
    await page.getByRole('button', { name: `Copy ${name} address` }).click();
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), await wallet.textContent());
  }
  await page.evaluate(() => Object.defineProperty(navigator.clipboard, 'writeText', {
    configurable: true, value: () => Promise.reject(new Error('Clipboard unavailable')),
  }));
  await page.getByRole('button', { name: 'Copy USDT address' }).click();
  await page.getByText('Address selected. Use your device’s copy command.').waitFor();
  assert.equal(await page.evaluate(() => getSelection().toString()), await page.locator('#recipient').textContent());
  assert.deepEqual(errors, [], 'No shell page errors');
  await context.close();

  const noScript = await browser.newContext({ javaScriptEnabled: false });
  const legal = await noScript.newPage();
  await legal.goto(base + '/license');
  await legal.getByRole('heading', { name: 'MIT License', level: 1 }).waitFor();
  await legal.goto(base + '/donate');
  await legal.getByRole('heading', { name: 'Support Sonjoo', level: 1 }).waitFor();
  await legal.goto(base + '/run');
  assert(await legal.getByText(/Enable JavaScript to use the dashboard/).isVisible());
  await noScript.close();
} finally {
  await browser.close();
}

console.log('Rebuilt dashboard shell, responsive routes, keyboard navigation, themes, accessibility, and support checked.');
