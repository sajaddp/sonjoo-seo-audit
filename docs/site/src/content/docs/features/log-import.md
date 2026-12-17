---
title: Import server access logs
description: Import rotated Apache and Nginx access logs into an independent local project, set storage limits and recover after interruption.
---

**Log File Analyser** reads local files offline. Crawler reports can optionally check current IP ranges. Logs stay separate from site crawls and audit scores. Use closed rotations or stable copies of active files. Only import logs you are authorized to process.

## Start a project

Pass files in the order you want Sonjoo to process them. The CLI accepts local paths. Project and stream names use 1–64 lowercase ASCII letters, digits, hyphens or underscores.

~~~sh
sonjoo logs import shop --host shop.example access.log.2.gz access.log.1 access.log
sonjoo logs status shop > shop-summary.json
~~~

For the dashboard, place authorized files in the `log-input` directory under Sonjoo home, normally `~/.sonjoo/log-input`. Create this private directory if needed. Open **Log File Analyser**, enter a project name and one filename per line, then select **Import logs**. Use **Check status** with the same project name to reopen its summary. The dashboard, HTTP and MCP accept plain inbox filenames only. They reject directory traversal and symbolic links.

Sonjoo accepts UTF-8 text and gzip, including concatenated gzip members. It detects gzip by signature. Automatic parsing recognizes [Apache Common and Combined](https://httpd.apache.org/docs/current/en/logs.html) and the [Nginx combined format](https://nginx.org/en/docs/http/ngx_http_log_module.html), including a leading virtual host. Set a fallback host for single-site logs that omit it.

## Map a custom format

Whitespace separates columns. Quoted and bracketed values each count as one column. Use `-` to skip a column. For a combined log with an extra Nginx request duration in seconds, run

~~~sh
sonjoo logs import shop --fields 'ip,-,-,time,request,status,bytes,-,agent,seconds' access.log
~~~

Use `time` with an Apache numeric offset or an ISO timestamp with an explicit offset. Choose either `request` for a quoted request line or `target` for just the request target. Optional columns include `ip`, `host`, `status`, `agent`, `bytes` and either `seconds` or `micros` for duration. Source offsets are retained. The summary shows the earliest and latest recorded instants in UTC. Missing values are counted separately from recorded zeros. Status `000` means unavailable.

Invalid records and lines longer than 64 KiB including the line ending count as malformed. Review the counts even when the import completes. A file with no usable events stays incomplete. Correct its mapping and retry.

### Trusted proxies and CDNs

Map `ip` to the actual connection peer. If your proxy appends its observed client to an X-Forwarded-For chain, map that quoted column to `forwarded` and list the proxy networks you control. For example, for a combined log with an extra forwarded column, run

~~~sh
sonjoo logs import shop --fields 'ip,-,-,time,request,status,bytes,-,agent,forwarded' --trusted-proxy 10.1.0.0/16 access.log
~~~

Repeat the flag for additional networks, enter comma-separated CIDRs in the dashboard or pass an array in HTTP `options.trustedProxies`. Sonjoo ignores the forwarded field unless the peer is trusted. It reads up to 32 addresses from the right, stopping at the first untrusted IP. A missing, malformed or unresolved chain at a trusted peer leaves the client unknown. Only enable this for proxies that sanitize or append the chain correctly.

## Crawler activity

Enter a project and select **View activity**. Select a crawler to see its addresses, then an address to see requested URLs. Each row gives the request count, first and last times in UTC, HTTP outcomes, address sources and range check results. Check the import state before interpreting totals.

~~~sh
sonjoo logs crawlers shop
sonjoo logs crawlers shop --bot Googlebot --group ip --verify
sonjoo logs crawlers shop --group url --client ip-0123456789abcdef01234567 --status 404 > paths.json
~~~

Use the address key from the IP report as `--client`. Each page holds up to 50 groups. Pass `next` as `--after` with the same filters to continue. `matched` counts all matching events. The dashboard exports the current page with project-specific pseudonyms for IPs and URLs. The same masking applies to CLI and HTTP results by default. Only enable **Show private IP addresses, request paths, destinations and filenames**, `--reveal` or HTTP `query.reveal` when you can protect the raw output. Dashboard downloads always omit those details.

### Frequency and coverage

Choose **Group by**, then **View activity**. Switch **Analysis** to view frequency, HTTP outcomes, crawl budget or performance for the same selection. Select **Requests** to see individual records with the source number, original line, UTC time, recorded offset and masked path. Group by **Source file** to inspect source mappings. Enable private details locally to see filenames.

~~~sh
sonjoo logs crawlers shop --bots-only --group day --from 2026-03-01T00:00:00Z --until 2026-04-01T00:00:00Z
sonjoo logs crawlers shop --group day --requests-for 2026-03-12 --bot Googlebot
sonjoo logs crawlers shop --group directory --sort most --source 1
~~~

`--from` is inclusive and `--until` exclusive. Use timestamps with an explicit UTC offset and at most six fractional digits. Hour and day groups use UTC. Missing days refer to the selected interval, falling back to the earliest and latest matching records for unspecified bounds. The overview lists the first 12 missing ranges. A gap may reflect incomplete logs, filters or inactivity. It cannot establish that no requests occurred.

Totals include unknown agents by default. `botEvents` counts recognized claims regardless of verification. Use `--bots-only` to apply that restriction to every metric. Combine `--bot`, `--identity` and `--source` to narrow the selection. The `event` group includes individual requests. Use `--group hour` for hourly totals and `--group day` for daily totals.

### HTTP outcomes and separate observations

Group by `status` for counts by code. Filter any group by `--status` or `--outcome`. The latter accepts `permanent` (301, 308), `temporary` (302, 303, 307), `client` (4xx), `server` (5xx), `missing` or `other`. An error belongs to the requested URL. A broken source link requires separate link evidence. If the log records a Location header, map its column to `location`. The request view shows the recorded redirect destination without the query or fragment. Relative destinations stay relative. Sonjoo does not follow redirects or infer chains.

~~~sh
sonjoo logs crawlers shop --bot Googlebot --group url --outcome client --sort most
sonjoo logs crawlers shop --group event --url url-0123456789abcdef01234567 --variant plain --observation browser --observed-at 2026-04-03T08:30:00Z --observed-status 200
~~~

Replace the example key with one from your report. **Use URL** on a request selects its path and variant. Enter an independently observed status and time from a browser or Website Audit. The comparison counts matching and differing recorded statuses, excluding missing statuses. It keeps both dates separate. Differences alone cannot demonstrate cloaking. Use `--observation audit --noindex` only with an explicit noindex finding for that observation. Omitting `--variant` compares the whole path, which can include different query variants. No observation establishes past indexability or changes a saved audit.

### Crawl budget and request cost

Sort observed URLs or directories by `most` or `least` requests. A directory is the immediate parent path including the trailing slash and recorded host, when available. `distinctPaths` counts host and path pairs. `distinctUrls` also distinguishes exact query variants. Sonjoo stores only a project-specific fingerprint of the query-bearing target. No query is labeled `plain`. Earlier imports without variant information return an unknown distinct URL count. Repeat counts include only visits beyond the first per known variant in the group. Repeated visits, parameter variants, redirects, errors and separately observed noindex can help prioritize investigation. These counts cannot establish a crawler's budget, indexing decisions or AI citations.

~~~sh
sonjoo logs crawlers shop --group url --sort duration
sonjoo logs crawlers shop --group directory --sort bytes
~~~

Both sorts use descending sample means. Missing samples appear last. Each measurement includes the sample count, minimum, average, maximum and count at or above a review threshold (1 MiB or 1 second). Use these thresholds to prioritize investigation. Zero is a measurement. A missing field or `-` is excluded. Map `bytes` to the recorded byte count and either `seconds` or `micros` to the recorded duration. Durations are reported in microseconds. Check server configuration for what these fields include and filter by source before comparing different definitions. Server timings cannot measure browser page load or Core Web Vitals.

### Interpret range checks

The User-Agent is a claim. Use `--identity` to filter by the current network evidence. A range match cannot establish who made a historical request. The report always sets `historicalIdentity` to `unknown`.

| Result | Meaning |
| --- | --- |
| `verified` | The address falls within the provider's published ranges. |
| `contradicted` | The address falls outside the provider's published ranges. |
| `unverified` | Sonjoo recognizes the product but has no supported range check for it. |
| `unknown` | The claim is missing, unrecognized or conflicting, the address is unusable, or the required list is unavailable. |

Reports work offline. To allow downloads, select the download checkbox or pass `--verify`. Sonjoo checks [Googlebot and its variants](https://developers.google.com/crawling/docs/crawlers-fetchers/verify-google-requests), [bingbot](https://www.bing.com/toolbox/bingbot.json) and [GPTBot, OAI-SearchBot and ChatGPT-User](https://platform.openai.com/docs/bots). Only the relevant public lists are requested, once per list per report, without sending log data. Each request has a four-second timeout and a 512 KiB size limit. Reports reuse lists cached for less than 24 hours, including offline. The verification record includes the check time, source URL, publication time and retrieval time when available. Expired lists and failed downloads give no evidence.

## Limits and recovery

| CLI flag | JSON option | Default | Scope |
| --- | --- | ---: | --- |
| `--max-events` | `maxEvents` | 1,000,000 | Saved events across the project |
| `--storage-mib` | `storageMib` | 1024 | SQLite database limit in MiB |
| `--input-mib` | `inputMib` | 1024 | Total decoded input per request, also limits each source file on disk |
| `--cache-mib` | `cacheMib` | 4 | SQLite page cache target in MiB |
| `--seconds` | `seconds` | 3600 | Elapsed time budget per import |

One worker processes up to 256 files sequentially. Sonjoo reads each new file twice to check its identity and verify that the contents stayed stable during parsing. It never writes an expanded copy. Reserve additional space for SQLite's temporary rollback journal, which can include the original database pages plus journal metadata. The cache setting does not cap total process memory. Limits are checked between reads and records. An in-progress filesystem operation or commit can finish after the deadline.

Use Ctrl+C or **Cancel import** to stop. Each completed file commits independently. After a failure or interruption, inspect `state` and retry the same command with the same settings, raising an exhausted budget if appropriate. Sonjoo rereads the interrupted file from the beginning. Progress can include uncommitted rows. The final event count includes only committed data. `stoppedAtFile` counts from one. `uncommittedMalformed` covers rejected records in the rolled-back file.

Identical decoded files in a stream count once, even after renaming or recompression. Use a distinct `--stream` for independent sources whose identical files should count separately. A different host or mapping on an already imported file requires a new stream or project. Repeated requests within files are retained. `possibleOverlaps` counts records matching a line in an earlier file, ignoring line endings. These records remain in the totals. Avoid combining overlapping snapshots of active logs when computing traffic totals.

## HTTP and MCP

Send an [authenticated](../../api/authentication/) `POST /api/logs` request with a JSON body.

~~~json
{"action":"import","project":"shop","files":["access.log.1.gz","access.log"],"options":{"host":"shop.example","maxEvents":500000}}
~~~

Poll with `{"action":"status","project":"shop"}` on the same server until the state changes from `running` to `complete`, `incomplete` or `cancelled`. To cancel, send `{"action":"cancel","project":"shop"}`. One log operation owns the local workspace at a time.

The MCP tool `log_import` accepts the same three actions after the operator sets `SONJOO_LOG_PROJECT=shop` in the server environment. Keep the MCP session open while polling. Grant access only to trusted clients. An authorized client can select any named file in the inbox for that project.

For a report, send the following body to the same endpoint.

~~~json
{"action":"crawlers","project":"shop","query":{"group":"ip","bot":"Googlebot","verify":false}}
~~~

The same query supports the CLI filters in camel case, including `botsOnly`, `requestsFor`, `observedAt` and `observedStatus`. Return to the recorded requests behind a daily group with the same filters and its key.

~~~json
{"action":"crawlers","project":"shop","query":{"group":"day","requestsFor":"2026-03-12","botsOnly":true}}
~~~

Use the MCP tool `log_crawlers` with the same project and query, omitting `action`. It only reads the authorized project and never returns raw IP or URL details. Online checks require both `SONJOO_LOG_VERIFY=1` in the server environment and `query.verify` set to true.

## Privacy and deletion

The local SQLite project under `SONJOO_HOME/logs` contains source filenames, IP addresses, user agents, hostnames and request paths. Treat it as sensitive. Sonjoo omits query strings, fragments, referrers and raw log lines. The JSON summary exports counts, time range and storage use without event text or client identifiers. On Unix new data directories use mode 0700 and databases use 0600. Use a private account and encrypted storage for sensitive workloads.

Use **Delete project**, `sonjoo logs delete shop --confirm` or `{"action":"delete","project":"shop","confirm":true}` via HTTP. This removes the project database. Manage original files, inbox copies, exports and backups separately. MCP cannot delete projects.

## Reproduce the capacity check

From a source checkout, run

~~~sh
cargo build --release --locked --bin sonjoo
python3 scripts/verify_log_capacity.py --interrupt
~~~

The script generates a million events split across gzip and plain files, checks SQLite integrity, counts, byte totals and duplicate replay, then kills another import mid-file and verifies recovery. The input is synthetic. Long paths and user agents can exhaust storage before the event limit. The Website Audit memory proof does not cover log imports.

One Linux x86-64 run with Rust 1.100.1, four CPU cores of quota and a 16 GiB memory limit imported 1,000,000 events (115,345,780 decoded bytes) in 12.529 seconds. The importer peaked at 19,396 KiB RSS and the database occupied 189,681,664 bytes. Replaying both files added zero events. A separate interrupted project recovered all 1,000,000 events. The timing excludes fixture generation, independent checks and recovery. Other tests shared the machine, so use this as capacity evidence rather than a throughput guarantee.
