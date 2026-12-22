---
title: Analyze crawler activity in server logs
description: Check crawler identity, compare requests across time periods, and find URLs missing from access logs using Sonjoo’s local coverage reports.
---

Start with a [local log project](../log-import/#start-a-project). The commands below use `shop` as the project name. Replace it with yours and use the time range covered by your input files. You can [export filtered results](../log-import/#export-a-complete-selection) after checking the reports.

## Crawler activity

Enter a project and open **Crawlers**. After changing filters, select **View activity**. Select a crawler to see its addresses, then an address to see requested URLs. Each row gives the request count, first and last times in the project time zone, HTTP outcomes, address sources and range check results. Check the import state before interpreting totals.

~~~sh
sonjoo logs crawlers shop
sonjoo logs crawlers shop --bot Googlebot --group ip --verify
sonjoo logs crawlers shop --group url --client ip-0123456789abcdef01234567 --status 404 > paths.json
~~~

Use the address key from the IP report as `--client`. Each page holds up to 50 groups. Pass `next` as `--after` with the same filters to continue. `matched` counts all matching events. The dashboard exports the current page with project-specific pseudonyms for IPs and URLs. The same masking applies to CLI and HTTP results by default. Only enable **Show private IP addresses, request paths, destinations and filenames**, `--reveal` or HTTP `query.reveal` when you can protect the raw output. CSV and JSON downloads always omit those details. Excel and Google Sheets have a separate option to include hosts and paths.

### URL response history

Open **URLs** or use `sonjoo logs crawlers shop --group variant`. Mixed HTTP statuses flag distinct recorded codes on the same host, path and query fingerprint. Select **Requests** to inspect the events. Latest status ignores missing codes and breaks timestamp ties by later imported source and line. Days since the last request use project calendar days through the day before an exclusive midnight end, or the latest selected event when no end is set. Byte totals include zeroes and report sample counts. Missing bytes stay unknown. Totals above the JavaScript safe integer range use exact decimal strings. Browser and audit observations remain separate.

### Frequency and coverage

Choose a saved project to open its overview, then choose a view. Open **Filters and privacy** to narrow results by time or crawler. Change **Group by** or **Sort by**, then select **View activity**. Overview charts cover all matching requests regardless of table sort or page. Select a bar to inspect its requests. **Customize charts** lets you show, hide, reorder or reset charts for this project.

Under **URLs**, select **Compare path** for up to six paths, then **Compare in Overview**. A path includes all its query variants. Switch between separate paths and combined totals. For CLI results use `--series day` or `--series hour` and optionally `--urls KEY1,KEY2` with `--separate`. Combined results use the original events. Byte sums and mean durations show how many samples were recorded. Missing values are unknown, and gaps indicate no matching requests. Narrow the date range if you exceed 744 intervals or 1,500 total points.

| View | Starting point |
| --- | --- |
| Overview | Daily activity, distinct URLs, date gaps and bot totals |
| Crawlers | User-Agent claims and current range checks |
| URLs | Most requested paths |
| Response Codes | Recorded HTTP status distribution |
| Crawl Budget | Repeat visits, redirects, parameters and errors |
| Performance | Recorded bytes and durations |
| Coverage | Compare log periods and saved URL inventories |
| Data Import | Import local access logs and manage URL datasets |

JSON reports include the project name, generation time and the first 50 input file numbers with their field mappings and observed times. When `moreSources` is true, use the source grouping to page through the full list. Exports retain the selection and time bounds. Private details are excluded from dashboard downloads even when shown on screen.

Select **Requests** to see individual records with the source number, original line, UTC time, recorded offset and masked path. Group by **Source file** to inspect source mappings. Enable private details locally to see filenames.

~~~sh
sonjoo logs crawlers shop --bots-only --group day --from 2026-03-01T00:00:00Z --until 2026-04-01T00:00:00Z
sonjoo logs crawlers shop --group day --requests-for 2026-03-12 --bot Googlebot
sonjoo logs crawlers shop --group directory --sort most --source 1
~~~

`--from` is inclusive and `--until` exclusive. Set **Manage project → Project time zone** to an IANA name such as `Europe/Lisbon` (default UTC), or use `--zone` for one report. Local filter times and hour and day groups follow this zone. Repeated hours have distinct offsets. Use an explicit UTC offset for ambiguous or skipped local times, with at most six fractional digits. Recorded timestamps and source offsets stay unchanged. Missing days refer to the selected interval, falling back to the earliest and latest matching records for unspecified bounds. The overview lists the first 12 missing ranges. A gap may reflect incomplete logs, filters or inactivity. It cannot establish that no requests occurred.

Search runs before pagination. For example, `sonjoo logs crawlers shop --field status --search 404 --group url` matches requests across all pages. Coverage can match URL keys or states. Searching paths, IPs or imported metadata requires private details to be visible. Dashboard downloads omit private details and the search text.

For optional country estimates, place `countries.csv` in the Sonjoo data directory under `logs/`. Start with `# YYYY-MM-DD` (database date), then `network,country` and one canonical, non-overlapping CIDR and uppercase two-letter code per line. Limit the file to 32 MiB and 500,000 rows. Use `--group country` to see the vintage and results. The lookup uses the resolved client address locally. Private, unresolved and unmatched addresses, missing data and dates in the future or over 365 days old give **Unknown**. Estimates do not identify visitors.

### AI traffic

Select **AI traffic** or run `sonjoo logs crawlers shop --group ai`. Compare crawler claims with observed referral requests in the same selection. Each referral row groups a recognized source domain, local day and masked landing page. Use **Requests** to inspect times. Counts do not identify people or establish rankings, citations or causation.

Combined logs, W3C `cs(Referer)`, CSV, TSV and flat JSON support Referer. Map a custom column as `referer`. Only a recognized domain or a state is retained. Subdomains roll up to the configured domain. Empty values, unknown sources and ambiguous inputs stay separate. Reimport files into a new project if collection was unavailable. Referrals exclude recognized bots, conflicting claims and absent agents. A dash means no referrals, incomplete collection or a filter that could separate the signals.

ChatGPT, Perplexity, Gemini, Claude, Mistral and Copilot are included. GoogleOther and Google-CloudVertexBot represent Google activity and bingbot represents Microsoft activity. These counts cannot establish a specific use of the content. To include another provider, add `{"name":"ExampleBot","referralHost":"assistant.example.org"}` to the local `logs/crawlers.json` array before importing. Use a distinct domain.

Totals include unknown agents by default. `botEvents` counts recognized claims regardless of verification. Use `--bots-only` to apply that restriction to every metric. Combine `--bot`, `--identity` and `--source` to narrow the selection. Use the crawler name without a version and an existing source number. The `Unknown` group cannot be combined with `--bots-only`. The `event` group includes individual requests. Use `--group hour` for hourly totals and `--group day` for daily totals.

### Crawler names and groups

Enter a comma-separated selection such as `Googlebot,@training,@retrieval` in either crawler filter or use `--bot Googlebot,@training,@retrieval`. Each request counts once, even when groups overlap. Built-in groups are `@search`, `@training` and `@retrieval` (user-triggered). Conflicting product claims are `Ambiguous`. The Googlebot device view (`--group device`) requires specific mobile or desktop evidence. A lone Googlebot token leaves the device unknown.

Select **Unrecognized agents** or run `sonjoo logs crawlers shop --group agent --sort most`. Identifiers are private to the project. Use `--reveal` locally to review candidate product names. To recognize a reviewed product, add its exact name without a version to `logs/crawlers.json` in Sonjoo home.

~~~json
[{"name":"ExampleBot","groups":["search","training"]}]
~~~

Edit the file to change groups, set `"disabled":true` on an entry to disable it, or use `[]` to reset. Names must be unique across built-ins and custom entries, ignoring case. Activity and coverage reports apply the file to saved requests on each run and include the definitions in the report scope. A name match alone never verifies a crawler.

### HTTP outcomes and separate observations

Group by `status` for counts by code. Filter any group by `--status` or `--outcome`. The latter accepts `permanent` (301, 308), `temporary` (302, 303, 307), `client` (4xx), `server` (5xx), `missing` or `other`. An error belongs to the requested URL. A broken source link requires separate link evidence. If the log records a Location header, map its column to `location`. The request view shows the recorded redirect destination without the query or fragment. Relative destinations stay relative. Sonjoo does not follow redirects or infer chains.

~~~sh
sonjoo logs crawlers shop --bot Googlebot --group url --outcome client --sort most
sonjoo logs crawlers shop --group event --url url-0123456789abcdef01234567 --variant plain --observation browser --observed-at 2026-04-03T08:30:00Z --observed-status 200
~~~

Replace the example key with one from your report. **Use URL** on a request selects its path and variant. Enter an independently observed status and time from a browser or Website Audit. The comparison counts matching and differing recorded statuses, excluding missing statuses. It keeps both dates separate. Differences alone cannot demonstrate cloaking. Use `--observation audit --noindex` only with an explicit noindex finding for that observation. Omitting `--variant` compares the whole path, which can include different query variants. No observation establishes past indexability or changes a saved audit.

### Crawl budget and request cost

Sort observed URLs or directories by `most` or `least` requests. A directory is the immediate parent path including the trailing slash and recorded host, when available. `distinctPaths` counts host and path pairs. `distinctUrls` also distinguishes query variants after applying the selected grouping policy. Sonjoo stores only a project-specific fingerprint of the query-bearing target. No query is labeled `plain`. Earlier imports without variant information return an unknown distinct URL count. Repeat counts include only visits beyond the first per known variant in the group. Repeated visits, parameter variants, redirects, errors and separately observed noindex can help prioritize investigation. These counts cannot establish a crawler's budget, indexing decisions or AI citations.

~~~sh
sonjoo logs crawlers shop --group url --sort duration
sonjoo logs crawlers shop --group directory --sort bytes
~~~

Both sorts use descending sample means. Missing samples appear last. Each measurement includes the sample count, minimum, average, maximum and count at or above a review threshold (1 MiB or 1 second). Use these thresholds to prioritize investigation. Zero is a measurement. A missing field or `-` is excluded. Map `bytes` to the recorded byte count and either `seconds` or `micros` to the recorded duration. Durations are reported in microseconds. Check server configuration for what these fields include and filter by source before comparing different definitions. Server timings cannot measure browser page load or Core Web Vitals.

### Interpret range checks

The User-Agent is a claim. Use `--identity` to filter by the current network evidence. A range match cannot establish who made a historical request. The report always sets `historicalIdentity` to `unknown`.

| Result | Meaning |
| --- | --- |
| `verified` | The address matches the applicable provider, DNS or administrator rule. |
| `contradicted` | Current evidence conflicts with the claim. |
| `unverified` | Sonjoo recognizes the product but has no configured verification method for it. |
| `unknown` | The claim is missing, unrecognized or conflicting, the address is unusable, or the required list is unavailable. |

Reports work offline by default. To allow HTTPS requests and DNS lookups, enable online verification or pass `--verify`. Sonjoo checks [Googlebot and its variants](https://developers.google.com/crawling/docs/crawlers-fetchers/verify-google-requests), [bingbot](https://www.bing.com/toolbox/bingbot.json), [PerplexityBot](https://www.perplexity.ai/perplexitybot.json) and [GPTBot, OAI-SearchBot and ChatGPT-User](https://platform.openai.com/docs/bots). The client resolves a public hostname, pins the destination, rejects redirects and limits each download to four seconds and 512 KiB. Lists are reused for up to 24 hours, including offline. Invalid or expired data gives no evidence.

For YandexBot and Baiduspider, Sonjoo asks the DNS resolver for the public client IP's reverse name. A match requires an approved domain suffix and a forward lookup containing the original address. DNS checks are limited to eight distinct bot and address pairs per report, with a two-second timeout per pair. The process reuses results for five minutes. Missing evidence stays unknown. No raw log files are sent.

### Local verification sources

Administrators can create `logs/verification.json` in Sonjoo home. For a recognized product without a built-in check, provide either its complete CIDR list or an HTTPS feed. Use the exact product name. An ASN rule maps administrator-maintained ranges to network ownership only. An ASN match never verifies a crawler.

~~~json
[
  {"bot":"ClaudeBot","feed":"https://example.org/crawler.json"},
  {"bot":"DuckDuckBot","cidrs":["192.0.2.0/24"]},
  {"asn":64496,"cidrs":["2001:db8::/32"]}
]
~~~

Replace these illustrative values with trusted public sources. Private and documentation IPs are excluded. Use a public hostname on port 443 without credentials, query or fragment. A feed contains a `creationTime` string and a `prefixes` array with one `ipv4Prefix` or `ipv6Prefix` per object. Reports show the method, source and check time. Count ownership separately for the selected requests.

## URL datasets and coverage

Choose **Sitemap XML** or **Excel XLSX** under **Data Import**. Supply the observation date, then compare the inventory under **Coverage**.

~~~sh
sonjoo logs dataset shop maps --file index.xml --member products.xml --member posts.xml --date 2026-03-01
sonjoo logs dataset shop pages --file pages.xlsx --sheet Products --sheet Posts --url-column Address --date 2026-03-01
~~~

Each index location must match one explicitly supplied local filename. No downloads, nested indexes or external entities are allowed. Each sitemap is limited to 50 MiB and 50,000 entries. The workbook limit is 64 MiB expanded. The first worksheet and the URL header are the defaults. Additional columns become private evidence. Use values only. Formulas, external workbook references and macros are unsupported.

Enable **Show private paths** and select authorized inventory URLs on the current coverage page. **Review selected URLs** opens New audit with an editable list. Confirm the scope before starting. Rows without a known scheme, ambiguous rows and URLs with masked queries cannot be selected.

Open **Data Import** in a project that has access logs. Save an authorized URL list, a CSV with a URL column, or a Website Audit inventory. Give each snapshot a unique short name. For lists and CSVs, supply the observation date. In the dashboard, place the file in the same private inbox as access logs. For a saved crawl, use its audit ID. Sonjoo reads the inventory in a read-only transaction and copies selected evidence to the log project. No audit or network connection is required to compare a list or CSV.

~~~sh
sonjoo logs dataset shop sitemap --file sitemap-urls.txt --date 2026-03-01
sonjoo logs dataset shop metrics --file links.csv --csv --date 2026-03-01
sonjoo logs dataset shop crawl --audit 2026-03-02-abcdef
sonjoo logs status shop
sonjoo logs coverage shop crawl --compare metrics --bot Googlebot
sonjoo logs coverage shop sitemap --filter unobserved --bots-only
sonjoo logs coverage shop crawl --from 2026-03-01T00:00Z --until 2026-04-01T00:00Z --previous-from 2026-02-01T00:00Z --previous-until 2026-03-01T00:00Z --filter removed
sonjoo logs remove-dataset shop metrics --confirm
~~~

Replace the sample ID and filenames with your own. For sitemap or directives data use exported URLs, optionally with columns for directives or external metrics. Log inventories stream into a single transaction. Defaults are 1,024 MiB, 1,000,000 rows and 3,600 seconds. Use `--input-mib`, `--max-rows`, `--seconds` and `--storage-mib` (capped by project storage). Keep each record within 64 KiB and use up to 32 extra columns. API and MCP accept `inputMib`, `maxRows`, `seconds` and `storageMib` under `dataset`. Set top-level `background: true` and poll `status` for processed rows or use `cancel`. Cancellation or a budget error rolls back the dataset. Retry with the same name. Each saved row allows 8 KiB of field data. Keep sensitive data out of dataset names and additional columns. You can keep up to 32 datasets per project. Dataset removal leaves the original audit, input files and log events intact. Project deletion also removes its snapshots.

Coverage includes all claims by default. Select an identity in both periods with `--identity verified` (or `contradicted`, `unverified`, `unknown`). Add `--verify` to permit online checks. API and MCP use `coverage.identity` and `coverage.verify`. MCP also requires `SONJOO_LOG_VERIFY=1`. Missing evidence stays unknown. Current checks cannot prove historical identity.

Coverage matches the recorded host, path and exact query fingerprint. Provide a host during log import if your format omits it. Hostnames are case-insensitive. Path and query matching preserves case and encoding. URL fragments are ignored. A scheme conflict, or conflicting rows for the same key within one dataset, makes the match ambiguous. Duplicate rows cannot multiply requests. Dataset summaries count rejected rows and list the first 20 rejected row numbers.

| Result | Interpretation |
| --- | --- |
| Observed | A selected inventory contains the URL and the current selection includes a matching request. |
| Not observed | The URL has no matching request in this selection. Gaps or missing address information may explain the absence. |
| Log only | Requests have no corresponding URL in either selected dataset. |
| Ambiguous | Conflicting evidence prevents a unique match. |
| Unresolved | A request lacks a usable host, path or query identity. |
| Previous period only | A URL outside the inventories appeared only in the comparison interval. |

**Potential orphans** require a saved audit's orphan candidate finding, zero recorded internal inlinks and an indexable URL. A log-only URL alone cannot establish that a page is orphaned. Filter by `added` or `removed` to see changes in observed traffic between two bounded periods. Check the date of each snapshot before interpreting differences. Both intervals use inclusive starts and exclusive ends. Coverage totals describe the selection before the result filter. Use `next` as `--after` for another page of up to 50 URL variants. Use `--reveal` locally for private paths and imported values.
