// DevTools' browser proxy rejects direct traffic. Only the parent can fetch responses.
import { createInterface } from 'node:readline';
import puppeteer from 'puppeteer-core';
import lighthouse from 'lighthouse';
import desktop from 'lighthouse/core/config/desktop-config.js';

const lines = createInterface({ input: process.stdin });
const send = (value) => process.stdout.write(JSON.stringify(value) + '\n');
const answers = new Map();
let id = 0;
lines.on('line', (line) => {
  const msg = JSON.parse(line);
  if (msg.id != null) {
    answers.get(msg.id)?.(msg);
    answers.delete(msg.id);
  } else run(msg).catch(() => process.exit(1));
});

async function run({ endpoint, url, device }) {
  if (!endpoint) {
    send({ runtime: process.version });
    return;
  }
  const browser = await puppeteer.connect({ browserWSEndpoint: endpoint });
  const page = await browser.newPage();
  await page.setRequestInterception(true);
  await page.setBypassServiceWorker(true);
  page.on('request', async (request) => {
    try {
      if (request.method() !== 'GET' || request.url().length > 8192) return await request.abort();
      const seq = ++id;
      const response = await new Promise((resolve) => {
        answers.set(seq, resolve);
        send({
          id: seq,
          url: request.url(),
          navigation: request.isNavigationRequest(),
          agent: request.headers()['user-agent'],
        });
      });
      if (!response.status) return await request.abort();
      await request.respond({
        status: response.status,
        headers: response.headers,
        body: Buffer.from(response.body, 'base64'),
      });
    } catch {
      /* A cancelled navigation may already have disposed this target. */
    }
  });
  const { lhr } = await lighthouse(
    url,
    { logLevel: 'silent', output: 'json', maxWaitForLoad: 30000 },
    device === 'desktop' ? desktop : undefined,
    page
  );
  const { requestedUrl, finalUrl, fetchTime, lighthouseVersion, runtimeError } = lhr;
  send({
    result: {
      requestedUrl,
      finalUrl,
      fetchTime,
      lighthouseVersion,
      runtimeError,
      categories: Object.fromEntries(Object.entries(lhr.categories).map(([k, v]) => [k, { score: v.score }])),
      audits: Object.fromEntries(Object.entries(lhr.audits).map(([k, v]) => [k, { numericValue: v.numericValue }])),
    },
    runtime: process.version,
    browser: await browser.version(),
  });
}
