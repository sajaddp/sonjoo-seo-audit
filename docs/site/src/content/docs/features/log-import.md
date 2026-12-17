---
title: Import server access logs
description: Import rotated Apache and Nginx access logs into an independent local project, set storage limits and recover after interruption.
---

**Log File Analyser** reads local files offline. It does not crawl a site, verify crawler identities or change audit scores. Use closed rotations or stable copies of active files. Only import logs you are authorized to process.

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
