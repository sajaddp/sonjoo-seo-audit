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
  '.jpg': 'image/jpeg',
  '.json': 'application/json',
  '.md': 'text/markdown; charset=utf-8',
  '.mjs': 'text/javascript',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.txt': 'text/plain; charset=utf-8',
  '.wasm': 'application/wasm',
  '.webp': 'image/webp',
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

test('homepage search keeps both platform shortcuts clear of its label', { timeout: 30_000 }, async () => {
  for (const [platform, expectedShortcut] of [['MacIntel', '⌘ K'], ['Linux x86_64', 'Ctrl K']]) {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    try {
      await page.addInitScript((platform) => {
        Object.defineProperty(navigator, 'platform', { get: () => platform });
      }, platform);
      await page.goto(docs());
      await page.evaluate(() => document.fonts.ready);
      const shortcut = page.locator('.docs-search-shortcut');
      assert.equal(await shortcut.innerText(), expectedShortcut);
      for (const width of [1440, 833, 800]) {
        await page.setViewportSize({ width, height: 900 });
        const label = await page.locator('site-search button[data-open-modal] > span').boundingBox();
        const badge = await shortcut.boundingBox();
        assert.ok(label && badge && label.x + label.width + 8 < badge.x, `${platform} at ${width}px`);
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      }
    } finally {
      await page.close();
    }
  }
});

test('homepage headline and benchmark score stay in their columns with web and fallback fonts', { timeout: 30_000 }, async () => {
  for (const fallback of [false, true]) {
    const page = await browser.newPage();
    try {
      if (fallback) await page.route('**/*.woff2', (route) => route.abort());
      await page.goto(docs());
      await page.evaluate(() => document.fonts.ready);
      if (!fallback) {
        assert.ok(await page.evaluate(() =>
          [...document.fonts].some(font => font.family === 'Vazirmatn' && font.status === 'loaded')
          && ['body', 'h1'].every(selector => getComputedStyle(document.querySelector(selector)).fontFamily.startsWith('Vazirmatn'))));
      }
      for (const width of [320, 390, 751, 752, 959, 960, 1024, 1280, 1440, 1920]) {
        await page.setViewportSize({ width, height: 900 });
        const context = `${width}px, fallback fonts: ${fallback}`;
        for (const selector of ['.intro-copy h1', '.research-number']) {
          const overflow = await page.locator(selector).evaluate((el) => el.scrollWidth - el.clientWidth);
          assert.ok(overflow <= 1, `${selector} overflows by ${overflow}px at ${context}`);
        }
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), context);
      }
    } finally {
      await page.close();
    }
  }
});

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
    const searchText = await page.locator('site-search button[data-open-modal] > span').boundingBox();
    const shortcut = await page.locator('.docs-search-shortcut').boundingBox();
    assert.ok(searchText && shortcut && searchText.x + searchText.width + 8 < shortcut.x);
    await page.keyboard.press('Tab');
    const skip = page.getByRole('link', { name: 'Skip to content' });
    assert.ok(await skip.evaluate((link) => link === document.activeElement));
    const destination = await skip.getAttribute('href');
    await page.keyboard.press('Enter');
    await page.waitForURL((url) => url.hash === destination);

    await page.getByRole('link', { name: 'Read the docs', exact: true }).click();
    await page.waitForURL((url) => url.hash === '#find-the-right-reference');
    await page.getByRole('main').getByRole('link', { name: 'Install Sonjoo', exact: true }).click();
    await page.waitForURL(docs('start/install/'));
    const main = await page.getByRole('main').boundingBox();
    const toc = await page.locator('starlight-toc nav').boundingBox();
    assert.ok(main && toc && toc.width > 0 && toc.x >= main.x + main.width - 1);
    await page.getByRole('contentinfo').getByRole('link', { name: 'Sonjoo contributors' }).waitFor();
    const sidebar = page.locator('#starlight__sidebar');
    await sidebar.locator('summary').filter({ hasText: 'Build with AI' }).click();
    await sidebar.getByRole('link', { name: 'AI workflows', exact: true }).click();
    await page.getByRole('main').getByRole('link', { name: 'AI-friendly documentation', exact: true }).click();
    await page.waitForURL(docs('ai/ai-friendly-documentation/'));
    assert.equal(await page.locator('#starlight__sidebar [aria-current=page]').innerText(), 'AI-friendly documentation');
    assert.equal(await page.getByRole('navigation', { name: 'On this page' }).count(), 1);

    const markdownLink = page.getByRole('link', { name: 'View as Markdown' });
    const markdown = await context.request.get(new URL(await markdownLink.getAttribute('href'), origin).href);
    assert.equal(markdown.status(), 200);
    const copy = page.locator('docs-markdown-actions button');
    assert.equal(await copy.textContent(), 'Copy as Markdown');
    await copy.focus();
    await page.keyboard.press('Enter');
    await page.getByRole('button', { name: 'Copied', exact: true }).waitFor();
    assert.equal(await page.locator('docs-markdown-actions [role=status]').textContent(), 'Copied Markdown.');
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
    ['a11y-axe-frames', ['features/rules/a11y/']],
    ['crawl-sitemap-cross-duplicates', ['features/rules/crawl/']],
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
      assert.doesNotMatch(await dialog.locator('.pagefind-ui__drawer').innerText(), /View as Markdown|Copy as Markdown/);
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'hidden' });
    }
    await page.keyboard.press('Control+k');
    const dialog = page.getByRole('dialog', { name: 'Search docs' });
    await dialog.getByRole('textbox').fill('zzzzzzzznoresultqwx');
    await dialog.getByText(/Try fewer words, a rule ID/).waitFor();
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
    await sidebar.locator('summary').filter({ hasText: 'Build with AI' }).waitFor();
    assert.equal(await sidebar.getByRole('link', { name: 'AI workflows', exact: true }).isVisible(), false);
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

    await menu.click();
    await sidebar.getByText('Features', { exact: true }).click();
    await sidebar.getByText('Rule categories', { exact: true }).click();
    await sidebar.getByRole('link', { name: 'Accessibility', exact: true }).click();
    await page.waitForURL(docs('features/rules/a11y/'));
    await page.getByRole('heading', { name: 'a11y-axe-frames', exact: true }).waitFor();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));
  } finally {
    await page.close();
  }
});

test('long code samples stay within the mobile page even with report evidence open', { timeout: 30_000 }, async () => {
  const page = await browser.newPage({ viewport: { width: 320, height: 700 }, isMobile: true });
  try {
    for (const route of ['', 'ai/mcp/', 'cli/configuration/', 'api/evidence-and-exports/',
      'contribute/crawl-benchmark/', 'contribute/inventory-benchmark/',
      'features/log-import/', 'features/log-activity/']) {
      await page.goto(docs(route));
      const width = await page.evaluate(async () => {
        await document.fonts.ready;
        for (const details of document.querySelectorAll('main details:has(pre)')) details.open = true;
        return document.documentElement.scrollWidth;
      });
      assert.equal(width, 320, `Unexpected page width at /${route}`);
    }
  } finally {
    await page.close();
  }
});

test('homepage installation actions and API use descriptions fit even at 320 CSS px', { timeout: 30_000 }, async () => {
  const page = await browser.newPage({ viewport: { width: 320, height: 700 }, isMobile: true, deviceScaleFactor: 1 });
  try {
    await page.goto(docs());
    const intro = page.getByRole('main');
    const download = intro.getByRole('link', { name: 'Download Sonjoo', exact: true });
    const callToAction = await download.boundingBox();
    assert.ok(callToAction && callToAction.y + callToAction.height < 500);
    assert.ok(callToAction.height >= 44);
    await download.click();
    await page.waitForURL((url) => url.hash === '#download-sonjoo');
    for (const file of await page.locator('.package-files a, .download-panel p a').all()) {
      const box = await file.boundingBox();
      assert.ok(box && box.y >= 0 && box.y + box.height <= 700 && box.height >= 44);
    }
    assert.equal(await page.getByRole('navigation', { name: 'On this page' }).count(), 0);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth === window.innerWidth));
    await intro.getByRole('link', { name: /^run your first audit$/i }).click();
    await page.waitForURL(docs('start/first-audit/'));

    await page.goto(docs('api/reference/'));
    const routes = page.getByRole('table').first();
    const useColumn = routes.getByRole('columnheader', { name: 'Use', exact: true });
    const method = routes.getByRole('columnheader', { name: 'Method', exact: true });
    assert.equal(await method.evaluate((header) => {
      const text = document.createRange();
      text.selectNodeContents(header);
      return text.getClientRects().length;
    }), 1);
    const column = await useColumn.boundingBox();
    assert.ok(column && column.x + column.width <= 320);
    assert.ok(await routes.evaluate((table) => table.scrollWidth <= table.clientWidth + 1));
    assert.equal(await routes.getAttribute('tabindex'), null);
    assert.deepEqual(
      await page.getByRole('navigation', { name: 'Breadcrumb' }).locator('li').allTextContents(),
      ['Docs', 'Local HTTP API', 'API reference'],
    );

    await page.goto(docs('ai/'));
    assert.equal(await page.getByRole('navigation', { name: 'On this page' }).count(), 0);
    const continuations = page.getByRole('navigation', { name: 'Build with AI pages' });
    assert.deepEqual(await continuations.getByRole('link').allTextContents(), ['NextAI-friendly documentation']);
  } finally {
    await page.close();
  }
});

test('representative pages pass automated accessibility checks in both color schemes', { timeout: 45_000 }, async () => {
  for (const colorScheme of ['light', 'dark']) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme });
    try {
      const page = await context.newPage();
      for (const route of ['', 'api/quickstart/', 'ai/ai-friendly-documentation/', 'compare/seo-audit-tools/']) {
        await page.goto(docs(route));
        const result = await new AxeBuilder({ page }).withTags([
          'wcag2a', 'wcag2aa', 'wcag2aaa', 'wcag21a', 'wcag21aa', 'wcag22aa',
        ]).analyze();
        assert.deepEqual(result.violations.map(({ id, nodes }) => ({
          id,
          targets: nodes.map(({ target }) => target),
        })), [], colorScheme + ' ' + route);
        const leadSelector = route ? 'main .sl-markdown-content > p:first-child' : '.intro-description';
        const contrast = await page.locator(leadSelector).evaluate((lead) => {
          const luminance = (color) => {
            const numbers = color.match(/[\d.]+/g).slice(0, 3).map((value) => Number(value) / 255);
            const linear = numbers.map((value) => value <= 0.04045
              ? value / 12.92
              : ((value + 0.055) / 1.055) ** 2.4);
            return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
          };
          const background = (element) => {
            for (let ancestor = element; ancestor; ancestor = ancestor.parentElement) {
              const color = getComputedStyle(ancestor).backgroundColor;
              if (color !== 'rgba(0, 0, 0, 0)' && color !== 'transparent') return color;
            }
            return 'rgb(255, 255, 255)';
          };
          const content = document.querySelector('main .sl-markdown-content');
          return [
            lead, content.querySelector('p a'), content.querySelector('p code'),
            document.querySelector('#starlight__sidebar a[aria-current="page"]'),
            document.querySelector('site-search button[data-open-modal]'),
            ...content.querySelectorAll('blockquote > p'),
            ...content.querySelectorAll('pre .code, pre .code > span'),
          ]
            .filter(Boolean).map((element) => {
              const ink = luminance(getComputedStyle(element).color);
              const paper = luminance(background(element));
              return (Math.max(ink, paper) + 0.05) / (Math.min(ink, paper) + 0.05);
            });
        });
        assert.ok(contrast.every((ratio) => ratio >= 7), colorScheme + ' ' + route + ' min ' + Math.min(...contrast));
      }
    } finally {
      await context.close();
    }
  }
});


test('the sample report filters the saved fix queue and exposes evidence to keyboard users', { timeout: 30_000 }, async () => {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  try {
    await page.goto(docs());
    await page.getByRole('main').getByRole('link', { name: 'Sample report', exact: true }).click();
    await page.waitForURL((url) => url.hash === '#what-a-finding-looks-like');
    const report = page.getByRole('region', { name: 'Explore a real audit report' });
    const featured = report.locator('details[open][data-finding]');
    assert.match(await featured.innerText(), /links-broken-internal.*HTTP 404/s);
    const disclosure = featured.locator('summary').filter({ hasText: 'Recorded fields' });
    await disclosure.focus();
    await page.keyboard.press('Enter');
    assert.equal(await disclosure.evaluate((node) => getComputedStyle(node).outlineStyle), 'solid');
    assert.match(await featured.locator('pre').innerText(), /"statusCode": 404/);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

    assert.equal(await report.locator('[data-finding]:visible').count(), 4);
    await report.getByRole('button', { name: 'Show all 9 findings' }).focus();
    await page.keyboard.press('Enter');
    assert.equal(await report.locator('[data-finding]:visible').count(), 9);
    const firstNewFinding = report.locator('[data-finding]').nth(4).locator('summary').first();
    assert.ok(await firstNewFinding.evaluate((summary) => summary === document.activeElement));
    await report.getByRole('button', { name: 'Show fewer findings' }).click();
    assert.equal(await report.locator('[data-finding]:visible').count(), 4);

    const category = report.getByRole('combobox', { name: 'Category' });
    await category.selectOption('Core');
    await report.getByRole('combobox', { name: 'Status' }).selectOption('warn');
    assert.equal(await report.getByRole('status').innerText(), '1 of 9 findings shown');
    const visible = report.locator('[data-finding]:visible');
    assert.deepEqual(await visible.locator('summary > .finding-title code').allTextContents(),
      ['core-title-unique']);
    await visible.first().locator('summary').first().focus();
    await page.keyboard.press('Enter');
    assert.match(await visible.first().innerText(), /Affected URLs and evidence.*How to fix it/s);
    assert.match(await report.getByRole('complementary', { name: 'Audit coverage' }).innerText(), /4 of 4.*54 of 402.*Partial coverage.*Only Core and Links ran/s);
  } finally {
    await page.close();
  }
});

test('the homepage keeps audit evidence and all manual installation paths available without JavaScript', { timeout: 30_000 }, async () => {
  const page = await browser.newPage({ javaScriptEnabled: false, viewport: { width: 390, height: 844 } });
  try {
    await page.goto(docs());
    const report = page.getByRole('region', { name: 'Explore a real audit report' });
    assert.equal(await report.getByRole('combobox').count(), 0);
    await report.locator('details[data-finding] > summary').filter({ hasText: 'Missing meta description' }).click();
    assert.match(await report.locator('details[data-finding][open]').innerText(), /core-description-present.*http:\/\/127\.0\.0\.1:18765\/broken/s);
    const download = page.getByRole('region', { name: 'Download Sonjoo', exact: true });
    const options = download.locator('summary').filter({ hasText: 'More options' });
    const checksum = download.getByText('SHA256SUMS', { exact: true });
    assert.ok(await download.getByRole('link', { name: 'Verify download' }).isVisible());
    assert.ok(await checksum.isHidden());
    await options.press('Enter');
    assert.ok(await checksum.isVisible());
    const portable = await download.locator('.package-files a').count();
    if (!portable) {
      const latest = download.getByRole('link', { name: /^Download v.* from GitHub$/ });
      assert.ok(await latest.isVisible());
      assert.match(await latest.getAttribute('href'), /\/releases\/latest$/);
    }
    for (const [label, slug] of [['macOS', 'macos'], ['Windows', 'windows'], ['Linux', 'linux']]) {
      if (portable) {
        const files = download.getByRole('link', { name: new RegExp('^Download ' + label + ' for ') });
        assert.equal(await files.count(), label === 'macOS' ? 1 : 2);
        for (const file of await files.all()) {
          assert.ok(await file.isVisible(), label);
          assert.match(await file.getAttribute('href'), /\/releases\/download\/v.+\.(zip|AppImage)$/);
        }
      }
      const link = download.getByRole('link', { name: label + ' install guide', exact: true });
      assert.ok(await link.isVisible(), label);
      assert.equal(await link.getAttribute('href'), base + '/start/install/#' + slug);
    }
    await download.getByRole('link', { name: 'Windows install guide', exact: true }).click();
    await page.waitForURL(docs('start/install/#windows'));
    assert.ok(await page.locator('#windows').count());
  } finally {
    await page.close();
  }
});

test('recipient wallets fit beside their copy controls on small screens', async () => {
  const page = await browser.newPage({ viewport: { width: 320, height: 800 } });
  try {
    await page.goto(docs('contribute/support/'));
    await page.evaluate(() => document.fonts.ready);
    const wallets = page.locator('.expressive-code');
    assert.equal(await wallets.count(), 3);
    for (const wallet of await wallets.all()) {
      assert(await wallet.locator('pre').evaluate(node => node.scrollWidth <= node.clientWidth));
      assert(await wallet.locator('button').evaluate(node => Number(getComputedStyle(node).opacity) > 0));
    }
  } finally {
    await page.close();
  }
});

test('readers can compare each rival at 320px without JavaScript and see all four tools on desktop', async () => {
  const page = await browser.newPage({ javaScriptEnabled: false });
  try {
    for (const route of ['', 'compare/seo-audit-tools/']) {
      await page.setViewportSize({ width: 320, height: 720 });
      await page.goto(docs(route));
      const picker = page.locator('.compare-picker select');
      const table = page.locator('.comparison table').first();
      for (const label of ['Screaming Frog', 'Sitebulb', 'Ahrefs']) {
        await picker.selectOption({ label });
        assert.deepEqual(await table.locator('thead th:visible').allTextContents(), ['Sonjoo', label]);
        const picks = page.locator('.comparison table').last();
        assert.deepEqual(await picks.locator('thead th:visible').allTextContents(), ['Our pick', 'Why']);
        assert.equal(await picks.locator('tbody tr:first-child > :visible').count(), 3);
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      }
      await page.setViewportSize({ width: 1440, height: 900 });
      assert.equal(await picker.isVisible(), false);
      assert.equal(await table.locator('thead th:visible').count(), 5);
    }
  } finally {
    await page.close();
  }
});
