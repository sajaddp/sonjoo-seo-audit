---
title: Connect Sonjoo with MCP
description: Register Sonjoo as a local stdio MCP server, start an audit, poll its run ID, and read saved findings.
---

Register `sonjoo mcp` as a local **stdio** server to give a compatible Model Context Protocol client access to Sonjoo tools. The command reads JSON-RPC on standard input and writes responses to standard output. Configure it in your MCP client separately from the [local HTTP API](/sonjoo-seo-audit/api/quickstart/).

## Register the local executable

Install [Sonjoo](/sonjoo-seo-audit/start/install/), confirm it is on the client's `PATH`, and add this command and argument to your client's stdio configuration.

```json
{
  "command": "sonjoo",
  "args": ["mcp"]
}
```

Use the absolute executable path if your client does not inherit your terminal's `PATH`. Use `--config` with an explicit TOML path when the client launches the process from another directory and you need particular project settings.

## Run an audit and get its findings

1. Call `audit_url` with an absolute HTTP or HTTPS URL. For a crawl, also set `crawl: true` and a bounded `maxPages` and `maxDurationS`.
2. Read the returned `runId` and call `audit_status` until `state` is `completed`, `failed`, or `cancelled`. Use a client-side timeout. Inspect `summary.coverage` and `summary.completionState` where present.
3. If a completed run returned `summary.auditId`, pass that ID as `id` to `get_findings`. Filter by `ruleId` or `url` and follow pagination when needed.

If a run completed with no `auditId`, use the summary for the evidence it provides. Saved findings require a saved audit. The project's `[output].save` setting determines whether MCP attempts to save the report.

To practice with the [local fixture](/sonjoo-seo-audit/start/first-audit/), allow just its address in the MCP server arguments.

<!-- docs-test:mcp-local-server -->
~~~json
{
  "command": "sonjoo",
  "args": ["mcp", "--allow-host", "127.0.0.1:18765"]
}
~~~

Use these arguments for `audit_url`.

<!-- docs-test:mcp-title-audit -->
~~~json
{
  "url": "http://127.0.0.1:18765/healthy?remove-title=1",
  "categories": ["core"],
  "maxDurationS": 30
}
~~~

After the audit completes and saves, call `get_findings` with the audit ID from the summary and `ruleId: "core-title-present"`. The finding should have status `fail` and evidence that the title was absent.

## Diagnose common MCP errors

| Signal | What to do |
| --- | --- |
| `busy` | Poll the existing run or cancel that run if you initiated it. Start the next audit after it finishes. |
| `private-address` | For a trusted local fixture, register the exact host and port with `--allow-host`. |
| `run-not-found` | Check whether the server restarted. In-memory run IDs expire at server exit. Use `list_audits` to find a saved audit. |
| `audit-not-found` | Pass a saved audit ID from `summary.auditId` or `list_audits`. |

The [MCP tool definitions](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/assets/mcp/tools.json) specify the supported inputs.
