---
title: Read Sonjoo findings and coverage
description: Interpret a Sonjoo score, review the fix queue, distinguish page coverage from rule coverage, and find URL evidence.
---

Start with the **Fix queue**, then check **Rule coverage** before drawing conclusions. The queue ranks actionable findings using your preferences, severity, evidence, and scope. Check estimated score impact separately where available. Coverage shows how much Sonjoo could measure.

## Inspect a sample crawl report

These four exports come from one saved model-11 audit of the repository's synthetic loopback fixture. Sonjoo measured all four attempted URLs. The score is provisional because the run selected Core and Links. Find `links-broken-internal` to see the HTTP 404 observed for `/gone`, linked from `/broken`. Use the reproduction instructions to generate fresh exports with your installed version.

[HTML](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.html) (download and open offline) · [JSON](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.json) · [Markdown](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.md) · [AI-readable text](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.txt) · [Reproduce the sample crawl](https://github.com/sajaddp/sonjoo-seo-audit/tree/main/docs/examples)

## Read and verify a finding

1. Open a finding from the queue and record the rule ID, status, affected URL, and evidence.
2. Open the URL or inspect its saved snapshot when available. Compare the underlying HTML or rendered content with the rule's evidence.
3. Look up the [check and its inputs](../../features/rules/) or run `sonjoo explain <rule-id>` for the installed rule's definition and remediation guidance.
4. After the fix, repeat the audit with comparable settings and compare evidence as well as scores.

In JSON, look in `reportSummary.repairQueue` and `categoryResults[].results[]`. Older reports may contain only `reportSummary.fixQueue`. For the title fixture, use `core-title-present`, the finding's `details.pageUrl`, and `details.found: false`. In reports that aggregate rules, sample pages illustrate particular findings. Use recorded severity counts and the rule's page drill-down to check the scope. [Reproduce the title finding](../../start/first-audit/#read-the-title-finding)

## What does coverage mean?

**Page coverage** is `coverage.measured` divided by `coverage.attempted`. If Sonjoo measured 8 of 10 URLs in that set, page coverage is 80%. The attempted set includes crawl records such as failures, and can include known URLs left unfetched at a deadline or after repeated host failures. It does not estimate the share of an entire website audited. Use `coverage.failed`, `coverage.notFetched`, and `coverage.rateLimited` to inspect the gaps alongside the crawl scope and stop reason.

**URL discovery coverage** is available in Crawl Explorer and in `coverage.discovery` when sitemap or JavaScript discovery is active. It counts eligible URLs observed from those sources, including eligible URLs that did not return an HTTP response within the crawl. A URL can count for both sources and counts once toward the unique total. The report also shows sitemap documents attempted and eligible pages where Chromium could not provide discovery evidence. Use the URL detail to see whether a URL was fetched, filtered, blocked by robots, or discovered only through a `nofollow` link.

**Rule coverage** counts distinct selection separately from per-page results. In JSON, `ruleCoverage.catalogSize` and `selectedRules` describe the available and selected rule IDs. The report separates measured, advisory, diagnostic, not-measured, not-applicable and unknown-applicability outcomes. `unmeasuredReasons` explains measurement gaps. A saved legacy report can infer its selection from recorded IDs, indicated by `inferred: true`. Inspect the rule evidence to identify a simulated reading.

A high score can coexist with limited coverage. Inspect `completionState`, `scoreReliability`, and any recorded CLI `gate`. A historical export may include an earlier model's recorded `scoreCap`. Keep the crawl scope, browser settings, rule configuration, and model comparable when evaluating a change. [Scoring methodology](../scoring-methodology/)

## Why was a rule not measured?

Open the rule's measurement reason. Common examples include a rule that needs Chromium rendering, a comparison that requires multiple pages, and a page unavailable within the crawl limits. An advisory result is an observation to review separately from scored findings. An unmeasured check supplies no pass or fail evidence.

Browser measurements are lab observations from the run. Verify actual indexing, real-user performance, and AI citations with evidence from the relevant external systems.

## Compare saved reports

Use the dashboard's **Reports** view or `sonjoo compare example.com` after saving two runs. CLI JSON comparisons include `comparable` and `runDifferences`. Check those before treating a score or rule change as a regression. See [CLI commands](../../cli/commands/#report-and-compare) for the comparison flags.
