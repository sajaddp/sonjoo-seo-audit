---
title: Audit history, crawl comparison and scheduling
description: Retain, reopen and compare Sonjoo audits, inspect crawl inventory changes, and schedule local daily or weekly website crawls.
---

Use saved reports to track changes in the same domain over time. Sonjoo stores audit history and schedules in a local workspace. Compare findings and URL inventories between runs, or review the same rule across several sites.

## Save and reopen an audit

Leave **Save report to history** enabled in the dashboard, use the CLI with `--save`, or send `save: true` through the HTTP API. In **Sites**, choose a domain for its latest audit, suggested repair and score history. Use **Switch site** beside the domain name in the header to find another site. Press Enter for a single match. The latest report link opens that specific audit. Check the full website address before choosing a profile or schedule, because a domain can have more than one origin.

Open **Reports** to browse saved audits. The **Domain** filter scopes the saved reports, score history and scheduled crawls to the selected domain. Copy the filtered page URL to reopen that view. `sonjoo report --list --format json` lists saved records and `sonjoo report <audit-id> --format json` reads one. The local API supports domain or status filtering and pagination.

When saving is disabled or automatic saving fails in the dashboard, export the result or use **Save report** while it is still retained. The result stays available for up to 15 minutes, until a new run starts, or until the server exits, whichever comes first. Keep the saved `auditId` for later access. To remove an audit, use the HTTP history API. Previously exported files and existing crawl schedules are independent of that record. [Report and compare commands](../../cli/commands/#report-and-compare) · [HTTP history routes](../../api/reference/#routes)

## Save crawl profiles for a site

Open **Sites → Manage crawl profiles**. Enter the website address, select **Show profiles**, then choose **New crawl profile**. You can save settings for a single page, linked pages, or a reusable list of URLs. Each website can have its own default and additional named profiles. Websites are identified by their scheme, hostname and port. URL lists in a saved profile use the same origin as the profile.

Open **New audit** and enter a website to load its default. Choose a different saved profile or **Application defaults** from **Crawl profile**. Change fields in **New audit** to override them for this run. This leaves the saved profile intact. The order is application defaults, the selected or default site profile, then your run-specific overrides. CLI and MCP configuration files keep their existing precedence.

For linked pages, set **Crawl depth limit** to control how far the crawl follows links. In **Repair priorities and classification**, choose a rule and set it to **Higher**, **Normal**, **Lower**, or **Hide from fix queue**. Use **Report classification** to choose Issue, Warning or Opportunity independently of priority. Restore the default to follow the measured outcome. Hidden rules are listed separately in text reports and remain visible in **Issues → All checks** and structured evidence. Rule selection, scoring, and CI gates keep their own settings. A schedule bound to the profile uses its saved settings when it runs.

In **Rule selection**, use one pattern per line. Excluding a rule removes its measurement and can change security coverage. In **Repair priorities and classification**, select **Require this rule in CI** and choose **Apply rule settings** to apply the choice. Required rules must remain in the selected categories and rule patterns. A hidden repair can still fail CI.

In **CI policy**, choose minimum score and page coverage percentages. **Restore rule and CI defaults** selects every category and rule, restores normal priorities, clears required rules and resets thresholds to 70 for score and 0% for coverage. Confirm the change and save the profile, or use it for one audit. Review **Recorded rule and CI settings** on the report to see which choices applied.

Dashboard reports keep a copy of the options and configuration that ran. **Audit again** on a saved report with a settings snapshot offers **Recorded audit settings**, so it can reproduce the earlier scope even after a profile is edited or removed. New audit settings do not rewrite previous reports. [Profile and start-request API](../../api/reference/#crawl-profile-requests)

## Compare audit findings and score trends

Open **Sites** and select a domain for its score history. **Minimum** marks the lower bound supported by the recorded evidence. **Insufficient evidence** means the audit cannot support a headline number. Open **View recorded scores** to inspect individual runs, including those omitted from the trend.

Open a saved report and use **Compare → Audits** to choose another audit for the same domain. The comparison shows overall score changes, category deltas, improved and regressed rule outcomes, and newly or no-longer measured rules. Use the linked rule details to check the affected evidence before acting.

Expand **Affected URLs by rule** to compare the distinct affected and measured URLs in both reports. Filter by rule or change, sort a column, and open either count for evidence. **Export comparison · JSON** saves all matching rows. A drop from 7 to 3 is a decrease of 4 (57.14%). A measured zero baseline shows **New** or **Unchanged** without a percentage. A skipped check, partial measurement or incompatible scope has no numeric change. A lower count alone cannot confirm a repair.

Open **Findings by URL** to compare each rule on the same exact URL. Select a change and use the previous and current evidence links to investigate. A passing check followed by an issue is **New**. An issue in both reports is **Persistent**. Only a measured pass for a previously affected URL confirms **Resolved**. A missing page, skipped check or different scoring model cannot verify a repair. New observations without a measured baseline appear separately. Site-wide findings remain in the rule summary.

Run `sonjoo compare example.com --json` for CLI comparisons. Use `--against <audit-id>` for a particular baseline or `--trend` for saved score history. The dashboard API also accepts an explicit `against` audit ID and can select a preceding completed same-domain audit when a baseline is omitted. Check runtime profile and version differences such as rules, rendering, limits or staging. The same issue can appear or disappear when the two runs cover different pages or measure different rules. [Report coverage](../dashboard-reports/#distinguish-crawl-results-from-rule-results) · [CI regression gating](../../guides/ci-gates/)

Saved values remain tied to `run.scoringVersion`. Compatible measured reports with comparable scope produce numeric deltas. Score history marks scoring model boundaries, and scheduled comparisons require a compatible baseline. The current reader supports inline JSON and chunked gzip archives. If a report was saved in the retired single-BLOB format, run a new audit. Sonjoo does not migrate those archives. An estimate is unavailable when the archive lacks a recorded impact. [Scoring methodology](../../guides/scoring-methodology/)

### Compare multiple sites

Open **Compare** in a saved report. If the **Audits** and crawl views are both available, choose **Audits**. Expand **Compare multiple sites**. The open report is the reference. Select up to four additional saved audits and choose **Compare selected sites**. Filter by category and select a rule count to see the evidence in that report. **Export comparison** downloads the selected comparison as JSON.

Read each count as affected pages divided by evaluated pages. For example, 2 / 10 and 2 / 100 describe different coverage. Check the starting URLs, crawl scope, rendering, scoring versions and measurement limits before comparing results. For a trend on one site, use **Score and coverage history** or **Affected page history**. A change of starting URL can prevent a numeric delta even on the same domain.

## Filter and compare crawl inventories

In a crawl or URL-list report with an inventory, open **Pages** to use **Crawl Explorer**. Filter by HTTP status, indexability classification, canonical target, path, discovery source or orphan candidates. Open a URL row to inspect recorded status, final URL, canonical, depth, inlinks, outlinks and fetch errors where available. Failed, invalid or unmeasured input can remain visible so gaps are traceable. Orphan candidates reflect the observed graph and depend on crawl limits and discoveries.

Open **Export** and choose **URL rows CSV** to download the filtered inventory or **HTTP error inlinks CSV** to find recorded incoming links for targets with a final 4xx or 5xx status in that inventory. Targets checked only by a rule probe can be absent from the CSV. Review the corresponding findings for that evidence. The local HTTP crawl routes offer the same CSV exports. [Crawl inputs and limits](../crawling/) · [HTTP filter and export parameters](../../api/reference/#routes)

Use **Compare → Crawl URLs** in a saved crawl with inventory and choose a saved baseline that also has inventory. Sonjoo reports added and removed observed URLs, changes in initial or final HTTP status, final URL, canonical, indexability, and recorded incoming links. It also shows scope, coverage and run setting differences. Check these differences before treating an inventory removal as evidence that the page disappeared from the site.

### Compare content by URL

Open **Content changes by URL** for pages matched in both crawls. Choose **Most words lost** to find shortened pages or **Most words gained** to spot unexpected additions. Sonjoo counts Unicode words in main content. A dash means no usable count. A previous count of zero permits an absolute difference only. Review the counting method warning before interpreting differences across versions.

To compare body text and structured data, enable **Save text for content analysis** before both crawls. These samples stay in the report and can contain sensitive information. Choose **Largest text change**, then **Review** for the two samples side by side. The percentage estimates how many adjacent pairs of Unicode tokens, including punctuation, are unmatched across both body samples. It may miss rearrangements. **Unchanged** requires identical complete samples. Missing and partial captures have no percentage. Body text can include navigation that the main word count excludes.

Choose **JSON-LD changed** and select an entity to inspect previous and current property values. Sonjoo matches top-level and `@graph` entities by `@id` or by a unique `@type` when no ID is present. Nested properties appear as JSON. An empty successful capture can confirm removal. An absent sample, invalid markup, ambiguous identity or exceeded limit leaves changes unverified. Comparisons cover JSON-LD in the original HTML.

## Schedule a recurring website crawl

Open a saved website report and choose **Schedule this crawl**, or open **Schedules → Create a schedule**. Use the date, ID and website address to identify the saved audit. Select daily (every 24 hours) or weekly (every 168 hours). Sonjoo supports one schedule per website origin. A saved single-page report can seed a linked-page crawl using the normal page and concurrency defaults. A URL-list report cannot seed a schedule.

Choose **Follow site default**, **Keep saved audit settings**, or a named linked-page profile. Following a profile resolves its current settings when each run begins. With no site default, the schedule uses saved audit settings. If a followed default changes to a non-linked scope, or a named profile becomes unavailable, Sonjoo records a failed occurrence and preserves the cadence. Existing schedules keep their saved settings until you change the binding.

Sonjoo must be running for scheduled work to start. A due run delayed by five minutes or more is recorded as missed, and the schedule keeps its cadence. Successful scheduled crawls save new reports. Open **Activity → Schedules** to see the next run, review up to five recent outcomes, pause, resume, or change the interval. Baseline deltas are available when Sonjoo can compare completed runs with matching profiles. Regression counts compare scored results for the same rule and URL across both runs. Use the [schedule API routes](../../api/reference/#routes) to create, list or update schedules programmatically. For an external runner, use the [CI workflow guide](../../guides/ci-gates/).

### Monitor a single page

In **Schedules**, choose **Page monitor** under Frequency or **Monitor one page instead** on an existing schedule. Confirm the saved starting URL, the request estimate and the next check. Keep Sonjoo running. Pause or resume the monitor here. Switching back to a daily crawl reactivates the crawl settings.

Every 15–720 minutes Sonjoo requests robots.txt and, when allowed, one public HTML page. It waits at least one second, honors longer crawl delays up to 30 seconds and skips longer delays. It follows no redirects and uses no login, rendering or external delivery. HTTP 429 or 503 delays the next check by at least an hour or a longer Retry-After.

The first successful response sets the baseline for noindex and missing title. **Recent runs** separates new, persistent and recovered conditions. Only a change triggers a local alert. Failed and missed checks leave gaps and never replace the last successful observation. Overlapping and overdue checks are skipped. The schedule API accepts `monitorMinutes` alongside `intervalHours: 24` at creation or alone on update. Update just `intervalHours` to restore ordinary crawls.

### Send scheduled results to Google Sheets

For a single workbook, use [Export report → Google Sheets](../dashboard-reports/#send-an-audit-to-google-sheets). For a time series, [configure Google Sheets access and the destination columns](../../api/evidence-and-exports/#scheduled-looker-studio-delivery) on the machine that runs the schedule.

Open the saved report's **Schedule this crawl → Looker Studio · scheduled delivery**. Copy the spreadsheet ID between `/d/` and `/edit` in the Google Sheets URL. Enter that ID, select **Include comparable score**, **Include issue counts** or both, then choose **Authorize scheduled uploads**. After a successful scheduled save, use **Check delivery** and look for the audit ID in the `Sonjoo` tab. An unavailable score stays blank. A delivery error leaves the local audit intact.

Connect that tab to [Google Data Studio (formerly Looker Studio)](https://cloud.google.com/blog/products/data-analytics/looker-studio-is-data-studio) to build your own dashboard. Google controls its refresh interval. **Stop uploads** turns off future deliveries without deleting existing rows.

## Map a staging crawl to production

In **Compare → Crawl URLs**, choose a saved baseline. Open **Map authorized staging and production URLs** and enter one baseline and current URL pair per line, separated by a space. For example, `https://stage.example.org/shop/ https://example.org/catalog/` maps the entire directory. Two paths without trailing slashes match an exact path. Query strings stay attached. Only use inventories you are authorized to compare.

Mappings apply to the baseline before selection, including canonical targets, final URLs and incoming links. Without a matching rule the original URL is used. Overlapping rules with different targets and multiple baseline pages mapping to one URL are ambiguous. Review these separately. Unmatched URLs and missing measurements do not establish regressions. Compare titles, descriptions, H1s, link distances, reachability, outlink counts and scheduling depth with the observed coverage.

## Local regression alerts

Open **Schedules** and expand **Local regression alerts**. Set a minimum score drop in points or a minimum count of distinct URLs with a worse measured rule. Either threshold can trigger an alert. Zero disables a threshold and both are off by default. Thresholds apply when a scheduled result is saved. No notification leaves the device.

**Recent runs** links to both reports. Up to 20 examples prioritize failures and rules affecting more pages. Only scored, non-advisory outcomes on the same rule and URL count. Incompatible scoring versions, scope changes, incomplete or aggregate evidence can prevent a comparison. Missing observations never count as a newly failed check. Technical impact does not measure popularity or traffic.
