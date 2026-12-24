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

Open **Crawlers** to see which agents requested your pages. [Filter a crawler report](../log-activity/#crawler-activity) by name, network or URL.

### URL response history

[Compare responses for one path](../log-activity/#url-response-history) to investigate status changes across requests.

### Frequency and coverage

[Check date gaps and request frequency](../log-activity/#frequency-and-coverage) before comparing two log periods.

### AI traffic

[Separate crawler claims from referrals](../log-activity/#ai-traffic) when interpreting AI traffic.

### Crawler names and groups

[Select crawler groups or define a custom agent](../log-activity/#crawler-names-and-groups) for the project.

### HTTP outcomes and separate observations

[Filter requests by status or outcome](../log-activity/#http-outcomes-and-separate-observations) and compare them with observations from another source.

### Crawl budget and request cost

[Compare duration and transfer size](../log-activity/#crawl-budget-and-request-cost) to find costly paths.

### Interpret range checks

[Read the verification results](../log-activity/#interpret-range-checks) before attributing traffic to a particular provider.

### Local verification sources

[Configure trusted verification sources](../log-activity/#local-verification-sources) for products without a built-in check.

## URL datasets and coverage

[Compare a URL inventory with recorded requests](../log-activity/#url-datasets-and-coverage) to distinguish gaps in coverage from ambiguous matches.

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

This export creates a new workbook. [Scheduled delivery](../history-scheduling/#send-scheduled-results-to-google-sheets) appends audit summaries only and requires a separate Sheets permission.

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
