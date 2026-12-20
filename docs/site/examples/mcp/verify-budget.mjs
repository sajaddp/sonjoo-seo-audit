// Opt-in end-to-end check using only an isolated loopback site and temporary history.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { Client } from '@modelcontextprotocol/client';
import { StdioClientTransport } from '@modelcontextprotocol/client/stdio';

const count = 1001;
const site = createServer((req, res) => {
  const match = /^\/page\/(\d+)$/.exec(req.url);
  if (!match) return res.writeHead(404).end();
  const index = Number(match[1]);
  const links = [2 * index, 2 * index + 1].map(n => `<a href="/page/${n}">Page ${n}</a>`).join('');
  res.writeHead(200, { 'Content-Type': 'text/html' }).end(`<title>Page ${index}</title><main>${links}</main>`);
});
const home = await mkdtemp(join(tmpdir(), 'sonjoo-budget-'));
const client = new Client({ name: 'sonjoo-budget-test', version: '1.0.0' }, {
  versionNegotiation: { mode: { pin: '2026-07-28' } },
});
async function call(name, args) {
  const reply = await client.callTool({ name, arguments: args }, { timeout: 30000 });
  assert.ok(!reply.isError, JSON.stringify(reply));
  return reply.structuredContent;
}
try {
  site.listen(0, '127.0.0.1');
  await once(site, 'listening');
  const host = `127.0.0.1:${site.address().port}`;
  const config = join(home, 'sonjoo.toml');
  await writeFile(config, `[crawler]
max_pages = ${count}
delay_ms = 0
per_host_delay_ms = 0
[rules]
enable = ["core-title-present"]
`);
  await client.connect(new StdioClientTransport({
    command: resolve(process.argv[2] ?? 'target/debug/sonjoo'),
    args: ['mcp', '--allow-host', host, '--config', config],
    cwd: home, env: { SONJOO_HOME: home, NO_PROXY: '127.0.0.1' },
  }));
  const args = { url: `http://${host}/page/1`, crawl: true, render: false, discoverSitemaps: false, save: true };
  let run = await call('audit_url', args);
  const deadline = Date.now() + 300000;
  let observedProgress = false;
  while (run.state === 'running' && Date.now() < deadline) {
    await delay(200);
    run = await call('audit_status', { runId: run.runId });
    assert.equal(run.diagnostics.maxPages, count);
    if (run.state === 'running' && (run.progress.crawled > 0 || run.progress.pagesCompleted > 0)) observedProgress = true;
  }
  assert.equal(run.state, 'completed', JSON.stringify(run));
  assert.ok(observedProgress);
  assert.equal(run.diagnostics.stopReason, 'page-limit');
  assert.equal(run.summary.coverage.measured, count);
  const id = run.auditId;
  assert.ok(id && (await call('list_audits', {})).items.some(row => row.auditId === id));
  const next = await call('audit_url', { ...args, maxPages: 10001, save: false });
  assert.equal(next.diagnostics.maxPages, 10001);
  const cancelled = await call('cancel_run', { runId: next.runId });
  assert.equal(cancelled.state, 'cancelled');
  const urls = new Set();
  for (let offset = 0; offset < count; offset += 100) {
    const { pages, total } = await call('get_rule_pages', { id, ruleId: 'core-title-present', offset, limit: 100 });
    assert.equal(total, count);
    assert.equal(pages.length, Math.min(100, count - offset));
    for (const page of pages) {
      assert.equal(page.status, 'pass');
      urls.add(page.pageUrl);
    }
  }
  assert.equal(urls.size, count);
  console.log(`Verified progress, cancellation and ${urls.size} distinct saved pages across 11 requests.`);
} finally {
  await client.close();
  site.close();
  await rm(home, { recursive: true, force: true });
}
