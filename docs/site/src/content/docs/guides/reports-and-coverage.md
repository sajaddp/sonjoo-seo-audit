---
title: Read Sonjoo findings and coverage
description: Interpret a Sonjoo score, review the fix queue, distinguish page coverage from rule coverage, and find URL evidence.
---

Start with the **Fix queue**, then check **Rule coverage** before drawing conclusions. The queue prioritizes reported findings by severity, affected URLs, and estimated score impact. Coverage shows how much Sonjoo could measure.

## Inspect a sample crawl report

These four historical exports come from the same saved Sonjoo 0.1.0 dashboard run against the repository's synthetic loopback fixture. Sonjoo measured all four pages in the attempted set with the Core and Links categories selected. Find `links-broken-internal` to see why `/broken` was flagged for linking to `/gone`, which returned HTTP 404 in the rule probe. Follow the reproduction instructions below to generate fresh exports with your installed Sonjoo and compare the current schema and presentation.

[HTML](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.html) (download and open offline) · [JSON](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.json) · [Markdown](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.md) · [AI-readable text](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.txt) · [Reproduce the sample crawl](https://github.com/sajaddp/sonjoo-seo-audit/tree/main/docs/examples)

## Read and verify a finding

1. Open a finding from the queue and record the rule ID, status, affected URL, and evidence.
2. Open the URL or inspect its saved snapshot when available. Compare the underlying HTML or rendered content with the rule's evidence.
3. Look up the [check and its inputs](../../features/rules/) or run `sonjoo explain <rule-id>` for the installed rule's definition, weight, and remediation guidance.
4. After the fix, repeat the audit with comparable settings and compare evidence as well as scores.

In JSON, look in `reportSummary.fixQueue` and `categoryResults[].results[]`. For the title fixture, use `core-title-present`, the finding's `details.pageUrl`, and `details.found: false`. In reports that aggregate rule results, a list of sample pages illustrates the finding. Open the rule's page drill-down to see the measured URL evidence for that rule. [Reproduce the title finding](../../start/first-audit/#read-the-title-finding)

## What does coverage mean?

**Page coverage** is `coverage.measured` divided by `coverage.attempted`. If Sonjoo measured 8 of 10 URLs in that set, page coverage is 80%. The attempted set includes crawl records such as failures, and can include known URLs left unfetched at a deadline or after repeated host failures. It does not estimate the share of an entire website audited. Use `coverage.failed`, `coverage.notFetched`, and `coverage.rateLimited` to inspect the gaps alongside the crawl scope and stop reason.

**URL discovery coverage** is available in Crawl Explorer and in `coverage.discovery` when sitemap or JavaScript discovery is active. It counts eligible URLs observed from those sources, including eligible URLs that did not return an HTTP response within the crawl. A URL can count for both sources and counts once toward the unique total. The report also shows sitemap documents attempted and eligible pages where Chromium could not provide discovery evidence. Use the URL detail to see whether a URL was fetched, filtered, blocked by robots, or discovered only through a `nofollow` link.

**Rule coverage** counts distinct selection separately from per-page results. In JSON, `ruleCoverage.catalogSize` and `selectedRules` describe the available and selected rule IDs. `measuredResults` counts scored outcomes, `advisoryResults` counts advisory outcomes, and `notMeasuredResults` includes results that lack a measurement or have zero weight. `unmeasuredReasons` explains the gaps. A saved legacy report can infer its selection from recorded IDs, indicated by `inferred: true`. To identify a simulated reading, inspect the rule's evidence rather than the aggregate counts.

A high score can coexist with limited coverage. Inspect `completionState` and `scoreCap` when present, plus `gate` when the CLI recorded one. Keep the crawler's scope, browser setting, rule configuration, and engine version comparable when evaluating a change.

## Why was a rule not measured?

Open the rule's measurement reason. Common examples include a rule that needs Chromium rendering, a comparison that requires multiple pages, and a page unavailable within the crawl limits. An advisory result is an observation to review separately from scored findings. An unmeasured check supplies no pass or fail evidence.

Browser measurements are lab observations from the run. Verify actual indexing, real-user performance, and AI citations with evidence from the relevant external systems.

## Compare saved reports

Use the dashboard's **Reports** view or `sonjoo compare example.com` after saving two runs. CLI JSON comparisons include `comparable` and `runDifferences`. Check those before treating a score or rule change as a regression. See [CLI commands](../../cli/commands/#report-and-compare) for the comparison flags.
