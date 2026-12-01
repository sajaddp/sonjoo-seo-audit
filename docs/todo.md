# Sonjoo TODO

## P1 — SEO audit and reporting enhancements

- [ ] Add an interactive site architecture view backed by the existing Crawl
  Explorer inventory and internal links. Show crawl depth, indexability, HTTP
  status and orphan candidates with filters and URL drill-down. Keep large
  graphs responsive through bounded views, and distinguish unmeasured URLs
  from confirmed issues.
- [x] Add client-ready PDF and filterable Excel exports for saved and retained
  audits, filtered page inventories, and individual issues. Include executive
  summaries, prioritized findings, coverage limits, and optional agency and
  client branding in the report PDF. Export all recorded issue URLs, evidence,
  and recommended fixes, with explicit limitations for historical samples.
- [ ] Extend existing custom extraction with XPath and regular-expression
  capture groups alongside CSS selectors. Support original and rendered HTML
  when available, named extracted fields, multiple matches, explicit missing
  values and CSV/JSON export. Reuse existing custom-check configuration and
  execution limits; do not add arbitrary JavaScript execution.
- [ ] Add local server access-log analysis for common Apache and Nginx log
  formats. Report crawler activity by bot, URL, date and HTTP status, and
  correlate it with saved crawl results. Distinguish verified crawler
  identities from unverified user-agent claims, handle malformed entries and
  large files with bounded memory, and minimize retention of sensitive log
  fields. Do not equate crawler visits with indexing or AI citations.

## P2 — Distribution, documentation, and integrations

- [x] Add explicit MCP tool annotations to all ten tool definitions. Set
  `readOnlyHint`, `destructiveHint`, `idempotentHint`, and `openWorldHint`
  from each handler's actual behavior. Distinguish report-reading tools from
  tools that start or cancel runs, and verify that `tools/list` returns the
  expected annotations.
- [ ] Download the published Windows x64 MSI and verify its checksum,
  installation, launch, and removal on Windows 11. Release CI verifies the
  installer on Windows Server 2022.
- [ ] Verify that the Sonjoo audit skill runs an audit in a signed-in
  **Claude Code** session.
- [ ] Verify that the Sonjoo audit skill runs an audit in a live
  **Google Antigravity** workspace with an eligible account.

## P2 — Crawl monitoring and rendering

- [ ] Extend existing scheduled crawls and report comparisons with opt-in
  regression alerts and outbound webhooks for comparable runs. Include
  configurable thresholds, affected rule IDs, audit references and explicit
  delivery outcomes. Protect webhook credentials, minimize payload data and
  bound delivery time and retries; do not introduce a separate scheduler or
  require an external service for local audits.
- [ ] Extend Chromium rendering controls with configurable resource blocking,
  bounded readiness/wait conditions and original-versus-rendered HTML
  diagnostics for SEO-relevant changes. Report blocked resources, timeouts and
  partial rendering explicitly. Keep default rendering behavior unchanged
  and distinguish altered rendering profiles from comparable lab measurements.

## Last priority — Integrations requiring third-party API credentials

- [ ] Connect verified Google Search Console properties with read-only OAuth.
  Join clicks and impressions to crawled URLs for a selected date range, and
  show unmatched URLs and properties with no data explicitly.
- [ ] Add on-demand Google URL Inspection for a selected URL. Show the reported
  index status, Google-selected canonical, last crawl time, and lookup time
  alongside the local crawl result. Handle quotas and unavailable data.
- [ ] Integrate the official Chrome UX Report (CrUX) API using an optional
  user-provided Google Cloud API key; no OAuth or site ownership verification
  is required. Retrieve real-user p75 LCP, INP, and CLS for eligible URLs,
  with an explicitly labeled origin-level fallback when page data is absent.
  Show device/form factor, collection period (rolling 28 days), and data
  scope. Handle unavailable data, quota limits, and API errors explicitly.
  Protect the API key, cache results to reduce requests, and keep field
  metrics separate from lab measurements. See the [CrUX API documentation](https://developer.chrome.com/docs/crux/api/).
- [ ] Connect Google Analytics 4 properties through read-only OAuth and the
  Google Analytics Data API. Join organic-search landing-page sessions and
  key events to crawled URLs for a selected date range using explicit
  hostname and URL matching. Show unmatched URLs, missing or thresholded
  data, and quota or permission errors; keep analytics separate from the
  technical SEO score.
- [ ] Track citations for saved questions through a supported web-search API.
  Store the question, provider, model, timestamp, and cited URLs. Report domain
  citation frequency with its sample size, and keep failed requests out of the
  denominator.
- [ ] Evaluate answers generated by an opt-in AI provider using its API
  credentials. Show the provider, model, and citations for the generated answer.
