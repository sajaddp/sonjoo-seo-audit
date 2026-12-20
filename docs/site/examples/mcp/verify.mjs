import assert from 'node:assert/strict';
import { dirname, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { Client } from '@modelcontextprotocol/client';
import { StdioClientTransport } from '@modelcontextprotocol/client/stdio';
import { Client as LegacyClient } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport as LegacyTransport } from '@modelcontextprotocol/sdk/client/stdio.js';

const [command, origin, configPath] = process.argv.slice(2);
const workspace = dirname(configPath);
const titleRule = 'core-title-present';
const titleUrl = new URL('/healthy?remove-title=1', origin).href;
const crawlUrl = new URL('/crawl-branch/', origin).href;
const modernVersion = '2026-07-28';
const clientInfo = { name: 'sonjoo-mcp-test', version: '1.0.0' };
const requestOptions = { timeout: 15_000 };

async function audit(call, arguments_) {
  let state = await call('audit_url', arguments_);
  const deadline = performance.now() + 20_000;
  while (state.state === 'running' && performance.now() < deadline) {
    await delay(75);
    state = await call('audit_status', { runId: state.runId });
  }
  assert.equal(state.state, 'completed', JSON.stringify(state));
  return state;
}

const modes = [
  { name: 'typescript-v1', client: new LegacyClient(clientInfo), Transport: LegacyTransport },
  {
    name: 'typescript-auto',
    client: new Client(clientInfo, { versionNegotiation: { mode: 'auto' } }),
    Transport: StdioClientTransport,
  },
  {
    name: 'typescript-modern',
    client: new Client(clientInfo, { versionNegotiation: { mode: { pin: modernVersion } } }),
    Transport: StdioClientTransport,
  },
];

for (const { name, client, Transport } of modes) {
  const legacy = client instanceof LegacyClient;
  const connection = new Transport({
    command,
    args: ['mcp', '--allow-host', new URL(origin).host, '--config', configPath],
    cwd: workspace,
    env: { SONJOO_HOME: join(workspace, name), NO_PROXY: '127.0.0.1', no_proxy: '127.0.0.1' },
  });

  try {
    await client.connect(connection, requestOptions);
    assert.equal(client.getServerVersion()?.name, 'sonjoo');
    if (legacy) {
      await client.ping(requestOptions);
    } else {
      assert.equal(client.getProtocolEra(), 'modern');
      assert.equal(client.getNegotiatedProtocolVersion(), modernVersion);
      assert.ok(client.getDiscoverResult());
    }
    const { tools } = await client.listTools(undefined, requestOptions);
    const catalog = new Map(tools.map((tool) => [tool.name, tool]));
    for (const tool of ['audit_url', 'audit_status', 'get_audit', 'get_findings', 'get_rule_pages', 'list_audits', 'list_rules']) {
      assert.equal(catalog.get(tool)?.outputSchema?.type, 'object', `Missing MCP output schema: ${tool}`);
    }

    function invoke(tool, arguments_) {
      const params = { name: tool, arguments: arguments_ };
      return legacy
        ? client.callTool(params, undefined, requestOptions)
        : client.callTool(params, requestOptions);
    }

    async function call(tool, arguments_) {
      const result = await invoke(tool, arguments_);
      assert.ok(!result.isError, JSON.stringify(result));
      const text = result.content.find((part) => part.type === 'text');
      const parsed = JSON.parse(text.text);
      assert.deepEqual(result.structuredContent, Array.isArray(parsed) ? { items: parsed } : parsed);
      return result.structuredContent;
    }

    const { summary } = await audit(call, { url: titleUrl, categories: ['core'], save: true });
    assert.ok(summary.auditId);
    const { findings } = await call('get_findings', { id: summary.auditId, ruleId: titleRule });
    assert.ok(findings.some(({ ruleId, status, pages }) => ruleId === titleRule && status === 'fail' && pages.includes(titleUrl)));

    if (name === 'typescript-modern') {
      const report = await invoke('get_audit', { id: summary.auditId });
      assert.ok(!report.isError, JSON.stringify(report));
      assert.match(report.structuredContent.report, /^<seo-audit /);
      assert.equal(report.content.find((part) => part.type === 'text').text, report.structuredContent.report);

      const search = await call('list_rules', { query: 'title' });
      assert.ok(search.items.some(({ id }) => id === titleRule));
      assert.ok(search.items.every(({ id, name }) => /title/i.test(id) || /title/i.test(name)));

      const unsaved = await audit(call, { url: titleUrl, categories: ['core'], save: false });
      assert.equal(unsaved.summary.auditId, null);
      const { pages, total } = await call('get_rule_pages', { runId: unsaved.runId, ruleId: titleRule, limit: 1 });
      assert.equal(total, 1);
      assert.equal(pages[0].pageUrl, titleUrl);
      assert.equal(pages[0].status, 'fail');
      assert.equal(pages[0].details.found, false);
      const grouped = await call('get_findings', { runId: unsaved.runId, ruleId: titleRule });
      assert.deepEqual(grouped.findings, findings);
      const { items } = await call('list_audits', {});
      assert.deepEqual(items.map(({ auditId }) => auditId), [summary.auditId]);

      const crawl = { url: crawlUrl, crawl: true, categories: ['core'], save: false };
      for (const maxPages of [0, -1, 1.5, 1e30]) {
        const invalid = await invoke('audit_url', { ...crawl, maxPages });
        assert.equal(invalid.isError, true);
        assert.equal(JSON.parse(invalid.content[0].text).code, 'invalid-arguments');
      }
      const configured = await audit(call, crawl);
      assert.equal(configured.summary.pages, 1);

      const expired = await invoke('get_findings', { runId: unsaved.runId, ruleId: titleRule });
      assert.equal(expired.isError, true);
      assert.equal(JSON.parse(expired.content.find((part) => part.type === 'text').text).code, 'run-result-expired');

      const overridden = await audit(call, { ...crawl, maxPages: 2 });
      assert.equal(overridden.summary.pages, 2);
      assert.equal(overridden.diagnostics.maxPages, 2);
      assert.equal(overridden.diagnostics.stopReason, 'page-limit');
      const large = await audit(call, { ...crawl, maxPages: 5_000_000, discoverSitemaps: false });
      assert.equal(large.diagnostics.maxPages, 5_000_000);
      assert.equal(large.summary.pages, 3);
      assert.equal(large.diagnostics.stopReason, 'frontier-exhausted');
    }
    console.log(`${name}: connection, tool discovery and audit results passed`);
  } finally {
    await client.close();
  }
}
