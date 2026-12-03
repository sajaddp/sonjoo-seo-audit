# Sonjoo v1.3.0 production benchmark

**In progress.** The published-executable results below are verified. The remaining matrix is pending. The previous session was interrupted during export round 2. Completed receipts were recovered, and the interrupted attempt is recorded separately.

## Release and fixtures

The published Linux x64 portable executable reports `sonjoo 1.3.0`. The release tag resolves to `1d0b97f8e8e09298cd23de2d010aee1a1f84c878`. The portable archive matched the published `SHA256SUMS`. Its SHA-256 is `9567387bb2ae4c906de8126558bbe76f1365deaf4953a9fcf028706ae7345455`. The extracted executable SHA-256 is `39bb77b1fc58fdfc2f869973db69ff2b7cb117a2d32e84564834a78ac77c38e6`. The executable lists 398 rules across 20 categories. Completed audit receipts record scoring model 10. [Release assets](https://github.com/sajaddp/sonjoo-seo-audit/releases/tag/v1.3.0)

The stock fixture generator and oracle are version 1 with seed 719777. The healthy fixture uses a four-child tree with up to two cross-links per page and a missing title on the first child. Mixed uses a three-child tree with up to three cross-links, a shared canonical, a redirect alias, expected terminal failures, transient 429 and 503 responses, and excluded private and filtered paths. Resource-heavy uses a six-child tree with up to 18 cross-links, roughly 12 KiB of generated body padding and three local resource references per page. These are deterministic synthetic graphs on loopback. `bodyBytes` in the fixture configuration controls padding. Full HTML document sizes include the surrounding markup and generated links. [Fixture generator and oracle](../../tests/fixtures/crawl_benchmark/generator.py)

## Measurement method

Each independently timed audit uses new application state and a fresh loopback fixture. The operating system's file caches retain their natural state. Workloads run serially. Fixture startup, calibration and output verification are outside the measured production interval. Whole-process CPU time is user plus system time from Linux process accounting, including descendants reaped by the measured process. Dashboard phase timings use live backend counters. CPU utilization divides total CPU seconds by elapsed wall seconds and expresses the result in one-core units. [Linux process accounting](https://man7.org/linux/man-pages/man2/getrusage.2.html)

Process-tree RSS sums simultaneous sampled resident pages and can count shared mappings more than once. PSS apportions shared pages. A PSS sample can miss processes that exit or are inaccessible during the read. Chromium uses multiple processes, so the backend RSS alone cannot describe rendering memory. The shared cgroup limits and counters describe the execution environment. They cannot isolate the workload's memory or bytes written. [Linux memory maps](https://man7.org/linux/man-pages/man5/proc_pid_smaps.5.html) · [Linux cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html) · [Chromium process model](https://chromium.googlesource.com/chromium/src/+/main/docs/process_model_and_site_isolation.md)

Logical file size and allocated filesystem blocks are separate quantities. Sampled peaks can miss short-lived files and anonymous temporary allocations that never appear in the directory. File allocation, process block-I/O counts and kernel-accounted bytes written have different meanings. [Linux process I/O](https://man7.org/linux/man-pages/man5/proc_pid_io.5.html) · [Linux stat fields](https://man7.org/linux/man-pages/man3/stat.3type.html)

Report medians, minima, maxima and median absolute deviations across valid measured samples. Warm-ups and invalid trials are retained separately. Throughput divides the actual verified page population or bytes by the timeframe measured for that specific operation. A fixture calibration measures request capacity under the configured host concurrency. Handler CPU and achieved demand help distinguish fixture saturation from a workload bottleneck. A polite crawl also includes its configured per-host pacing. [Experimental repetition](https://doi.org/10.1145/2464157.2464160) · [Crawler scheduling and politeness](https://research.google/pubs/mercator-a-scalable-extensible-web-crawler/)

## Environment

| Item | Observed value |
| --- | --- |
| Operating system and kernel | Debian GNU/Linux 13.7 (trixie), Linux 6.18.64 |
| CPU | AMD EPYC 9V74 80-Core Processor, x86-64 |
| Visible CPUs and affinity | Five logical CPUs, affinity `0–4` |
| Effective CPU budget | `cpu.max=400000 100000`, equivalent to four CPUs |
| System memory visible at capture | 18,440,076 KiB total, 17,064,808 KiB available |
| Effective memory limit | Shared cgroup v2 `memory.max=17179869184` (16 GiB) |
| Swap | No configured swap, shared `memory.swap.max=max` |
| Workspace | Overlayfs, 4,096-byte blocks, 42,539,032,576 bytes free at preflight |
| Toolchain | Rust 1.100.1, Cargo 1.100.1, LLVM 23.1.5 |
| Browser and driver | Chrome for Testing 143.0.7499.4, Playwright 1.57.0 |
| Harness runtimes | Python 3.12.14, Node.js 24.22.3 |

Record specifications with `cat /etc/os-release`, `uname -smr`, `lscpu`, `taskset -pc $$`, `head /proc/meminfo`, `cat /proc/swaps`, `cat /sys/fs/cgroup/{cpu.max,cpuset.cpus.effective,memory.max,memory.swap.max}`, `stat -f -c '%T %S' .`, `df -B1 .`, `rustc -vV`, `cargo --version`, the configured Chromium binary's `--version` and `node -p 'require("playwright/package.json").version'` from `tests/browser`. System-visible RAM describes the execution environment. The workload shares the separate 16 GiB cgroup cap.

The harness used a private PID and loopback network namespace for measured trials. There was no delegated writable memory cgroup. The requested enforced 8 GiB evaluation was blocked. Any sampled RSS watchdog listed in the raw receipts is advisory. It cannot establish an 8 GiB kernel memory limit.

## Verified measurements

### Complete 10,000-page CLI audit

The published CLI fetched the healthy fixture, evaluated applicable rules, saved the result to SQLite and wrote a direct JSON.GZ export. The crawl ceiling came from `crawler.max_pages = 10000` in TOML. The configuration used concurrency 20, per-host concurrency 5, zero pacing delays, standard robots handling, sitemap discovery off, Chromium off and external link probes off. Each measured run produced 10,000 pages and 70,013 fixture requests. There was one successful warm-up and three of three valid timed samples. Values in the table are medians, observed ranges and median absolute deviations.

| Metric | Median | Min–max | MAD |
| --- | ---: | ---: | ---: |
| Wall time (s) | 260.115 | 258.467–261.897 | 1.648 |
| Total CPU time (s) | 244.211 | 242.877–245.388 | 1.178 |
| CPU utilization (% of one CPU) | 93.886 | 93.696–93.969 | 0.083 |
| Complete audit throughput (pages/s) | 38.445 | 38.183–38.690 | 0.245 |
| Peak sampled Sonjoo and tree RSS (MiB) | 415.84 | 412.09–415.97 | 0.13 |
| Peak complete sampled PSS (MiB) | 415.50 | 403.86–415.66 | 0.16 |
| Peak allocated workspace (GiB) | 3.30464 | 3.30443–3.30468 | 0.00004 |
| Peak logical WAL size (GiB) | 1.64219 | 1.64210–1.64220 | 0.00001 |
| Peak allocated temporary storage (MiB) | 82.76 | 82.75–82.78 | 0.01 |
| Final allocated workspace (GiB) | 1.71398 | 1.71394–1.71409 | 0.00004 |
| Final SQLite file (GiB) | 1.63269 | 1.63260–1.63270 | 0.00001 |
| JSON.GZ export (MiB) | 83.28 | 83.22–83.35 | 0.06 |
| Last live leader write counter (GiB) | 5.113 | 5.029–5.123 | 0.009 |

Each trial matched the exact expected URLs, all 398 rule IDs and 3,980,000 full finding rows. A streaming verifier matched the ordered finding digests between each native SQLite audit and its decompressed export, found the seeded title failure and passed SQLite `quick_check`. Coverage and recorded score were stable. The Links category had different warning and failure counts across runs. Its failure count was 6,620, 6,624 or 6,640, with the corresponding difference in warnings. The receipts retain this variation. The cause remains unverified.

At this scale the timed audit averaged 269.2 requests/s and the same-boundary fixture calibration sustained 2,946.2 requests/s. The benchmark did not detect fixture saturation over the full audit. This aggregate rate does not resolve brief demand during collection. The CPU consumed nearly one core and the workspace peak included approximately 1.64 GiB of WAL. Both matter for planning. Per-function CPU costs were outside this measurement. All samples observed zero swap and no surviving workload processes after completion.

### Interrupted 10,000-page collection

A forced stop after 543 commits left 1,961 pending records and four requests whose page results had yet to commit. The fresh process retried all four requested but uncommitted pages and zero committed pages. It completed the 10,000-record snapshot and left no pending records. SQLite integrity checking and the unchanged recovery verifier passed. This was one measured interruption with a separate verifier qualification.

| Metric | Checkpoint stage | Resume stage |
| --- | ---: | ---: |
| Wall time (s) | 0.402 | 6.101 |
| CPU time (s) | 0.301 | 5.503 |
| Peak sampled RSS (MiB) | 22.32 | 49.28 |
| Peak sampled PSS (MiB) | 20.80 | 48.26 |
| Peak allocated workspace (MiB) | 6.30 | 71.93 |
| Final allocated workspace (MiB) | 6.30 | 68.36 |

At the stop, the journal held 2,367,488 logical bytes and its WAL held 4,177,712 logical bytes. Resume ended with a 41,586,688-byte logical journal, an empty WAL and a verified JSON snapshot. No temporary files or application descendants remained. The observer could not read the exited leader's write-byte counter. The raw receipt retains the separate block-operation counts.

### Dashboard and HTTP API

Each row has five of five verified measured samples and a warm-up. The app ran with the healthy fixture, all rules, standard robots handling, zero pacing delays, no crawl rendering and no external links. Concurrency and per-host concurrency were 3/3 at 100 pages and 10/5 at 1,000. The client verified the exact inventory, model 10, rule coverage, seeded title evidence and the actual browser's complete displayed inventory. It exercised the overview and Fix Queue, pagination, filtering, URL and rule evidence, and Site Architecture. A retained run had no history entry before the separate save request.

Each cell gives the median, then the observed range and MAD in parentheses.

| Pages and persistence | Audit wall (s) | Audit CPU (s, backend) | Audit throughput (pages/s) | Backend peak RSS (MiB) | Chromium presentation peak RSS (MiB) | Combined presentation peak RSS (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 100, saved on completion | 1.880 (1.745–2.039, .063) | 1.740 (1.620–1.850, .070) | 53.19 (49.03–57.31, 1.84) | 65.09 (64.20–65.67, .59) | 800.30 (797.24–808.77, 3.06) | 939.64 (934.96–947.20, 4.49) |
| 100, retained | 1.491 (1.333–1.567, .075) | 1.290 (1.200–1.390, .090) | 67.05 (63.83–75.03, 3.22) | 68.26 (63.71–71.42, 1.29) | 799.69 (796.22–802.83, 2.99) | 935.75 (927.26–938.64, 2.10) |
| 1,000, saved on completion | 20.194 (19.505–20.729, .051) | 18.770 (18.160–19.340, .070) | 49.52 (48.24–51.27, .12) | 117.28 (114.41–126.11, 2.87) | 801.28 (796.90–814.05, 4.15) | 989.85 (987.71–1,006.28, 2.14) |
| 1,000, retained | 14.757 (13.649–15.935, .436) | 13.400 (12.580–14.530, .450) | 67.76 (62.76–73.27, 2.07) | 109.38 (106.26–113.96, 3.12) | 801.68 (797.61–812.93, 1.96) | 977.45 (968.60–984.67, 6.13) |

Backend RSS covers the full app session. Browser RSS covers the Chromium role. The combined estimate aligns overlapping backend and presentation samples and includes the browser driver. The browser opened after audit completion and the first direct HTTP queries. Audit wall time ends when polling observes completion.

| Pages and persistence | Audit through completed presentation (s) | Warm API-state browser presentation (s) | Direct architecture response (s) | Retained save response (s) |
| --- | ---: | ---: | ---: | ---: |
| 100, saved on completion | 3.909 (3.767–4.006, .012) | 1.750 (1.652–1.936, .053) | .0047 (.0043–.0074, .0004) | — |
| 100, retained | 3.359 (3.133–3.443, .084) | 1.695 (1.640–1.857, .055) | .0044 (.0042–.0050, .0002) | .358 (.331–.470, .027) |
| 1,000, saved on completion | 25.978 (25.707–26.387, .244) | 3.934 (3.446–4.152, .201) | .0278 (.0275–.1198, .0003) | — |
| 1,000, retained | 18.808 (17.462–20.128, .457) | 3.109 (2.796–3.137, .029) | .0297 (.0290–.0483, .0006) | 4.231 (4.108–4.390, .091) |

Browser timings include driven UI waits and browser startup. The warm API state already held the first query results. The combined session includes direct HTTP queries before browser presentation. Retained-save occurred after presentation. Immediate post-exit WAL medians for that path were 16.71 MiB at 100 pages and 168.06 MiB at 1,000 pages. For automatic saving the post-exit WAL was zero. Processes exited and there was no observed swap. The raw samples separate whole-session CPU and storage from each request and browser action.

## Pending workloads

| Workload | Recovered state |
| --- | --- |
| Published saved-report exports | 11 valid warm-ups and 13 valid timed runs across 11 paths. Each path still needs additional repetitions. |
| Complete rendered audits | 100 and 1,000 pages pending. |
| MCP audit and report retrieval | 100 and 1,000 pages pending. |
| Resource-heavy audit | 1,000 pages pending. |
| Published collection and remaining CLI audits | Healthy and mixed collection and the 100- and 1,000-page CLI audit cohorts pending. |
| Dedicated 8 GiB evaluation | Blocked by unavailable cgroup delegation. |

## Preserved source-build measurements

The existing source build measured commit `7a7a4daf154a37ef5aae7b9f5c1b6f448ce9a81e`. Its workloads differ from the published executable cohorts above and retain their original scope, settings and measurement boundaries. Keep them separate from any v1.3.0 statistics. The stock collection row covers the collection phase. The saved CLI audit uses uncompressed JSON. The export source is a separately seeded, saved 1,000-page audit. The original report records the full provenance and reproduction commands. [Source-build receipts and method](https://github.com/sajaddp/sonjoo-seo-audit/blob/6ad5d2fed97b807e9a3e3b4772990a4d93144a6b/docs/benchmark-results/current.md)

The unmodified stock driver used fixture version 1 and seed 719777 on loopback. Each case had one warm-up and five scheduled measured repetitions. Values are median (minimum–maximum) across valid measured samples.

| Workload | Valid / scheduled | Stock verdict | Wall (s) | CPU (s) | HTML pages/s | Peak RSS (MiB) | Peak workspace (MiB) |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| Saved CLI audit and JSON export, 1,000 healthy records | 5 / 5 | Passed | 25.38 (23.80–30.38) | 22.70 (21.59–27.09) | 39.40 (32.92–42.02) | 90.15 (89.49–90.42) | 349.47 (349.40–349.51) |
| Crawl collection, 10,000 mixed records | 5 / 5 | Passed | 5.52 (4.84–5.98) | 5.78 (5.30–6.37) | 1,811.65 (1,672.36–2,066.22) | 393.93 (393.17–394.03) | 2.71 (2.71–2.71) |

HTML throughput divides eligible pages by each sample’s production elapsed time. The 1,000-record audit saved SQLite and exported complete JSON with all configured rules. The 10,000-record workload exercises collection and validates the expected mixed inventory at the production crawl ceiling.

### Source-build saved audit exports

Each export received a fresh copy of the same native SQLite audit with 1,000 pages and 398,000 rule results. Each path ran five measured trials after one warm-up. The client verified HTTP status, headers, and body length for every Dashboard download.

| Workload | Wall (s) | CPU (s) | Peak RSS (MiB) | Peak workspace (MiB) | Output (MiB) | Output (MiB/s) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Saved CLI JSON | 2.61 (2.26–2.96) | 2.61 (2.25–2.95) | 32.47 (32.34–32.71) | 535.77 (424.48–551.09) | 193.51 | 74.04 (65.30–85.68) |
| Saved CLI JSON.GZ | 2.24 (1.86–2.85) | 2.24 (1.85–2.80) | 32.69 (32.24–33.02) | 175.96 (175.96–176.40) | 8.74 | 3.89 (3.06–4.71) |
| Dashboard JSON download | 2.26 (2.17–2.80) | 2.17 (2.11–2.71) | 37.61 (37.36–37.91) | 360.74 (360.74–360.74) | 193.51 | 85.76 (69.17–89.07) |
| Dashboard JSON.GZ download | 2.15 (2.03–2.41) | 2.15 (2.03–2.36) | 38.46 (38.25–38.68) | 175.83 (174.99–175.83) | 8.74 | 4.07 (3.63–4.30) |
| Dashboard Client PDF download | 2.61 (2.49–3.24) | 3.16 (3.03–3.85) | 1,044.72 (983.14–1,046.31) | 172.16 (170.74–174.75) | 0.28 | 0.11 (0.09–0.11) |

Complete representative JSON documents matched across CLI and Dashboard, including the decompressed gzip exports. PDF bytes matched across measured repeats after masking Chromium creation and modification timestamps. The archive retains export process, child, workspace, WAL and cleanup samples.

## Reproduction and evidence

Use the official Linux x64 archive and verify it against the release's `SHA256SUMS`. Use the fixture generator, scenarios and oracle from the tagged source. The [benchmark guide](../CRAWL_BENCHMARK.md) documents the stock profiles and recovery verifier. The published executable can run a complete 10,000-page audit directly.

```sh
# In one terminal from the checked-out release source
python3 tests/fixtures/crawl_benchmark/generator.py serve healthy 10000
```

```sh
# In another terminal, with the printed origin and verified executable
export SONJOO_HOME=$(mktemp -d)
cat > "$SONJOO_HOME/fixture.toml" <<'TOML'
[crawler]
max_pages = 10000
concurrency = 20
per_host_concurrency = 5
delay_ms = 0
per_host_delay_ms = 0
[external_links]
enabled = false
TOML
sonjoo audit "$ORIGIN/" --crawl --save --format json.gz \
  --output "$SONJOO_HOME/audit.json.gz" --config "$SONJOO_HOME/fixture.toml" --fail-under 0
```

Use a new fixture and application directory for each trial. The measurement harness and per-trial receipts are retained in the benchmark workspace, including the first warm-up and the isolated timed series. The evidence includes checksums, commands, requests, native/export digest comparison and raw samples. Public artifact retention has yet to be established.
