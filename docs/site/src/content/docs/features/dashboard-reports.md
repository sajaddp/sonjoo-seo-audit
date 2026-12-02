---
title: Dashboard, scoring and report exports
description: Use the Sonjoo local dashboard, interpret weighted audit scores and coverage, inspect prioritized findings, and export reports.
---

Sonjoo opens **Overview** with recent reports, score history, audit activity, and upcoming scheduled crawls. Open **Sites** for your domain portfolio, **Reports** for saved audits, or **Schedules** for recurring crawls. Report data is also available through the CLI, HTTP API, and MCP.

## Start and monitor a dashboard audit

Open Sonjoo from the desktop launcher or run `sonjoo serve`. On **New audit**, choose **Single page**, **Website crawl**, or **URL list**. You can paste a list or import a CSV. The **Run plan** shows the scope, collection method, and rules. The default website crawl collects up to ten pages and saves the result unless you turn off **Save report to history**.

**Fetch and crawl settings** includes timeout, crawl duration, and concurrency. Rendering settings appear when Sonjoo detects a supported browser. **Local answer check** accepts a question for the entry page. Follow progress or cancel a run in **Activity**. The report opens when an audit you started from **New audit** finishes. **Audit again** restores recorded settings and retained URL-list seeds for review. [Crawl modes and options](../crawling/) · [Install and open the dashboard](../../start/install/#open-the-dashboard)

In **Activity**, the current operation and elapsed time are visible while an audit runs. During collection, the discovered and fetched counts describe the crawl so far. The page-check meter uses the number of pages available for checks after collection. The last checked category can appear while a page is still being processed.

The dashboard uses the default web browser and needs JavaScript. Sonjoo offers system, light and dark themes. Use the CLI for a terminal-only workflow or `sonjoo serve --no-open` to start the service without opening a tab. **Support Sonjoo** displays the supported wallet addresses. Any voluntary transfer takes place in your own wallet. [Interface and package choices](../privacy-installation/) · [Support guide](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/SUPPORT.md)

## Understand scores and score caps

Sonjoo assigns full, half or zero credit to a scored pass, warning or failure, respectively. Result weights determine how much each row contributes to its category score. The overall value combines categories with scored results according to their category weights. Advisory and unmeasured results stay outside the weighted score. Rule selection can change the score. Priority overrides change how findings are ordered or surfaced. Look up weights and settings with `sonjoo explain <rule-id>` or the [CLI configuration guide](../../cli/configuration/).

From scoring model 9, **E-E-A-T Evidence** and **AI Search Evidence (GEO)** have advisory findings and no category score. Their rows use `score: null` and zero weight. When a run has no scored result, it reports `overallScore: null`. The dashboard and human-readable exports mark the score as unavailable. Saved audits retain their original scores and scoring model. [E-E-A-T and AI search evidence](../ai-search-extraction/) · [Historical comparisons](../history-scheduling/#compare-audit-findings-and-score-trends)

A separate ceiling can constrain the final score. On the audited entry page, an applicable `noindex` directive or a `robots.txt` policy that disallows Googlebot can cap the score at 20. `--staging` waives these entry-page caps and records the waiver in `waivedCaps`. For single-page audits, a page with fewer than 20 words of main content can be capped at 49 if it has a title, or 30 if it lacks one. Recognized unrendered app shells are exempt from these word-count caps. A missing title otherwise caps the score at 69. When multiple caps apply, the lowest ceiling takes effect. `scoreCap.uncappedScore` records the score before an active cap. Rankings and actual index status require evidence from a search engine.

## Distinguish crawl results from rule results

Page coverage relates measured pages to the crawl's attempted set, which can include queued URLs left unfetched by a deadline or abandoned host. Rule coverage counts selected rule IDs and separates scored measurements, advisory results, and results without usable measurements. A rule can produce multiple results in a crawl. The result for simulated INP retains its own evidence; it carries no score weight. A short crawl, unavailable Chromium, or a missing cross-page observation can change coverage without changing the site. Check `completionState`, stop reasons, and any limits before drawing site-wide conclusions. [Coverage fields and examples](../../guides/reports-and-coverage/#what-does-coverage-mean)

## Prioritize and investigate findings

Start with **Start with these fixes** in the report overview or open the full **Fix queue**. The queue groups scored failures and warnings by rule and orders them by severity, affected URLs and then estimated points. The points estimate describes the uncapped score. Open the finding from a queue item to verify the evidence on the affected URLs.

Expand a Fix queue item and choose **Copy developer brief** to hand off one issue. The brief contains the rule ID, status, estimated points, suggested fix, and available per-URL issue evidence from the saved or retained report. If clipboard access fails, select the displayed text manually. In an offline HTML report, open **Developer briefs** to read the briefs included in that export.

In **Findings**, search by rule ID, name or message and filter by category or outcome. Open an issue to read the recommendation and recorded evidence. Where the report retains page evidence, expand or page through affected URLs. Aggregate reports can show only example URLs at first. The [per-rule page results](../../api/runs-and-findings/) provide drill-down for retained or saved reports. Deep links use `#finding-<rule-id>` in the dashboard, such as `#finding-core-title-present`. The [rule catalog entry for `core-title-present`](../rules/core/#core-title-present) describes the check independently of any run.

## Work with the page inventory

Open **Crawl** in a saved or retained crawl report to use **Crawl Explorer**. Search across the collected inventory by URL or page metadata. Open **Filter URLs** to combine evidence such as HTTP status, indexability, discovery source, canonical state, missing metadata, and crawl depth. Select a column heading to sort, or use the page number to move directly to another part of the results.

Open **Columns** to show optional metadata, directives, link counts, response evidence, or recorded browser measurements. Drag a column edge or use its width control to resize it. The browser remembers column visibility, widths, and page size. Select a URL for its captured evidence and internal inlinks and outlinks.

When the audit collected [custom extraction](../ai-search-extraction/#save-extraction-rules-in-the-dashboard), enable its optional inventory column to inspect a preview or sort by the number of matched rules. Open a URL to see its recorded values and outcomes. Inventory CSV and Excel downloads include the recorded extraction evidence for the selected URLs.

A missing field was checked on a usable page and found absent. An unavailable value may reflect an unfetched URL, unavailable evidence, or an older report. **Page inventory CSV** exports all available inventory columns in the current filtered order. **URL rows CSV** and **Broken-link inlinks CSV** keep their existing formats. [Crawl inventory API](../../api/runs-and-findings/#query-the-page-inventory)

## Explore site architecture

Open **Architecture** in a crawl report or from the URL inventory. **Crawl depth** arranges pages by their recorded depth. **Link network** shows which recorded pages link to or from the URL you select. Use the zoom controls to change the view, or use the URL list and its buttons to explore without using the graph. Search by URL or title and narrow results by folder, depth, HTTP status, indexability, or recorded issue.

Start with **Broken link targets** to find destinations with a recorded HTTP error from either a page fetch or a recorded check of a specific internal link. The inspector shows link checks separately from page measurements. Select a destination to see the linking pages and open the relevant finding in the **Fix queue** when one was recorded. **Orphan candidates** have no incoming link in this crawl’s evidence. Crawl scope, page limits and unfetched URLs can leave links unknown. A page may also have no recorded crawl depth or link score. The link score is Sonjoo’s relative measure of internal link strength within this crawl.

Large audits show one bounded slice at a time. Search and filters can reach the entire recorded inventory even when the map draws only part of it. Zoom changes the map view. Use pagination, filters, or a new focus to bring more URLs into view. Select a URL to see its status and recorded relationships and open the same report’s URL details. [Architecture API](../../api/runs-and-findings/#explore-site-architecture)

## Inspect a URL

Select an inventory URL, or choose **Inspect URL** beside a page in the Fix queue. The URL explorer opens with the recorded HTTP status, indexability, metadata and findings for that URL. Open the sections below to review response headers and redirects, headings and structured data, internal and external links, page resources, and available browser performance readings.

Each issue shows its observation and any recorded suggested fix. Expand **Technical evidence** to see more, or follow the issue’s link to its rule in the report. The back link returns to the inventory, Site Architecture, Fix queue, or finding that opened the explorer. An inventory link can also be reopened directly from the report's URL fragment.

The explorer reads stored evidence from the audit. A recorded zero means the observation found none. Missing, unavailable, and unmeasured values have their own labels. Headings, structured data, external links, and declared resources come from the original HTML. Browser-observed resources and lab metrics are available when the audit captured them. Large evidence lists show the retained sample or offer pagination. Older reports may contain less evidence. [URL detail API](../../api/runs-and-findings/#inspect-one-url)

## Validate a fix

After making a correction, open **Validate fix** in the original report’s **Fix queue**. In the URL explorer, use **Re-audit this URL** or open the validation control for one issue. Save a temporary report first to keep its original evidence. Review the proposed scope, then choose **Start validation**.

Sonjoo rechecks the affected URLs for rules that can run independently. Rules that compare pages or rely on the internal link graph repeat the original linked crawl within its configured limits. A rule that needs wider evidence stays inconclusive when the original scope or the recheck cannot provide that evidence.

The **Validation** tab shows both observations and links to the original and new reports. A comparable warning or failure followed by a pass is **Resolved**. The same severity is **Persistent**, a failure that becomes a warning is **Improved**, and a warning that becomes a failure is **Regressed**. An issue that appears in comparable new evidence is **Newly detected**. Missing measurements, changed document identity, or incomplete required coverage can make a result **Inconclusive**.

Completed validations appear in **Reports** alongside the original audit. Their scores cover the selected checks. Site trends and automatic comparisons use ordinary audits. If the run could not collect any usable evidence, **Activity** explains the inconclusive result and links back to the original audit. [Fix validation API](../../api/runs-and-findings/#validate-a-fix)

## Choose a report format

| Format | Where to get it | What it provides |
| --- | --- | --- |
| Excel (XLSX) | **Export report**, URL inventory **Export**, or **Export issue** | Filterable sheets with frozen headers, recorded measurements and issue evidence. A full crawl workbook includes the page inventory. |
| PDF | **Export report**, URL inventory **Export**, or **Export issue** | A client-ready executive report, printable inventory, or issue brief with recorded evidence. Requires local Chromium. |
| HTML | Dashboard and HTTP **Export report**, or CLI `--format html` | A standalone human-readable report suitable for offline review. |
| Markdown | Dashboard, HTTP or CLI `--format markdown` | Findings and recommendations suitable for an issue or handoff. |
| JSON | Dashboard, HTTP or CLI `--format json` | Structured categories, coverage and recorded details for automation. Includes a CLI gate result when recorded. |
| AI-readable text | Dashboard, HTTP or CLI `--format llm`; MCP can return bounded excerpts | Prioritized text for review by a person or agent. Use JSON or per-rule results when full evidence is required. |
| Console | CLI `--format console` | Terminal-oriented output. |

Choose **Client PDF** for a ready-to-share audit summary with prioritized fixes and coverage limitations. **Branded PDF…** lets you add an agency name, a client name and a PNG logo for that copy. The export runs on your machine, and the branding does not change the stored report.

In **URL inventory**, Excel and PDF downloads use the current search, filters and sort across the full selection, including rows on other pages. Choose Excel for the complete analysis columns or PDF for the primary page columns. **Export issue** includes recorded affected URL evidence for a scored failure or warning. **Export evidence** includes recorded observations for an advisory finding, including unmeasured rows. Both label gaps or historical samples. Professional downloads exclude private configuration and redact recognizable secrets in recorded evidence. Review client-facing files before sharing. [Professional download routes](../../api/reference/#professional-downloads)
| Crawl CSV | **Crawl Explorer** or its HTTP route | The filtered page inventory, URL rows, or broken-link inlinks. |

Exporting a file and saving to audit history are independent. A live CLI audit returns the result directly. A saved report read via `sonjoo report <audit-id> --format json` wraps it under `result`, along with audit metadata. Export an unsaved dashboard result while it remains available or choose **Save report**. Review any export before sharing because it can contain private URLs and page evidence. [CLI formats and JSON shapes](../../cli/exports/) · [History retention and comparison](../history-scheduling/)
