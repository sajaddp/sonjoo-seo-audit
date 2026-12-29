---
title: Read Sonjoo findings and coverage
description: Interpret a Sonjoo score, review prioritized fixes, distinguish page coverage from rule coverage, and find evidence for a URL.
---

Open **Issues** to see the [prioritized repair queue](../../features/dashboard-reports/#prioritize-and-investigate-findings). Check **Summary → Rule coverage** to see what Sonjoo measured.

## Inspect a sample crawl report

These four exports come from one saved audit. Sonjoo 1.9.0 checked four local URLs using only Core and Links. Three pages contributed to the measured subset. With only two categories selected, the dashboard shows **Insufficient data**. Expand **Score details** to see why the overall score is unavailable. Open the [interactive sample report](../../#what-a-finding-looks-like) and find `links-broken-internal` to see which page links to a missing destination.

Use JSON to verify exact response codes. The AI-readable text can truncate the evidence.

If you save the sample crawl, open **Architecture → Link distance** and follow the red arrow from `/broken` to `/gone`. Select `/gone` to see **HTTP 404** under **Recorded link check**. Sonjoo checked the link from `/broken` even though the four-page limit kept `/gone` outside the page audit.

[HTML](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.html) (download and open offline) · [JSON](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.json) · [Markdown](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.md) · [AI-readable text](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/examples/crawl-report.txt) · [Reproduce the sample crawl](https://github.com/sajaddp/sonjoo-seo-audit/tree/main/docs/examples)

## Read and verify a finding

1. Open a finding from the queue and record the rule ID, status, affected URL, and evidence.
2. Open the URL or inspect its saved snapshot when available. Compare the underlying HTML or rendered content with the rule's evidence.
3. Look up the [check and its inputs](../../features/rules/) or run `sonjoo explain <rule-id>` for the installed rule's definition and remediation guidance.
4. After the fix, [run a scoped validation](../../features/dashboard-reports/#validate-a-fix) from the original saved report or repeat the audit with comparable settings. Compare the recorded evidence before and after the change.

In JSON, look in `reportSummary.repairQueue` and `categoryResults[].results[]`. For the title fixture, use `core-title-present`, the finding's `details.pageUrl`, and `details.found: false`. In reports that aggregate rules, sample pages illustrate particular findings. Use recorded severity counts and the rule's page drill-down to check the scope. [Reproduce the title finding](../../start/first-audit/#read-the-title-finding)

## What does coverage mean?

**Page coverage** is `coverage.measured` divided by `coverage.attempted`. If Sonjoo measured 8 of 10 URLs in that set, page coverage is 80%. The attempted set includes crawl records such as failures, and can include known URLs left unfetched at a deadline or after repeated host failures. It does not estimate the share of an entire website audited. Use `coverage.failed`, `coverage.notFetched`, and `coverage.rateLimited` to inspect the gaps alongside the crawl scope and stop reason.

**Browser coverage** is separate from HTTP page coverage and score reliability. If Chromium cannot start, Sonjoo keeps the HTTP findings and shows a notice next to the score. Run `sonjoo self doctor`, check your Chromium installation, and retry. A partial render means some pages lack browser evidence. JavaScript and page speed checks on those pages may be incomplete. Using `--no-render` intentionally turns rendering off.

In JSON, `coverage.browser` records the state, attempted pages and usable rendered pages (`measured`). A missing browser measurement never counts as a pass. A failed CI gate has its own explanation in `gate.reason`.

**URL discovery coverage** is available under **Pages** in Crawl Explorer and in `coverage.discovery` when sitemap or JavaScript discovery is active. It counts eligible URLs observed from those sources, including eligible URLs that did not return an HTTP response within the crawl. A URL can count for both sources and counts once toward the unique total. The report also shows sitemap documents attempted and eligible pages where Chromium could not provide discovery evidence. Use the URL detail to see whether a URL was fetched, filtered, blocked by robots, or discovered only through a `nofollow` link.

**Sitemap validation** can run with URL discovery off. Read `coverage.sitemapComplete` when present for inventory completeness and `coverage.sitemapGaps` for recorded gaps in collecting or parsing that inventory. Valid sitemap entries remain available when another document fails. For each gap, check its `kind` and any accompanying URL, HTTP status, or reason.

In **Issues → All checks**, filter by **Not measured** when a check lacks reliable evidence. Open the check to see the recorded reason. For example, a background image can prevent an automatic contrast check from determining the text contrast. **Not applicable** covers checks outside the selected scope, such as comparing Schema identities in a one-page audit. **Unknown applicability** means there was too little evidence to determine whether the check applies.

**Rule coverage** counts distinct selection separately from per-page results. In JSON, `ruleCoverage.catalogSize` and `selectedRules` describe the available and selected rule IDs. `unmeasuredReasons` explains measurement gaps. When `inferred` is true, Sonjoo derived the selection from recorded rule IDs. Inspect the rule evidence to identify a simulated reading.

A crawl can reach its requested page or depth limit and still have a measurable score for that scope. A limited crawl describes the URLs it recorded. Check for gaps within that scope separately, such as unfinished collection or missing requested browser measurements.

Your high, low and ignore preferences take precedence. Within each priority, verified barriers to crawling, indexing or delivering public pages and immediate safety risks come first. A confirmed 5xx error or broken internal link comes before missing security headers, even when many pages share the header problem. Severity, evidence and distinct affected URLs also influence the order. Rule IDs break remaining ties. A `noindex` on a private login page alone does not establish a public indexing problem. When a repair moves up for a verified risk, `priorityReason` explains why. Estimated score gains do not determine this order.

**Needs verification** means the audit found evidence but cannot determine what you intended. For a possible soft 404, open the URL and check whether the expected content loads. For a sitemap URL with `noindex`, first decide whether it belongs in search. These items appear once in the repair list with `reviewState: "needs-verification"`. They have no rule weight or estimated point gain. Open the issue to check the original evidence for each URL.

Measured outcomes contribute to the score. Diagnostic findings can still warrant repairs, and advisory observations are available for review. A not-measured result lacks required evidence. Not applicable means the check does not apply, and unknown applicability means the evidence could not establish whether it applies.

## Understand score reliability

Open **Summary → Score details** for the numeric score within the recorded scope. When measurements are incomplete but support a useful minimum, the dashboard shows that minimum rounded down to two decimal places. For example, a lower bound of 69.859 appears as **69.85 / 100**. The same section shows the measured subset and estimated range when available, with links to unresolved checks. **Score coverage** shows how much evidence contributed to scoring. If the evidence cannot support a headline score, the dashboard shows **Insufficient evidence**.

A broken link to a missing page still appears in **Issues**. A 404 or 410 on a linked URL alone no longer forces the minimum score to zero. If the missing URL is the audit entry or appears in the sitemap, check the reported access blocker.

Optional observations such as missing share buttons appear in **All checks** as advisories. They carry no points and do not count as warnings.

A high measured-subset score can coexist with serious findings outside scoring or gaps in coverage. Open **Issues → All checks** to see results beyond the repair queue. Check any recorded score cap for verified indexing or delivery blockers. In JSON, check `completionState` and any recorded CLI `gate`. Compare scores only across compatible scoring models, crawl scopes, browser settings, and rule selections. [Scoring methodology](../scoring-methodology/) · [Score fields for integrations](../../api/runs-and-findings/#read-findings-and-url-evidence)

## Why was a rule not measured?

Open the rule’s measurement reason. The [audit glossary](../../resources/glossary/) explains the terms used in the report. Common examples include a rule that needs Chromium rendering, a comparison that requires multiple pages, and a page unavailable within the crawl limits. An advisory result is an observation to review separately from scored findings. An unmeasured check supplies no pass or fail evidence.

Browser measurements are lab observations from the run. Verify actual indexing, real-user performance, and AI citations with evidence from the relevant external systems.

## Compare saved reports

Use the dashboard's **Reports** view or `sonjoo compare example.com` after saving two runs. CLI JSON comparisons include `comparable` and `runDifferences`. Check those before treating a score or rule change as a regression. See [CLI commands](../../cli/commands/#report-and-compare) for the comparison flags.
