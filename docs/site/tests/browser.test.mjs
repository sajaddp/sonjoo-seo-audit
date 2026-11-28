import assert from 'node:assert/strict';
import { createReadStream } from 'node:fs';
import { createServer } from 'node:http';
import { extname, resolve } from 'node:path';
import { once } from 'node:events';
import { after, before, test } from 'node:test';
import AxeBuilder from '@axe-core/playwright';
import { chromium } from 'playwright';
import { base } from '../site.config.mjs';
import { builtFile, dist } from './artifacts.mjs';

const contentTypes = {
  '.css': 'text/css',
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.md': 'text/markdown; charset=utf-8',
  '.mjs': 'text/javascript',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.txt': 'text/plain; charset=utf-8',
  '.wasm': 'application/wasm',
  '.woff2': 'font/woff2',
  '.xml': 'application/xml',
};

const server = createServer((request, response) => {
  const url = new URL(request.url, 'http://127.0.0.1');
  const requested = builtFile(url.pathname);
  const file = requested ?? resolve(dist, '404.html');
  response.writeHead(requested ? 200 : 404, {
    'Content-Type': contentTypes[extname(file)] ?? 'application/octet-stream',
  });
  createReadStream(file).pipe(response);
});

let browser;
let origin;

before(async () => {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  origin = 'http://127.0.0.1:' + server.address().port;
  browser = await chromium.launch({
    channel: 'chromium',
    executablePath: process.env.CHROMIUM_PATH,
  });
});

after(async () => {
  await browser?.close();
  if (server.listening) await new Promise((done) => server.close(done));
});

function docs(path = '') {
  return origin + base + '/' + path;
}

test('desktop navigation, keyboard skip, Markdown copy and missing-page recovery', { timeout: 30_000 }, async () => {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  try {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
    const page = await context.newPage();
    const failures = [];
    page.on('pageerror', (error) => failures.push(error.message));
    page.on('response', (response) => {
      if (response.url().startsWith(docs()) && response.status() >= 400) failures.push(response.url());
    });
    await page.goto(docs());
    await page.keyboard.press('Tab');
    const skip = page.getByRole('link', { name: 'Skip to content' });
    assert.ok(await skip.evaluate((link) => link === document.activeElement));
    const destination = await skip.getAttribute('href');
    await page.keyboard.press('Enter');
    await page.waitForURL((url) => url.hash === destination);

    await page.locator('#starlight__sidebar').getByRole('link', { name: 'Build with AI', exact: true }).click();
    await page.getByRole('main').getByRole('link', { name: 'AI-friendly documentation', exact: true }).click();
    await page.waitForURL(docs('ai/ai-friendly-documentation/'));
    assert.equal(await page.locator('#starlight__sidebar [aria-current=page]').innerText(), 'AI-friendly documentation');
    assert.equal(await page.getByRole('navigation', { name: 'On this page' }).count(), 1);

    const markdownLink = page.getByRole('link', { name: 'View as Markdown' });
    const markdown = await context.request.get(new URL(await markdownLink.getAttribute('href'), origin).href);
    assert.equal(markdown.status(), 200);
    const copy = page.getByRole('button', { name: 'Copy as Markdown' });
    await copy.focus();
    await page.keyboard.press('Enter');
    await page.getByRole('status').getByText('Copied Markdown.').waitFor();
    assert.ok(await copy.evaluate((button) => button === document.activeElement));
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), await markdown.text());
    assert.deepEqual(failures, []);

    const missing = await page.goto(docs('missing-page/'));
    assert.equal(missing.status(), 404);
    assert.equal(await page.getByRole('heading', { level: 1 }).innerText(), 'Page not found');
    await page.getByRole('link', { name: 'Sonjoo documentation home' }).click();
    await page.waitForURL(docs());
  } finally {
    await context.close();
  }
});

test('Pagefind finds relevant docs in the first three results', { timeout: 45_000 }, async () => {
  const page = await browser.newPage();
  const queries = [
    ['exit code 1', ['cli/exit-codes/', 'resources/faq/']],
    ['X-Sonjoo-Token', ['api/authentication/', 'api/quickstart/']],
    ['resume crawl', ['guides/audit-and-crawl/', 'resources/faq/']],
    ['core-title-present', ['start/first-audit/', 'guides/reports-and-coverage/', 'guides/ci-gates/', 'api/quickstart/']],
  ];
  try {
    for (const [query, targets] of queries) {
      await page.goto(docs());
      await page.getByRole('button', { name: 'Search docs', exact: true }).click();
      const dialog = page.getByRole('dialog', { name: 'Search docs' });
      const input = dialog.getByRole('textbox');
      await input.fill(query);
      const results = dialog.locator('.pagefind-ui__result-title > a');
      await results.first().waitFor();
      const paths = await results.evaluateAll((links) => links.map((link) => new URL(link.href).pathname));
      const top = [...new Set(paths)].slice(0, 3).map((path) => path.slice(base.length + 1));
      assert.ok(top.some((path) => targets.includes(path)), query + ': ' + top.join(', '));
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'hidden' });
    }
  } finally {
    await page.close();
  }
});

test('mobile sidebar and table of contents work without viewport overflow', { timeout: 30_000 }, async () => {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, deviceScaleFactor: 1 });
  try {
    await page.goto(docs('cli/exit-codes/'));
    const menu = page.getByRole('button', { name: 'Menu', exact: true });
    await menu.click();
    const sidebar = page.locator('#starlight__sidebar');
    await sidebar.getByRole('link', { name: 'Build with AI', exact: true }).waitFor();
    assert.ok(await sidebar.evaluate((element) => element.matches(':popover-open')));
    await page.keyboard.press('Escape');
    assert.equal(await sidebar.evaluate((element) => element.matches(':popover-open')), false);

    await page.getByText('On this page', { exact: true }).filter({ visible: true }).click();
    await page.getByRole('link', { name: 'What does exit code 1 mean?', exact: true }).filter({ visible: true }).click();
    assert.equal(new URL(page.url()).hash, '#what-does-exit-code-1-mean');
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));

    await page.goto(docs('api/quickstart/'));
    const code = page.locator('pre[data-language="js"]').first();
    await code.focus();
    assert.ok(await code.evaluate((pre) => pre === document.activeElement && pre.tabIndex === 0));
  } finally {
    await page.close();
  }
});

test('representative pages pass automated accessibility checks in both color schemes', { timeout: 45_000 }, async () => {
  for (const colorScheme of ['light', 'dark']) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme });
    try {
      const page = await context.newPage();
      for (const route of ['', 'api/quickstart/', 'ai/ai-friendly-documentation/']) {
        await page.goto(docs(route));
        const result = await new AxeBuilder({ page }).withTags([
          'wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa',
        ]).analyze();
        assert.deepEqual(result.violations.map(({ id, nodes }) => ({
          id,
          targets: nodes.map(({ target }) => target),
        })), [], colorScheme + ' ' + route);
      }
    } finally {
      await context.close();
    }
  }
});
