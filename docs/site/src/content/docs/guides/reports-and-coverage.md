---
title: Read Sonjoo findings and coverage
description: Interpret a Sonjoo score, review the fix queue, distinguish page coverage from rule coverage, and find URL evidence.
---

Start with the **Fix queue**, then check **Rule coverage** before drawing conclusions. The queue prioritizes reported findings by severity, affected URLs, and estimated score impact. Coverage shows how much Sonjoo could measure.

## Inspect a sample crawl report

These four exports come from the same four-page crawl of the repository's synthetic loopback fixture. Sonjoo measured all four attempted pages with the Core and Links categories selected. Find `links-broken-internal` to see why `/broken` was flagged for linking to `/gone`, which returned HTTP 404.

[HTML](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.html) (download and open offline) · [JSON](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.json) · [Markdown](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.md) · [AI-readable text](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.txt) · [Reproduce the sample crawl](https://github.com/sajaddp/sonjoo-seo-audit/tree/main/docs/examples)

## Read and verify a finding

1. Open a finding from the queue and record the rule ID, status, affected URL, and evidence.
2. Open the URL or inspect its saved snapshot when available. Compare the underlying HTML or rendered content with the rule's evidence.
3. Use `sonjoo explain <rule-id>` for the rule's definition, weight, and remediation guidance.
4. After the fix, repeat the audit with comparable settings and compare evidence as well as scores.

In JSON, look in `reportSummary.fixQueue` and `categoryResults[].results[]`. For the title fixture, use `core-title-present`, the finding's `details.pageUrl`, and `details.found: false`. In reports that aggregate rule results, a list of sample pages illustrates the finding. Open the rule's page drill-down to see the measured URL evidence for that rule. [Reproduce the title finding](../../start/first-audit/#read-the-title-finding)

## What does coverage mean?

**Page coverage** is measured pages divided by attempted pages for the run. If Sonjoo measured 8 of 10 attempts, page coverage is 80%. This measures the attempted set, so it does not estimate the share of an entire website audited. The crawl scope, page limit, and stop reason tell you which URLs the result can represent.

**Rule coverage** summarizes which checks were selected, measured, actionable, advisory, simulated, or unmeasured. Use `coverage` for crawl measurements and `ruleCoverage` for the rule summary when consuming JSON.

A high score can coexist with limited coverage. Inspect `completionState` and `scoreCap` when present, along with the gate and coverage. Keep the crawler's scope, browser setting, rule configuration, and engine version comparable when evaluating a change.

## Why was a rule not measured?

Open the rule's measurement reason. Common examples include a rule that needs Chromium rendering, a comparison that requires multiple pages, and a page unavailable within the crawl limits. An advisory result is an observation to review separately from scored findings. An unmeasured check supplies no pass or fail evidence.

Browser measurements are lab observations from the run. Verify actual indexing, real-user performance, and AI citations with evidence from the relevant external systems.

## Compare saved reports

Use the dashboard's **Reports** view or `sonjoo compare example.com` after saving two runs. CLI JSON comparisons include `comparable` and `runDifferences`. Check those before treating a score or rule change as a regression. See [CLI commands](../../cli/commands/#report-and-compare) for the comparison flags.
