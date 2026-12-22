---
title: Sonjoo MCP tools and agent skills
description: Discover all Sonjoo MCP tools, retained and saved report workflows, and ways to install the sonjoo-audit skill for coding agents.
---

Sonjoo supports two complementary integrations for AI assistants. The local MCP server exposes structured audit tools. The `sonjoo-audit` skill gives compatible coding agents a workflow for choosing scope, running the CLI or MCP, and citing evidence from reports. Both start from an authorized URL or a supplied report.

## Run the MCP server through standard input and output

Configure your client to launch `sonjoo mcp`. It exchanges JSON-RPC messages over stdio. Every desktop installer includes this command, and a portable executable works as well. Use the absolute executable path if the client has a different `PATH`. Pass `--config /path/to/sonjoo.toml` for project settings. A dashboard process is not required. [Setup for Codex, Claude Code, and Antigravity](../../ai/mcp/#register-the-local-executable)

Use a local client that supports MCP `2026-07-28` over stdio. Each request carries its own protocol metadata. Compatible clients can install the local server from the MCP bundle included in GitHub Releases. Sonjoo has no hosted MCP endpoint. [Protocol and client setup](../../ai/mcp/)

## MCP tool capabilities

| Tool | What it does | Inputs and scope |
| --- | --- | --- |
| `log_import` | [Import local access logs](../log-import/), save a URL dataset, poll status or cancel. | Requires an operator-selected `SONJOO_LOG_PROJECT` and inbox files. |
| `log_coverage` | Compare selected periods and [URL datasets](../log-activity/#url-datasets-and-coverage). | Masked, scoped to `SONJOO_LOG_PROJECT`. Importing a saved audit requires `SONJOO_LOG_AUDIT`. |
| `log_crawlers` | Read [crawler activity](../log-activity/#crawler-activity) by product, IP, path, directory, source, status, day, hour or request. | Masked, scoped to `SONJOO_LOG_PROJECT`. Downloads require both `SONJOO_LOG_VERIFY=1` and `query.verify`. |
| `audit_config` | Validates and previews the effective run offline. | Same arguments as `audit_url`. |
| `manage_profile` | Creates, updates or deletes a site profile. | Requires an operator grant for the action and origin plus confirmation. |
| `manage_schedule` | Creates or updates a local schedule. | Requires a schedule grant for the origin plus confirmation. |
| `audit_url` | Starts an audit or resumes an interrupted saved run. | To resume, pass the original `url` and `resumeRunId`. For a new audit, supply `url`. Optional fields include `crawl`, `discoverSitemaps`, `maxPages`, `maxDepth`, `maxDurationS`, `categories`, `respectCrawlDelay`, `render`, `save`, and `waitS` (up to 25 seconds). |
| `audit_status` | Reports run state, errors, and the summary on completion. | Poll with a delay and a deadline. Saved runs keep their `runId` across local connections. Resume only when `state` is `interrupted`. |
| `cancel_run` | Requests cancellation of the active run in this process. | Supply `runId` and read the subsequent state to confirm the outcome. |
| `list_audits` | Lists saved local audits. | Optional domain filter and `limit` of 1–100 (default 20). Use the returned `auditId` to reopen the report. |
| `get_audit` | Returns an AI-readable text report. | Supply a saved `id` or a retained `runId`. Optional `maxFindings` accepts 1–500 (default 50). |
| `get_findings` | Returns grouped, paginated findings with counts and up to 20 sample URLs per group. | Supply `id` or `runId`, then filter by rule, URL, or status (`fail`, `warn`, or `not-measured`). Continue with the returned cursor and the same filters. `limit` accepts 1–200 (default 50). |
| `get_rule_pages` | Returns exact per-URL rows for one rule. | Supply `ruleId` and either `id` or `runId`. Set `url` for an exact match. `status` accepts `pass`, `warn`, `fail`, `not-measured`, or `issues` for non-advisory warnings and failures. `limit` accepts 1–200 (default 100) and `offset` accepts 0–1,000,000 (default 0). |
| `compare_audits` | Compares two saved audits. | Supply the current audit ID as `a` and the baseline as `b`. Check comparable profiles before interpreting a score change. |
| `list_rules` | Searches the rule catalog by category or a query. | Call this without fetching a site to verify MCP tool discovery. |
| `explain_rule` | Describes a rule and its configuration. | Supply a stable `ruleId`, for example `core-title-present`. |

[Tool argument and result schemas](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/assets/mcp/tools.json) · [Rule catalog](../rules/)

For one-off work pass `save: false` and use `runId` to read the most recent completed result before another run starts or the MCP process exits. Use a saved audit ID for durable follow-up. Omit `save` to use the effective project setting. A group's sample can omit affected URLs. Use `get_rule_pages` when you need to cite exact per-page evidence, and check measured coverage before drawing conclusions. [MCP run and findings example](../../ai/mcp/#run-an-audit-and-get-its-findings)

## Bound requests and choose when to render

MCP accepts at most one active audit per server process. Supply a positive integer page budget. With `maxPages` omitted it uses the project configuration (50 by default). `maxDurationS` accepts 1–86,400 seconds and falls back to a positive configured duration or 3,600 seconds. Set both bounds explicitly for unattended tasks. The crawl collection deadline is separate from the client's polling deadline. The `audit_url` schema does not include a URL list or a local answer question. To use those modes, [choose another interface](../).

Linked crawls include eligible XML sitemap URLs by default. Set `discoverSitemaps: false` to skip expansion. Under the default policy, set `render: true` to collect eligible links through Chromium. Inspect `diagnostics` in the default view for coverage, stop reasons and recommended actions.

MCP permits public destinations by default. For an authorized local fixture, allow the exact host and port with `--allow-host`. The same destination policy governs the browser. Review the [MCP network policy](../../ai/mcp/#local-urls-and-browser-rendering) before granting broader access.

## Install and use the Sonjoo agent skill

Install `sonjoo-audit` through `npx skills` for Codex, Claude Code or Google Antigravity, or use the Sonjoo plugin from the Codex or Claude Code marketplace. The package can also be copied from a local checkout. The `npx` setup requires a compatible Node.js version. The skill package supplies instructions, so separately install the CLI or configure the MCP executable when you want to run a new audit. [Install and verify the agent skill](../../ai/agent-skills/)

Ask for a single-page check, a bounded crawl, or review of an existing exported report. The skill defaults to a single page and unsaved history unless the request says otherwise. It selects evidence by rule ID and URL, distinguishes warnings from unmeasured findings, and asks for source evidence when AI citations or actual search performance are at issue. [Review an existing report](../../ai/review-reports/)
