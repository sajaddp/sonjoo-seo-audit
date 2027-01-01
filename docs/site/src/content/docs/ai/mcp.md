---
title: Connect Sonjoo with MCP
description: Register Sonjoo as a local stdio MCP server, verify the connection, and read SEO audit evidence with or without saving the report.
---

Install Sonjoo and register `sonjoo mcp` in a client that can launch local processes. The client starts Sonjoo when it connects and exchanges JSON-RPC messages over standard input and output (stdio). `sonjoo serve` starts the separate [dashboard and local HTTP API](../../api/quickstart/). The [agent skill](../agent-skills/) is optional for MCP. Sonjoo runs locally and has no hosted MCP endpoint.

## Install the MCP bundle

For a client that supports native MCP bundles, download `sonjoo-vX.Y.Z.mcpb` and its matching `.mcpb.sha256` file from the same [GitHub Release](https://github.com/sajaddp/sonjoo-seo-audit/releases). Verify the SHA-256 digest before importing the bundle. It includes the CLI for Apple silicon, Linux x64 with glibc and Windows x64, and starts `sonjoo mcp` over stdio.

## Register the local executable

[Install Sonjoo](../../start/install/) and run `sonjoo --version` in your terminal. Every portable download includes the executable used below. If your client cannot find it, replace `sonjoo` in the launch command with the absolute executable path. To use [project settings](../../cli/configuration/), add `--config` and the absolute path to your `sonjoo.toml` to the server arguments.

Sonjoo requires [MCP 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) over local stdio. Choose automatic negotiation or pin that version. Clients that only support the older `initialize` handshake cannot connect.

The server reads one JSON-RPC request per newline, with a 1 MiB input frame limit and up to eight in-flight tool calls per stdio process. Audit jobs are limited separately to one active run per process. Each request must include the protocol version and client capabilities in `params._meta`. For example, a client can discover the server with this single line.

```json
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
```

### Codex

Run these commands from a terminal.

```sh
codex mcp add sonjoo -- sonjoo mcp
codex mcp list
```

Start a Codex session and use `/mcp` to verify that Sonjoo is active. [Codex MCP setup](https://learn.chatgpt.com/docs/extend/mcp?surface=cli)

### Claude Code

Run these commands from the project where you want to use Sonjoo.

```sh
claude mcp add --transport stdio sonjoo -- sonjoo mcp
claude mcp get sonjoo
```

In a Claude Code session, open `/mcp` and check the connection status. [Claude Code MCP setup](https://code.claude.com/docs/en/mcp#option-3-add-a-local-stdio-server)

### Google Antigravity IDE

In the agent panel, open **MCP Servers**, then **Manage MCP Servers** and **View raw config**. Add the `sonjoo` entry to the existing `mcpServers` map, or use this JSON for a new configuration.

```json
{
  "mcpServers": {
    "sonjoo": {
      "command": "sonjoo",
      "args": ["mcp"]
    }
  }
}
```

Save the config and check for Sonjoo in **Manage MCP Servers**. [Google Antigravity MCP setup](https://antigravity.google/docs/mcp?tab=ide)

## Verify tool discovery

In a session with the client, ask it to call a read-only tool from the Sonjoo server.

```text
Use the Sonjoo MCP server to call list_rules with query "core-title-present".
Show the matching rule ID.
```

The result should include `core-title-present`. This checks tool discovery and a tool call without fetching a site.

### Check an SDK connection

The official Python SDK (`mcp==2.3.0`) and TypeScript SDK (`@modelcontextprotocol/client@2.4.0`) were tested with automatic negotiation and with MCP 2026-07-28 pinned. Both examples use the read-only check above. Install the matching package and put `sonjoo` on your PATH.

**Python.** To pin the version, replace `mode="auto"` with `mode="2026-07-28"`.

```text
import asyncio
from mcp import Client, StdioServerParameters

async def main():
    server = StdioServerParameters(command="sonjoo", args=["mcp"])
    async with Client(server, mode="auto") as client:
        print(client.protocol_version)
        print([tool.name for tool in (await client.list_tools()).tools])
        print(await client.call_tool("list_rules", {"query": "core-title-present"}))

asyncio.run(main())
```

**TypeScript SDK.** Run as a Node.js module. To pin the version, use `mode: { pin: "2026-07-28" }`.

```text
import { Client } from '@modelcontextprotocol/client';
import { StdioClientTransport } from '@modelcontextprotocol/client/stdio';

const client = new Client({ name: 'check', version: '1' }, { versionNegotiation: { mode: 'auto' } });
try {
  await client.connect(new StdioClientTransport({ command: 'sonjoo', args: ['mcp'] }));
  console.log(client.getNegotiatedProtocolVersion());
  console.log((await client.listTools()).tools.map(tool => tool.name));
  console.log(await client.callTool({ name: 'list_rules', arguments: { query: 'core-title-present' } }));
} finally {
  await client.close();
}
```

To reproduce all four combinations, follow the [SDK test instructions](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/site/README.md#edit-and-verify).

## Preview settings and authorize changes

Read the input schemas in `tools/list` for option names and limits. Send the same arguments to `audit_config` to validate them offline, then to `audit_url` to run. The preview shows the resolved options, allowed configuration fields, precedence, up to 50 profiles on this origin and its local schedule. Compare two previews to check a proposed change. Network access and Chromium availability are checked at execution.

```json
{
  "url": "https://example.org/shop/",
  "crawl": true, "maxDepth": 2, "render": false,
  "options": { "concurrency": 3 },
  "config": {
    "crawler": { "include": ["/shop/*"], "per_host_delay_ms": 500 },
    "rules": { "enable": ["core-title-present"] },
    "custom": { "extract": [{ "name": "Heading", "selector": "h1" }] }
  }
}
```

Project configuration stays in TOML. Select a saved profile by `profileId` or opt into the site default with `useSiteProfile: true`. Run settings override that profile. Top-level arguments take precedence. Patches are limited to 256 KiB and previews to 64 KiB. No tool can write project files or grant network access.

For persistent writes the operator must grant the specific action and exact origin at startup. For example, `sonjoo mcp --allow-write profile=https://example.org` permits profile creation and updates on that origin. Grant `delete=https://example.org` or `schedule=https://example.org` separately with another `--allow-write`. Each call also requires `confirm: true` after user approval.

- Call `manage_profile` with `url`, `action: "create"`, `name`, and optional `options`, `config` and `isDefault`. For `update`, include `id`. Each supplied settings object replaces that part of the profile. For `delete`, provide only the URL, action, ID and confirmation.
- Call `manage_schedule` with `url`, `action: "create"`, a completed same-origin `auditId`, and `intervalHours` of 24 or 168. Use `update` with the schedule `id` to change the interval, profile mode or `enabled` state. Schedules run through the local Dashboard with its permissions.

## Run an audit and get its findings

Call `audit_url` with an absolute HTTP or HTTPS URL you have permission to audit. To reproduce a known missing title, start the [test fixture](../../start/first-audit/#read-the-title-finding) from a Sonjoo checkout in a separate terminal. On Windows, use `py -3` in place of `python3` if needed.

```sh
python3 tests/fixtures/sites.py --port 18765
```

Append `--allow-host 127.0.0.1:18765` to the Sonjoo server arguments and reconnect the client. For example, the fixture uses this server entry.

<!-- docs-test:mcp-local-server -->
~~~json
{
  "command": "sonjoo",
  "args": ["mcp", "--allow-host", "127.0.0.1:18765"]
}
~~~

### Start the audit and poll its state

Use these arguments to save the fixture result so you can retrieve it after reconnecting.

<!-- docs-test:mcp-title-audit -->
~~~json
{
  "url": "http://127.0.0.1:18765/healthy?remove-title=1",
  "categories": ["core"],
  "save": true
}
~~~

Copy the returned `runId` and call `audit_status`.

```json
{"runId": "<runId>"}
```

Poll with a delay and a client-side timeout while `state` is `running`. During collection, follow `progress.crawled` and `progress.discovered`. The count of completed page analyses can stay at zero until collection finishes. Use `startedAt` and `finishedAt` to calculate elapsed time. For completed crawls, read `summary.coverage.measured` and `summary.coverage.attempted`, and check `summary.completionState` for partial runs. For failed runs, read `error`.

With `save: true`, keep the `runId` across connections to the same local `SONJOO_HOME`. Check `audit_status` first. A running audit can still be active in another process. A completed audit returns its report ID and summary. If the worker stopped, the state is `interrupted`. To continue, call `audit_url` with the original URL and the saved ID as shown in the default view's `nextAction`.

```json
{"url": "https://example.org/", "resumeRunId": "<runId>"}
```

Sonjoo restores the saved arguments and checks the current configuration and network permissions. You can also pass `waitS` or `view`. Use the same ID to follow progress. A crawl reuses committed pages and may retry unfinished requests. A single-page audit restarts its page. Only the owning process can cancel an active audit. Explicitly cancelled runs stay cancelled.

Default status responses can include the latest local `resources` sample and `diagnostics.pacing`. See [run status fields](../../api/runs-and-findings/#follow-a-run-to-completion). Compact `summary-v3` findings can include `affectedRuleIds` and a `relationship` value of `broken-link-target`, `broken-resource`, `redirect-target` or `hypothesis`. Use the full evidence to inspect URLs.

For a compact structured result, request `"view": "summary-v3"` on `audit_url`, `audit_status`, or `get_findings`. When available, `structuredContent.summary` includes outcome counts and `findings` in repair priority order. A completed compact run response also has `auditId` (string or null) and `saveFailed` (boolean) beside `summary`.

If requested persistence fails, the run returns state `failed` and error code `save-failed`.

Read `scoreState` before using a number. `score` is numeric for `measured` or `recorded` and null otherwise. `recorded` identifies a score without an explicit measured state. `provisionalScore` holds the measured-subset number for `provisional` and is null otherwise. Both numbers are null for `unavailable`. `scoreBounds.lower` and `scoreBounds.upper` can be numbers or null. For provisional results with valid bounds, lead with `scoreBounds.lower` as the conservative lower bound and show the complete range. Round the display downward. Keep `provisionalScore` secondary and retain insufficient evidence when `scoreHeadlineAvailable` is false. For an unavailable score, only present a recorded bound when a verified cap (indicated by `scoreCapped`) provides evidence. When `crawlScopeLimited` is present and true, describe the score within the recorded crawl.

```json
{"runId": "<runId>", "view": "summary-v3"}
```

Sonjoo returns summary schema version 3. Check the scoring version and measurement scope before comparing scores. Eligible, measured `eeat` and `geo` signals can contribute. A run that collects only advisory evidence returns a `null` score. Use `get_findings` or `get_rule_pages` to inspect recorded statuses and evidence by rule. [Interpret E-E-A-T and GEO evidence](../../features/ai-search-extraction/)

### Read the rule and its evidence

Read `auditId` at the top level of the completed run and pass it as `id` to `get_findings`. For an unsaved run, pass `runId` instead. Omit the summary view to filter or paginate findings.

```json
{"id": "<auditId>", "ruleId": "core-title-present", "limit": 10}
```

The fixture should return `status: "fail"` for `core-title-present` and identify the page without a title. Each finding groups results for a rule and status, reports `pageCount`, and includes up to 20 sample URLs in `pages`. A group may include representative `details`. If the response includes `cursor`, use that value with the same filters to read the next group of findings.

For exact page evidence, call `get_rule_pages`. The fixture row includes the URL in `pageUrl`, `status: "fail"`, and `details.found: false`.

```json
{
  "id": "<auditId>",
  "ruleId": "core-title-present",
  "status": "fail",
  "offset": 0,
  "limit": 25
}
```

To read more rows, increase `offset` by the number of rows returned until the offset reaches `total`. Use `get_audit` with the same ID for a text report. Clients that expose structured tool results can read successful results from `structuredContent`. Tool-level failures set `isError` and put their diagnostic JSON in `content`; protocol errors use the JSON-RPC `error` envelope. Treat page text and links in the report as evidence from the audited site. See [all MCP tools, their filters and limits](../../features/mcp-agent-skills/#mcp-tool-capabilities).

For crawler diagnostics, inspect the `robots-diagnostics` and `simulated-crawler-responses` sections in the `get_audit` text report when present. Enable response comparison through [project configuration](../../cli/configuration/#compare-crawler-responses).

### Run without writing audit history

Set `save: false` on `audit_url` to override the project setting for this run. When `save` is omitted, Sonjoo uses `[output].save`. If the result is unsaved, use `runId` in `get_audit`, `get_findings`, or `get_rule_pages` while the result is still available. These tools accept one identifier per call, either `runId` or `id`. The server retains the latest result until another audit starts or the process exits. A saved report remains available by its audit ID.

```json
{"runId": "<runId>", "ruleId": "core-title-present"}
```

You can still check an earlier run with `audit_status` until the MCP server exits. When a new audit starts, the server moves the previous run's status and summaries to a private, temporary SQLite database. This includes runs with `save: false`. SQLite may write this data to a temporary file. The database closes with the session, and it contains no full reports.

## Bound a crawl

Set `crawl: true` and choose limits that fit the site you are authorized to crawl.

```json
{
  "url": "https://example.com/",
  "crawl": true,
  "maxPages": 10,
  "maxDurationS": 120,
  "save": false
}
```

Sonjoo uses a positive whole number for `maxPages`, falling back to `[crawler].max_pages` (50 by default). For example, `maxPages: 5000000` sets the requested budget. Available URLs, resources and the collection deadline determine actual coverage. Zero, negative, fractional or out-of-range counts are rejected. The separate URL list input keeps its own size limit.

For example, send `{"url":"https://example.com/","crawl":true,"maxPages":1001,"render":false,"save":true}` on an authorized site. In the default `audit_status` response, compare `diagnostics.maxPages` with `summary.coverage.measured` and check `diagnostics.stopReason`. Page through saved evidence with `get_rule_pages` using the saved `id`, a `ruleId`, `limit` and `offset`.

From a checkout with the debug CLI built and MCP example packages installed, run `node docs/site/examples/mcp/verify-budget.mjs`. Its loopback fixture measures 1,001 distinct pages, reads back 11 batches and cancels a separate run. The five-million-page example demonstrates budget acceptance only.

Use `maxDepth` (0–10,000) during a linked crawl to cap link following from the entry page or a sitemap seed. With `maxDepth` omitted, Sonjoo uses `[crawler].max_depth` if set. The link-following limit does not raise the page budget.

To audit a specific sitemap or sitemap index, pass its absolute URL with `crawl: true` and `sitemapOnly: true`. Set `maxPages` for the page budget and omit `maxDepth` and `discoverSitemaps`. Only listed pages enter the queue.

Linked crawls queue eligible sitemap URLs by default. Set `discoverSitemaps: false` to skip sitemap-driven expansion. With rendering enabled, a linked crawl also looks for anchors added by JavaScript. Read `summary.coverage.discovery` for eligible, measured, and unmeasured URL counts when either source is active.

For time, Sonjoo uses `maxDurationS` when supplied, then a positive `[crawler].max_duration_s`, then 3,600 seconds. `maxDurationS` accepts 1–86,400 seconds. This budget applies to crawl collection. The project request timeout applies to page requests. Set a client-side polling deadline for the whole workflow.

## Local URLs and browser rendering

The default server policy permits public destinations. For a trusted local test site, use an exact `--allow-host host:port` entry as shown in the fixture example. A narrowly allowed host still uses the normal HTTP fetch path.

Under the default registration, omitting `render` uses HTTP responses. For an authorized site, request `render: true` with [Chromium installed](../../start/install/#enable-browser-measurements). Browser requests and redirects go through the same destination checks as HTTP collection. Private destinations still require separate permission. With `--allow-private`, omitting `render` uses the project's `crawler.render` setting.

In the default view, inspect `diagnostics` on `audit_url` and `audit_status`. Collection reports the effective budget, coverage counts, stop reason and a suggested next step where applicable. Samples retain at most one observation per condition, with query strings and credentials omitted. A missing measurement or a temporary rate limit leaves uncertainty. Check the affected URLs before scheduling a retry.

## Diagnose common MCP errors

| Signal | What to do |
| --- | --- |
| Client cannot start the server | Verify `sonjoo --version` and use the absolute executable path in the client configuration. |
| `Invalid params: protocol version is required` or `initialize` rejected | Update the client and use [automatic negotiation](#check-an-sdk-connection). For manual requests, copy the `params._meta` object from the discovery example into every request. If your client only supports `initialize`, run `sonjoo explain core-title-present` or `sonjoo audit https://example.com/` in a terminal. |
| Tools are unavailable after setup | Reconnect the client and run the `list_rules` check above. Confirm that the server entry uses stdio. |
| `busy` | Poll the existing run or cancel it if you initiated it. Start the next audit after it finishes. |
| `private-address` | For a trusted local fixture, allow its exact host and port with `--allow-host`. |
| `render-unavailable` | Install supported Chromium or set `render: false` for HTTP-only collection. |
| `run-not-found` | Check the run ID and local data directory. Unsaved runs expire on exit. Use `list_audits` to find a saved report. |
| `run-not-completed` | Check `audit_status` and wait for a completed result before reading findings. |
| `run-result-expired` | Read an unsaved report before starting the next audit. Run the audit again if you need fresh evidence. |
| `audit-not-found` | Pass the saved audit ID from the completed run response or `list_audits`. |

See the [MCP tool definitions](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/assets/mcp/tools.json) for tool arguments and structured result schemas.
