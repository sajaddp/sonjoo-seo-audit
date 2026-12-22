---
title: Import server access logs
description: Import rotated Apache and Nginx access logs into an independent local project, set storage limits and recover after interruption.
---

**Log analysis** reads local files offline. Crawler reports can optionally check current IP ranges. Logs stay separate from site crawls and audit scores. Use closed rotations or stable copies of active files. Only import logs you are authorized to process.

## Start a project

Pass files in the order you want Sonjoo to process them. The CLI accepts local paths. Project and stream names use 1–64 lowercase ASCII letters, digits, hyphens or underscores.

~~~sh
sonjoo logs import shop --host shop.example access.log.2.gz access.log.1 access.log
sonjoo logs status shop > shop-summary.json
~~~

For the dashboard, place authorized files in the `log-input` directory under Sonjoo home, normally `~/.sonjoo/log-input`. Create this private directory if needed. Open **Log analysis**. For a new project, enter a name and one filename per line, then select **Import logs** and **View results**. For an existing project, choose it under **Saved projects**. Select **Data Import** to add files or **Manage project** to delete the project. The dashboard, HTTP and MCP accept top-level inbox names only. They reject directory traversal and symbolic links.

Once a project is open, choose a report from the side menu or the **Log view** selector on a phone. The active project and report appear together in the desktop header. **Export redacted page** downloads only the current page as JSON. CSV, Excel and Google Sheets use all matching rows across pages. Check the counts before exporting. A spreadsheet upload needs separate confirmation.

### Back up or move a project

1. Select the saved project, open **Backup and restore** and choose a new `.sonjoo` filename. **Create backup** saves a local file in `log-input`.
2. Keep the file private. It is **not encrypted** and can include IPs, paths, agents, filenames, inventory fields and filter settings. Transfer it securely to the receiving device’s `log-input`. Only restore trusted files. A checksum detects corruption but cannot prove who made a backup.
3. Enter the filename and an unused project name. Choose **Preview restore** to check the source, format, size and conflicts. Choose **Restore as new project**. Open it under **Saved projects**.

Version 1 includes committed requests, counting decisions, source mappings, datasets and project display settings. Raw log files, separate audits, account credentials and machine-wide lookup files stay on the original device. Copy any custom crawler definitions and country data separately. The default limit is 1,024 MiB per file. Increase it as needed up to 16 GiB and allow space for the staged database and SQLite journal. Cancel before activation to discard staged changes. Existing projects and backup files are never replaced.

Sonjoo accepts UTF-8 text and gzip, including concatenated gzip members. It detects gzip by signature. Automatic parsing recognizes [Apache Common and Combined](https://httpd.apache.org/docs/current/en/logs.html) and the [Nginx combined format](https://nginx.org/en/docs/http/ngx_http_log_module.html), including a leading virtual host. Set a fallback host for single-site logs that omit it.

## Preview files

Use **Preview files** or `sonjoo logs preview shop rotations access.zip` before importing. Adjust the field mapping and preview again. The preview checks at most 128 physical lines or 128 KiB per file and masks request details. It saves no events. Import reports use the same file numbers.

Folders and ZIP members are processed in lexical order within each selection. Use sortable names or supply individual files oldest first. Hidden entries, macOS metadata in ZIPs and nested ZIPs are skipped. The batch limit is 256 entries including subdirectories, with at most 16 folder levels. Unsafe member names, links, duplicate paths and encrypted archives are rejected. Sonjoo reads members in place and shares the decoded input budget across files.

## Limit the import

~~~sh
sonjoo logs preview shop access.log --bot Googlebot,@training --include-url '^/shop' --exclude-url '^/shop/private' --ignore-query-keys utm_source,utm_campaign
~~~

Change `preview` to `import` to save the selected rows. Parsing comes first. Malformed records count separately. A request must match the crawler selection and the include expression when supplied. Exclusion wins. Expressions match the recorded path and optional query, without the hostname. By default all valid rows are kept.

Ignored keys are case-sensitive and matched without decoding. The remaining order, repeated parameters, encoding and pagination values stay significant. Grouped activity uses a separate fingerprint. Request details and inventory coverage retain the exact fingerprint. Neither stores query values. Import settings stay in the local database. Reports identify each scope without exporting regex text. When policies differ, check the selected sources before comparing periods. Existing fingerprints cannot reconstruct discarded information. Reimport the original logs into a new project to revise the policy.

## Structured access logs

The format selector accepts `auto`, `common`, `w3c`, `elb`, `haproxy`, `json`, `csv` and `tsv`. Use one format per file. A URL evidence CSV belongs under **URL datasets**.

| Format | Interpretation |
|---|---|
| IIS W3C | Follow each `#Fields:` directive. UTC date and time, cs-host, cs-uri-stem and query, c-ip, cs(User-Agent), sc-status, sc-bytes and time-taken in milliseconds. Use a fallback host if needed. |
| Amazon ELB | Classic HTTP and Application Load Balancer HTTP, HTTPS and HTTP/2 access logs. Record sent bytes, target processing seconds and separate client and upstream HTTP codes. Missing target timing stays unknown. |
| HAProxy | Standard httplog, optionally with syslog prefix. Use the final total timer in milliseconds. Assume UTC or specify a fixed offset with `--timezone +03:30`. Custom capture blocks do not establish agent identity. |
| JSON | One flat object per physical line, including NDJSON. Use time or timestamp, target or request, host, ip, forwarded, status, upstream_status, bytes, agent and seconds, millis or micros. |
| CSV and TSV | Quoted fields with a header using the JSON names. To correct column order use `--format csv --fields time,target,status,bytes --header`. Omit `--header` for headerless files. |

Use an explicit time offset except for W3C and HAProxy. Nested JSON, arrays, multiline access records and binary or non-HTTP load balancer logs are unsupported. Check malformed counts and missing fields. A changed mapping is labelled mixed in the source report.

## Map a custom format

Whitespace separates columns. Quoted and bracketed values each count as one column. Use `-` to skip a column. For a combined log with an extra Nginx request duration in seconds, run

~~~sh
sonjoo logs import shop --fields 'ip,-,-,time,request,status,bytes,referer,agent,seconds' access.log
~~~

Use `time` with an Apache numeric offset or an ISO timestamp with an explicit offset and no bracketed annotations. Choose either `request` for a quoted request line or `target` for just the request target. Optional columns include `ip`, `host`, `status`, `agent`, `bytes` and either `seconds` or `micros` for duration. Source offsets are retained. The summary shows the earliest and latest recorded instants in UTC. Missing values are counted separately from recorded zeros. Status `000` means unavailable.

Invalid records and lines longer than 64 KiB including the line ending count as malformed. Review the counts even when the import completes. A file with no usable events stays incomplete. Correct its mapping and retry.

### Trusted proxies and CDNs

Map `ip` to the actual connection peer. If your proxy appends its observed client to an X-Forwarded-For chain, map that quoted column to `forwarded` and list the proxy networks you control. For example, for a combined log with an extra forwarded column, run

~~~sh
sonjoo logs import shop --fields 'ip,-,-,time,request,status,bytes,-,agent,forwarded' --trusted-proxy 10.1.0.0/16 access.log
~~~

Repeat the flag for additional networks, enter comma-separated CIDRs in the dashboard or pass an array in HTTP `options.trustedProxies`. Sonjoo ignores the forwarded field unless the peer is trusted. It reads up to 32 addresses from the right, stopping at the first untrusted IP. A missing, malformed or unresolved chain at a trusted peer leaves the client unknown. Only enable this for proxies that sanitize or append the chain correctly.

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

## Export a complete selection

Look for **Export all … rows** above the activity or coverage table. Choose **Download CSV** or **Download Excel** to save every matching row in the displayed order, including earlier and later pages. **Export redacted page** still saves just the current page as JSON. Leave online identity checks off to work offline.

Exports use a single project snapshot. They include the generation time, row count, time zone, requested and observed time bounds, source selection and filters. A missing observed time means no requests were observed. Search text, raw agents, client IPs, filenames and private imported fields stay out even if you revealed them on screen. Project-specific IDs can link activity across exports.

Excel and Google Sheets use three tabs. **Summary** shows counts for the selection. **URLs** lists the matching pages, or **Activity** or **Requests** shows other groupings. **Report settings** records the filters and time window once. Use the filters in the header row to sort or narrow the results. In wide reports, expand the column group after column H to see the technical details.

Page addresses are hidden by default. For URL, individual request and coverage reports, select **Include hosts and paths in this Excel download** before downloading, or **Include hosts and paths in Google Sheets** in the preview. Each choice applies to that export only. Addresses omit query strings and fragments. The report keeps IDs to distinguish variants and does not guess the protocol. Paths can contain private information, so check them before sharing.

Use **Cancel export** to stop. Temporary export files are discarded. Limit the selection if the snapshot or cell data exceeds 1 GiB. Excel allows 1,048,575 data rows and 32,767 characters per cell. Use CSV for larger tables.

### Optional Google Sheets export

To try an export without your own logs, open **Log analysis → Try 100 sample URLs**. Sonjoo creates a separate local project and opens the URLs view. You can delete it later under **Manage project**.

1. Choose **Google Sheets** above the results. The export includes every row matching the current filters, even across multiple pages.
2. On the first connection, click **Choose JSON file**. Use the same Desktop app client JSON as Search Console if you have one. Enable **Google Drive API** in that project. To get a new file, open **Google Auth Platform → Clients** in Google Cloud, create a **Desktop app** client and download its JSON.
3. Select **Sign in with Google**, grant access in the new tab and return to Sonjoo. Sheets uses a separate session with only the `drive.file` permission. Credentials stay in memory.
4. The preview appears automatically. Check the row count and expand **Preview all columns** to inspect the first few rows. Changing the address option refreshes the preview automatically. Use **Preview summary and settings** to inspect the other tabs. If you change the name, choose **Refresh preview**. The connection also works for [audit reports](../dashboard-reports/#send-an-audit-to-google-sheets). Each preview replaces the previous one across logs and audits and expires after five minutes.
5. Choose **Create spreadsheet** to send the previewed workbook to Google Drive. Select **Open spreadsheet** to see it in My Drive. Existing spreadsheets are never modified.

Google Sheets allows up to 10 million cells. If you stop the upload or lose the connection, check My Drive before retrying. Reconnect if access expired. **Disconnect and revoke access** may affect other Google permissions granted to the same project.

## Limits and recovery

| CLI flag | JSON option | Default | Scope |
| --- | --- | ---: | --- |
| `--max-events` | `maxEvents` | 1,000,000 | Saved events across the project |
| `--storage-mib` | `storageMib` | 1024 | SQLite database limit in MiB, also used for subsequent URL dataset imports |
| `--input-mib` | `inputMib` | 1024 | Total decoded input per request, also limits each source file on disk |
| `--cache-mib` | `cacheMib` | 4 | SQLite page cache target in MiB |
| `--seconds` | `seconds` | 3600 | Elapsed time budget per import |

One worker processes up to 256 files sequentially. Sonjoo reads each new file twice to check its identity and verify that the contents stayed stable during parsing. It never writes an expanded copy. Reserve additional space for SQLite's temporary rollback journal, which can include the original database pages plus journal metadata. The cache setting does not cap total process memory. Limits are checked between reads and records. An in-progress filesystem operation or commit can finish after the deadline.

Use Ctrl+C or **Cancel import** to stop. Each completed file commits independently. After a failure or interruption, inspect `state` and retry the same command with the same settings, raising an exhausted budget if appropriate. Sonjoo rereads the interrupted file from the beginning. Progress can include uncommitted rows. The final event count includes only committed data. `stoppedAtFile` counts from one. `uncommittedMalformed` covers rejected records in the rolled-back file.

Identical decoded files in a stream count once, even after renaming or recompression. Use a distinct `--stream` for independent sources whose identical files should count separately. A different host or mapping on an already imported file requires a new stream or project. Repeated requests within files are retained. `possibleOverlaps` counts records matching a line in an earlier file, ignoring line endings. Review Data Import for the matching suffix and prefix of consecutive files within a stream. The comparison uses accepted events in import order, oldest file first. Confirm only known copies, especially for single-line matches. Use `sonjoo logs overlap shop 2 --exclude true` to exclude that prefix from source 2, or `--exclude false` to restore it. The API accepts `{"action":"overlap","project":"shop","source":2,"exclude":true,"confirm":true}`. Reports include raw and adjusted project counts. Other matches remain counted.

## HTTP and MCP

Send an [authenticated](../../api/authentication/) `POST /api/logs` request with a JSON body. Send `{"action":"list"}` to see the saved project names in `projects`. The list excludes file paths and request data.

~~~json
{"action":"import","project":"shop","files":["access.log.1.gz","access.log"],"options":{"host":"shop.example","maxEvents":500000}}
~~~

Poll with `{"action":"status","project":"shop"}` on the same server until the state changes from `running` to `complete`, `incomplete` or `cancelled`. To cancel, send `{"action":"cancel","project":"shop"}`. One log operation owns the local workspace at a time.

The MCP tool `log_import` accepts `preview`, `import`, `status`, `cancel` and `dataset` after the operator sets `SONJOO_LOG_PROJECT=shop` in the server environment. Keep the MCP session open while polling. Grant access only to trusted clients. An authorized client can select any named file, ZIP or folder in the inbox for that project. Preview returns masked samples by file number and omits filenames.

For a report, send the following body to the same endpoint.

~~~json
{"action":"crawlers","project":"shop","query":{"group":"ip","bot":"Googlebot","verify":false}}
~~~

The same query supports the CLI filters in camel case, including `botsOnly`, `requestsFor`, `observedAt` and `observedStatus`. Return to the recorded requests behind a daily group with the same filters and its key.

~~~json
{"action":"crawlers","project":"shop","query":{"group":"day","requestsFor":"2026-03-12","botsOnly":true}}
~~~

Use the MCP tool `log_crawlers` with the same project and query, omitting `action`. It only reads the authorized project and never returns raw IP or URL details. Online checks require both `SONJOO_LOG_VERIFY=1` in the server environment and `query.verify` set to true.

For a URL list or CSV, send an inbox filename with its date. For a saved crawl, replace the file, date and CSV flag with `"audit":"2026-03-02-abcdef"`. Each request below is a separate body for the same endpoint.

~~~json
{"action":"dataset","project":"shop","dataset":{"name":"metrics","file":"links.csv","date":"2026-03-01","csv":true}}
~~~

~~~json
{"action":"coverage","project":"shop","coverage":{"dataset":"metrics","bot":"Googlebot","filter":"unobserved"}}
~~~

~~~json
{"action":"removeDataset","project":"shop","dataset":{"name":"metrics"},"confirm":true}
~~~

For MCP, use `log_import` with the dataset action and `log_coverage` with `project` and `coverage`. The latter omits `action` and prohibits `reveal`. Set `SONJOO_LOG_AUDIT` to the exact audit ID to authorize a saved inventory import. Once copied, its masked findings are accessible to clients authorized for that log project. Dataset removal is available through the dashboard, CLI and authenticated HTTP API.

## Privacy and deletion

The local SQLite project under `SONJOO_HOME/logs` contains source filenames, IP addresses, user agents, hostnames, request paths, imported fields and dataset identifiers. Treat it as sensitive. Sonjoo omits query strings, fragments, referrers and raw log lines from access log records. The JSON summary exports counts, time range, dataset metadata and storage use without event text or client identifiers. On Unix new data directories use mode 0700 and databases use 0600. Use a private account and encrypted storage for sensitive workloads.

Use **Delete project**, `sonjoo logs delete shop --confirm` or `{"action":"delete","project":"shop","confirm":true}` via HTTP. This removes the project database. Manage original files, inbox copies, exports and backups separately. MCP cannot delete projects.

## Verify reports offline

Run `python3 scripts/verify_log_counts.py` for the 100,000-row inventory, `python3 scripts/verify_log_formats.py` for mixed formats and archives, and `python3 scripts/verify_log_identity.py` for local rules, import filters and verification. Run `python3 scripts/verify_log_analysis.py` after building the debug binary. It creates a temporary project and checks overlapping gzip and plain files, custom columns, redirects, missing measurements, spoofed crawler claims, URL joins, privacy and deletion. It uses synthetic cached ranges and makes no live requests.

In one Linux debug run of the 100,000-row CSV test, Sonjoo retained 99,996 unique URLs, rejected two rows and counted two duplicates. One match was ambiguous. Sampling every 10 ms observed peaks of 34,184 KiB resident memory and 12,498,432 bytes for the project database and journal, excluding the input CSV. These measurements depend on the machine and input.

## Reproduce the capacity check

From a source checkout, run

~~~sh
cargo build --release --locked --bin sonjoo
python3 scripts/verify_log_capacity.py --interrupt
~~~

The script generates a million events split across gzip and plain files, checks SQLite integrity, counts, byte totals and duplicate replay, then kills another import mid-file and verifies recovery. The input is synthetic. Long paths and user agents can exhaust storage before the event limit. The Website Audit memory proof does not cover log imports.

One Linux x86-64 run with Rust 1.100.1, four CPU cores of quota and a 16 GiB memory limit imported 1,000,000 events (115,345,780 decoded bytes) in 13.8 seconds. The importer peaked at 17,816 KiB RSS and the database occupied 203,702,272 bytes. Replaying both files added zero events. A separate interrupted project recovered all 1,000,000 events. The timing excludes fixture generation, independent checks and recovery. Other tests shared the machine, so use this as capacity evidence rather than a throughput guarantee.
