// One fresh context per run. Only verified page bodies cross the local pipe.
import { chromium } from 'playwright';
import { createInterface } from 'node:readline';
const input = createInterface({ input: process.stdin });
const send = value => process.stdout.write(JSON.stringify(value) + '\n');
let browser;
input.on('close', () => browser?.close());
try {
  let context, reader, login, config;
  for await (const line of input) {
    const message = JSON.parse(line);
    if (!config) {
      config = message;
      const start = new URL(config.url);
      browser = await chromium.launch({ executablePath: config.executable, headless: config.headless, chromiumSandbox: !config.headless,
        args: ['--disable-quic', '--disable-background-networking', '--force-webrtc-ip-handling-policy=disable_non_proxied_udp',
          '--proxy-server=http://127.0.0.1:0', '--proxy-bypass-list=<-loopback>;' + start.origin,
          '--host-resolver-rules=MAP ' + start.hostname + ' ' + config.address + ', MAP * ~NOTFOUND'] });
      context = await browser.newContext({ acceptDownloads: false, serviceWorkers: 'block' });
      await context.routeWebSocket('**/*', socket => socket.close());
      await context.route('**/*', route => {
        const url = new URL(route.request().url());
        return url.origin === start.origin && !url.username && !url.password ? route.continue() : route.abort();
      });
      // Use a trusted empty document for same-origin fetch. Site scripts never run in it.
      reader = await context.newPage();
      const blank = start.origin + '/.sonjoo-' + crypto.randomUUID();
      await reader.route(blank, route => route.fulfill({ contentType: 'text/html', body: '<!doctype html>' }), { times: 1 });
      await reader.goto(blank);
      login = await context.newPage();
      login.on('close', () => browser.close());
      send({ ready: true });
      continue;
    }
    const url = new URL(message.url);
    if (url.origin !== new URL(config.url).origin || url.username || url.password) throw Error();
    for (;;) {
      const before = await context.cookies(url.href);
      const result = await reader.evaluate(async ({ url, marker, timeout, retried }) => {
        const start = performance.now();
        const response = await fetch(url, { redirect: 'manual', mode: 'same-origin', cache: 'no-store', signal: AbortSignal.timeout(timeout) });
        if (response.type === 'opaqueredirect') return retried ? { excluded: true } : null;
        if ([401, 403].includes(response.status)) return null;
        if ([429, 503].includes(response.status)) return {
          status: response.status, headers: { 'retry-after': response.headers.get('retry-after') || '' }, html: '', elapsed: performance.now() - start,
        };
        if (!response.ok || !response.headers.get('content-type')?.toLowerCase().startsWith('text/html')) return { excluded: true };
        const decoder = new TextDecoder();
        let size = 0, html = '';
        const stream = response.body.getReader();
        for (;;) {
          const { value, done } = await stream.read();
          if (done) break;
          if ((size += value.length) > 2 * 1024 * 1024) { await stream.cancel(); return { excluded: true }; }
          html += decoder.decode(value, { stream: true });
        }
        html += decoder.decode();
        const template = document.createElement('template');
        template.innerHTML = html;
        if (!template.content.querySelector(marker) || template.content.querySelector('input[type=password]')) return null;
        const headers = {};
        for (const name of ['content-type', 'content-language', 'content-encoding', 'cache-control', 'vary', 'link',
          'x-robots-tag', 'strict-transport-security', 'x-frame-options', 'x-content-type-options', 'content-security-policy',
          'referrer-policy', 'permissions-policy', 'last-modified']) {
          if (response.headers.has(name)) headers[name] = response.headers.get(name);
        }
        return { html, headers, status: response.status, elapsed: performance.now() - start };
      }, { url: url.href, marker: config.marker, timeout: config.timeout, retried: message.retried });
      if (result) {
        // Withhold reflected session values before any evidence leaves this isolated context.
        if (!result.excluded) {
          const values = [...before, ...await context.cookies(url.href)];
          const evidence = [result.html, ...Object.values(result.headers)];
          if (values.some(({ name, value }) => value && evidence.some(text =>
            text.includes(name + '=' + value) || (value.length >= 8 && text.includes(value))))) throw Error();
        }
        send(result);
        break;
      }
      if (message.retried) throw Error();
      send({ waiting: true });
      await login.bringToFront();
      await login.goto(config.url, { waitUntil: 'domcontentloaded' });
      await login.locator('css=' + config.marker).first().waitFor({ state: 'attached', timeout: 600000 });
      if (new URL(login.url()).origin !== url.origin) throw Error();
      await login.goto('about:blank');
      send({ waiting: false });
      message.retried = true;
    }
  }
} catch {
  send({ stopped: true });
} finally {
  await browser?.close();
  input.close();
}
