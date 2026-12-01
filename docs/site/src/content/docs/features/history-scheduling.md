---
title: Audit history, crawl comparison and scheduling
description: Retain, reopen and compare Sonjoo audits, inspect crawl inventory changes, and schedule local daily or weekly website crawls.
---

Use saved reports to track changes in the same domain over time. Sonjoo stores audit history and schedules in a local workspace. The dashboard offers two kinds of comparisons for different evidence: changes in audit findings and changes in the collected URL inventory.

## Save and reopen an audit

Leave **Save to history** enabled in the dashboard, use the CLI with `--save`, or send `save: true` through the HTTP API. Open **Reports** to browse saved audits. The **Domain** filter scopes the saved reports, score history and scheduled crawls to the selected domain. Copy the filtered page URL to reopen that view. `sonjoo report --list --format json` lists saved records and `sonjoo report <audit-id> --format json` reads one. The local API supports domain or status filtering and pagination.

When saving is disabled or automatic saving fails in the dashboard, export the result or use **Save report** while it is still retained. The result stays available for up to 15 minutes, until a new run starts, or until the server exits, whichever comes first. Keep the saved `auditId` for later access. To remove an audit, use the HTTP history API. Previously exported files and existing crawl schedules are independent of that record. [Report and compare commands](../../cli/commands/#report-and-compare) · [HTTP history routes](../../api/reference/#routes)

## Compare audit findings and score trends

Open a saved report and use **Compare audits** to choose another audit for the same domain. The comparison shows overall score changes, category deltas, improved and regressed rule outcomes, and newly or no-longer measured rules. Use the linked rule details to check the affected evidence before acting.

Run `sonjoo compare example.com --json` for CLI comparisons. Use `--against <audit-id>` for a particular baseline or `--trend` for saved score history. The dashboard API also accepts an explicit `against` audit ID and can select a preceding completed same-domain audit when a baseline is omitted. Check runtime profile and version differences such as rules, rendering, limits or staging. The same issue can appear or disappear when the two runs cover different pages or measure different rules. [Report coverage](../dashboard-reports/#distinguish-crawl-results-from-rule-results) · [CI regression gating](../../guides/ci-gates/)

## Filter and compare crawl inventories

For a report with a captured crawl or URL-list inventory, open **Crawl Explorer**. Filter by HTTP status, indexability classification, canonical target, path, discovery source or orphan candidates. Open a URL row to inspect recorded status, final URL, canonical, depth, inlinks, outlinks and fetch errors where available. Failed, invalid or unmeasured input can remain visible so gaps are traceable. Orphan candidates reflect the observed graph and depend on crawl limits and discoveries.

Use **URL rows CSV** to export the filtered inventory, or **Broken-link inlinks CSV** to find recorded incoming links for targets with a broken final HTTP status in that inventory. Targets checked only by a rule probe can be absent from the CSV. Review the corresponding findings for that evidence. The local HTTP crawl routes offer the same CSV exports. [Crawl inputs and limits](../crawling/) · [HTTP filter and export parameters](../../api/reference/#routes)

Use **Compare crawls** in a saved crawl with inventory and choose a saved baseline that also has inventory. Sonjoo reports added and removed observed URLs, changes in initial or final HTTP status, final URL, canonical, indexability, and recorded incoming links. It also shows scope, coverage and run setting differences. Check these differences before treating an inventory removal as evidence that the page disappeared from the site. Some older reports have no captured inventory.

## Schedule a recurring website crawl

Open a saved website report and choose **Schedule this crawl**. Select daily (every 24 hours) or weekly (every 168 hours). Sonjoo supports one schedule per domain in the local workspace. A saved single-page report can seed a linked-page crawl using the normal page and concurrency defaults. A scheduled rerun borrows supported settings such as categories, request timeout, duration, rendering and staging. A URL-list report cannot seed a schedule.

Sonjoo must be running for scheduled work to start. A due run delayed by five minutes or more is recorded as missed, and the schedule keeps its cadence. Successful scheduled crawls save new reports. Open **Schedules** to see the next run, review up to five recent outcomes, pause, resume, or change the interval. Baseline deltas are available when Sonjoo can compare completed runs with matching profiles. Regression counts compare scored results for the same rule and URL across both runs. Use the [schedule API routes](../../api/reference/#routes) to create, list or update schedules programmatically. For an external runner, use the [CI workflow guide](../../guides/ci-gates/).
