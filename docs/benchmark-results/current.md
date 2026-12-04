# Sonjoo v1.3.0 production benchmark

The published executable completed a 10,000-page healthy audit in 260.1 s at the median, including SQLite persistence and compressed export. The 10,000-page collection command took 5.90 s with zero pacing delays. The fully rendered 1,000-page audit took 331.7 s at the median and reached about 1.47 GiB of sampled tree RSS. The dedicated 8 GiB evaluation was blocked. The report records separate correctness findings for link-depth scheduling and saved MCP severity presentation.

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
| System memory visible at capture | 18,440,076 KiB total, 17,064,808 KiB available at initial preflight and 16,991,188 KiB at resume |
| Effective memory limit | Shared cgroup v2 `memory.max=17179869184` (16 GiB) |
| Swap | No configured swap, shared `memory.swap.max=max` |
| Workspace | Overlayfs, 4,096-byte blocks, 42,539,032,576 bytes free at initial preflight and 39,560,863,744 bytes at resume |
| Toolchain | Rust 1.100.1, Cargo 1.100.1, LLVM 23.1.5 |
| Browser and driver | Chrome for Testing 143.0.7499.4, Playwright 1.57.0 |
| Harness runtimes | Python 3.12.14, Node.js 24.22.3 |

Record specifications with `cat /etc/os-release`, `uname -smr`, `lscpu`, `taskset -pc $$`, `head /proc/meminfo`, `cat /proc/swaps`, `cat /sys/fs/cgroup/{cpu.max,cpuset.cpus.effective,memory.max,memory.swap.max}`, `stat -f -c '%T %S' .`, `df -B1 .`, `rustc -vV`, `cargo --version`, the configured Chromium binary's `--version` and `node -p 'require("playwright/package.json").version'` from `tests/browser`. System-visible RAM describes the execution environment. The workload shares the separate 16 GiB cgroup cap.

The harness used a private PID and loopback network namespace for measured trials. There was no delegated writable memory cgroup. The requested enforced 8 GiB evaluation was blocked. Any sampled RSS watchdog listed in the raw receipts is advisory. It cannot establish an 8 GiB kernel memory limit.

## Verified measurements

### Published CLI crawl collection

`sonjoo crawl` includes fetches, durable journal writes and a final snapshot. It uses no audit-rule analysis. The 100-page polite cases retained the default 100 ms crawl delay, 200 ms per-host delay and two concurrent requests per host. The separately labeled local-throughput cases used zero pacing delays, concurrency 3, 10 and 20 by size, and per-host concurrency of at most 5. All kept robots enforcement on and sitemap discovery off. The mixed fixture used the stock 1,000 ms timeout and `/filtered` exclusion. Values are median (min–max, MAD).

| Records, fixture and policy | Valid / attempted | Status | Wall (s) | CPU (s) | Eligible HTML pages/s | Peak sampled RSS (MiB) | Peak allocated workspace (MiB) |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 100, healthy, polite | 5 / 5 | passed | 19.853 (19.847–19.859, 0.004) | 0.224 (0.206–0.246, 0.017) | 5.04 (5.04–5.04, 0.00) | 22.55 (21.09–22.98, 0.43) | 2.40 (2.40–2.40, 0.00) |
| 100, healthy, local throughput | 5 / 5 | passed | 0.102 (0.081–0.102, 0.000) | 0.062 (0.060–0.069, 0.002) | 984.19 (983.13–1229.79, 1.06) | 21.69 (21.24–22.05, 0.21) | 0.71 (0.71–0.71, 0.00) |
| 100, mixed, polite | 5 / 5 | passed | 20.251 (20.242–20.263, 0.009) | 0.221 (0.205–0.246, 0.010) | 4.74 (4.74–4.74, 0.00) | 22.64 (21.50–23.41, 0.21) | 2.40 (2.40–2.40, 0.00) |
| 100, mixed, local throughput | 5 / 5 | passed | 1.088 (1.069–1.210, 0.000) | 0.091 (0.074–0.111, 0.013) | 88.21 (79.33–89.84, 0.03) | 22.09 (21.52–22.32, 0.24) | 2.41 (2.41–2.43, 0.00) |
| 1,000, healthy, local throughput | 5 / 5 | passed | 0.625 (0.589–0.650, 0.020) | 0.521 (0.509–0.584, 0.013) | 1600.87 (1538.82–1699.11, 52.30) | 26.20 (25.79–26.94, 0.36) | 7.21 (6.84–7.23, 0.01) |
| 1,000, mixed, local throughput | 5 / 5 | passed | 1.390 (1.357–1.432, 0.028) | 0.552 (0.542–0.564, 0.006) | 716.75 (695.31–734.06, 14.60) | 26.91 (25.91–27.15, 0.24) | 7.80 (7.79–7.82, 0.01) |
| 10,000, healthy, local throughput | 3 / 3 | passed | 5.902 (5.778–5.902, 0.000) | 5.392 (5.364–5.468, 0.028) | 1694.32 (1694.20–1730.62, 0.12) | 52.25 (52.16–52.58, 0.09) | 68.34 (68.34–68.34, 0.00) |
| 10,000, mixed, local throughput | 3 / 3 | passed | 6.519 (6.466–6.713, 0.053) | 5.450 (5.359–5.589, 0.091) | 1533.34 (1489.05–1546.01, 12.66) | 52.21 (52.04–52.59, 0.17) | 71.29 (71.28–71.29, 0.00) |

The fixture oracle verified the scheduled and terminal inventory, page status, captured anchor targets, canonicals and journal integrity. For a healthy case, all scheduled pages produced eligible HTML. For a mixed case, one scheduled URL timed out, two returned terminal HTTP errors and one was a redirect alias. A mixed (N)-record case ended with (N) terminal crawl records, (N-1) returned responses and (N-4) eligible HTML pages. The requests also include the configured transient retries and auxiliary probes. Throughput divides eligible pages by whole-command wall time. The healthy 100-page local-throughput cohort ended before the detailed sampler captured a representative PSS or transient workspace peak. The mixed 100- and 1,000-page calibration waits for the deliberate 1.25 s late response. The application uses a one-second timeout, so their request-rate ratios cannot establish fixture headroom. The healthy 10,000-page case sustained about 1,695 requests/s against 2,763 requests/s in calibration. The mixed 10,000-page case sustained about 1,535 requests/s against 1,924 requests/s in calibration. The raw series preserve each observed input, outcome and sample.

### Complete 100- and 1,000-page CLI audits

These healthy cases used the local-throughput policy, model 10, all rules, SQLite persistence and direct JSON.GZ output. The verifier checked the exact fixture inventory, row counts, complete finding digests between SQLite and export, and SQLite `quick_check` for each measured sample. Values are median (min–max, MAD).

| Pages | Valid / attempted | Wall (s) | CPU (s) | Audit pages/s | Peak sampled RSS (MiB) | Peak allocated workspace (MiB) | Final SQLite (MiB) | JSON.GZ (MiB) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 5 / 5 | 2.073 (1.973–2.397, 0.100) | 1.849 (1.777–2.153, 0.072) | 48.25 (41.73–50.69, 2.44) | 58.41 (51.32–59.01, 0.60) | 17.53 (17.53–32.69, 0.00) | 16.67 (16.66–16.67, 0.00) | 0.85 (0.85–0.86, 0.00) |
| 1,000 | 5 / 5 | 20.658 (20.598–20.846, 0.047) | 19.020 (18.937–19.224, 0.035) | 48.41 (47.97–48.55, 0.11) | 89.45 (89.07–90.85, 0.38) | 324.90 (301.22–338.39, 5.50) | 167.19 (167.18–167.21, 0.02) | 8.31 (8.30–8.33, 0.01) |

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

Each trial matched the exact expected URLs, all 398 rule IDs and 3,980,000 full finding rows. A streaming verifier matched the ordered finding digests between each native SQLite audit and its decompressed export, found the seeded title failure and passed SQLite `quick_check`. Coverage and recorded score were stable. The Links category had different warning and failure counts across runs. Its failure count was 6,620, 6,624 or 6,640, with the corresponding difference in warnings. The receipts retain this variation. A single measured 1,000-page CLI trial also had two more Links warnings and two fewer passes than the other four. A focused reproduction below identifies a completion-order mechanism.

At this scale the timed audit averaged 269.2 requests/s and the same-boundary fixture calibration sustained 2,946.2 requests/s. The benchmark did not detect fixture saturation over the full audit. This aggregate rate does not resolve brief demand during collection. The CPU consumed nearly one core and the workspace peak included approximately 1.64 GiB of WAL. Both matter for planning. Per-function CPU costs were outside this measurement. All samples observed zero swap and no surviving workload processes after completion.

### Link severity reproducibility

The affected Links counts varied across independent runs with the same 10,000 URLs, request histograms and measured and unmeasured totals. An independent shortest-path calculation on the 10,000-page fixture gives `links-depth` counts of 170 passes, 3,210 warnings and 6,620 failures. Together with the fixture's other static Links checks, these counts match the Links totals in one timed run and the warm-up.

The published executable reproduced a warning-to-failure change using a separate 10-page graph. Every page returned HTTP 200 in both trials, with identical per-path request counts. Delaying the first response of the longer branch by 350 ms gave the common target depth 4 and a warning. Delaying the shorter branch by the same amount gave depth 6 and a failure. The collector stores the first discovered depth, and `links-depth` reads that depth when sitemap discovery is off. This establishes that concurrent completion order can change the finding even while the graph's shortest path remains four clicks. The 10,000-page receipts retain category totals and ordered digests. Attribution for each individual changed row remains unverified. [Discovery path](https://github.com/sajaddp/sonjoo-seo-audit/blob/1d0b97f8e8e09298cd23de2d010aee1a1f84c878/src/crawler.rs#L461-L467) · [Rule source](https://github.com/sajaddp/sonjoo-seo-audit/blob/1d0b97f8e8e09298cd23de2d010aee1a1f84c878/src/rules/group3.rs#L2081-L2103) · [Focused reproducer](https://github.com/sajaddp/sonjoo-seo-audit/blob/7c2ea0593ca4915d26683d01a493268e396a0120/scripts/benchmark_link_depth_order.py)

```sh
git show 7c2ea0593ca4915d26683d01a493268e396a0120:scripts/benchmark_link_depth_order.py > /tmp/sonjoo-v1.3.0-depth-order.py
python3 /tmp/sonjoo-v1.3.0-depth-order.py /path/to/verified/sonjoo ./depth-order-receipts
```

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

Each row has five of five verified measured samples and a warm-up. The app ran with the healthy fixture, all rules, standard robots handling, zero pacing delays, no crawl rendering and no external links. Concurrency and per-host concurrency were 3/3 at 100 pages and 10/5 at 1,000. The client verified the exact inventory through the paginated API, as well as model 10, rule coverage and seeded title evidence. Chromium verified the inventory total, first- and second-page presentation, filtering, the overview, Fix Queue, page evidence and Site Architecture. A retained run had no history entry before the separate save request.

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

Browser timings include driven UI waits and browser startup. The warm API state already held the first query results. The combined session includes direct HTTP queries before browser presentation. Retained-save occurred after presentation. Immediate post-exit WAL medians for that path were 16.71 MiB at 100 pages and 168.07 MiB at 1,000 pages. For automatic saving the post-exit WAL was zero. Processes exited and there was no observed swap. The raw samples separate whole-session CPU and storage from each request and browser action.

### Saved-report exports

Every path used a copy of the same verified 1,000-page native audit with 398,000 rule rows. The 11 warm-ups and 51 timed samples passed. An additional HTML attempt was interrupted by the execution controller and its partial trace is retained. The timed HTTP boundary runs through response delivery and writing the body. The CPU and resource counters cover the observed CLI or server tree. Peak workspace includes the audit database copy. Numbers are median (min–max, MAD).

| Export | Valid / attempted | Wall (s) | CPU (s) | Peak tree RSS (MiB) | Peak workspace (MiB) | Output (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP JSON | 5 / 5 | 2.103 (2.039–2.788, 0.039) | 1.998 (1.990–2.382, 0.008) | 37.09 (34.52–38.26, 1.17) | 507.53 (379.09–545.09, 37.56) | 193.514 (193.514–193.514, 0.000) |
| HTTP JSON.GZ | 5 / 5 | 2.028 (1.967–2.071, 0.024) | 2.039 (1.961–2.068, 0.029) | 37.92 (35.45–39.02, 1.10) | 175.89 (175.89–175.89, 0.00) | 8.747 (8.747–8.747, 0.000) |
| HTTP HTML | 5 / 6 | 9.762 (9.502–10.246, 0.260) | 9.382 (9.180–9.707, 0.160) | 46.73 (43.86–47.07, 0.22) | 581.62 (581.25–585.00, 0.38) | 219.793 (219.793–219.793, 0.000) |
| Client PDF | 3 / 3 | 2.509 (2.464–2.531, 0.022) | 3.029 (2.948–3.342, 0.081) | 1040.32 (1029.28–1049.33, 9.02) | 170.20 (170.20–170.50, 0.00) | 0.285 (0.285–0.285, 0.000) |
| Branded PDF | 3 / 3 | 2.541 (2.375–2.668, 0.127) | 3.239 (2.937–3.398, 0.159) | 1047.38 (1046.65–1051.41, 0.73) | 170.45 (170.20–170.47, 0.02) | 0.293 (0.293–0.293, 0.000) |
| HTTP XLSX | 5 / 5 | 1.956 (1.862–2.034, 0.054) | 1.921 (1.870–2.003, 0.047) | 36.47 (33.74–36.98, 0.51) | 167.27 (167.27–167.27, 0.00) | 0.126 (0.126–0.126, 0.000) |
| HTTP Markdown | 5 / 5 | 4.117 (3.759–5.671, 0.358) | 4.073 (3.748–5.631, 0.325) | 963.53 (960.06–963.71, 0.18) | 167.17 (167.17–167.17, 0.00) | 0.030 (0.030–0.030, 0.000) |
| HTTP AI-readable text | 5 / 5 | 4.274 (3.837–4.990, 0.373) | 4.243 (3.828–4.953, 0.362) | 963.61 (960.57–963.71, 0.10) | 167.18 (167.18–167.18, 0.00) | 0.045 (0.045–0.045, 0.000) |
| CLI console | 5 / 5 | 4.472 (3.480–4.706, 0.234) | 4.375 (3.434–4.658, 0.283) | 953.03 (950.88–953.30, 0.24) | 167.18 (167.18–167.18, 0.00) | 0.040 (0.040–0.040, 0.000) |
| CLI JSON | 5 / 5 | 1.981 (1.813–2.292, 0.168) | 1.960 (1.797–2.270, 0.163) | 33.48 (30.66–34.11, 0.49) | 455.07 (360.65–498.93, 42.45) | 193.514 (193.514–193.514, 0.000) |
| CLI JSON.GZ | 5 / 5 | 2.001 (1.898–2.094, 0.043) | 1.984 (1.891–2.079, 0.048) | 34.45 (30.29–34.81, 0.36) | 175.89 (175.89–175.89, 0.00) | 8.747 (8.747–8.747, 0.000) |

Client and Branded PDF had median sampled Chromium RSS of 1,016.4 MiB and 1,025.4 MiB, respectively. Their receipts include readable text and, for Branded PDF, the requested client name and an embedded image with the supplied logo dimensions. The XLSX verifier checked the workbook ZIP and worksheets. The small Markdown, AI-readable text and console outputs still used roughly 0.93 GiB of process RSS. On these paths v1.3.0 loads the stored report before rendering the selected text view. JSON.GZ reduced the delivered body from 193.51 MiB to 8.75 MiB and retained the recorded report.

For representative CLI and HTTP JSON/JSON.GZ outputs, all bytes matched after sorting the keys of the unordered 20-entry `categoryWeights` map and ignoring an optional terminal newline. The gzip integrity check observed compressed output directly and verified the source database after deliberate client disconnects. Both interrupted HTTP exports released their files and descriptors, and a subsequent gzip export completed.

### Chromium-rendered audits

The published CLI ran `audit --crawl --render --save --format json` against the stock rendered fixture at concurrency 3, with no external link checks. Chromium ran in the stock benchmark's no-sandbox mode inside a private process and loopback network namespace. The original fixture generates links in JavaScript and also supplies matching source links. The verifier checks actual browser runs, local asset requests and the exact inventory.

| Pages | Valid / attempted | Wall (s) | CPU (s) | Complete audit throughput (pages/s) | Peak tree RSS (MiB) | Peak Chromium RSS (MiB) | Peak complete sampled PSS (MiB) | Peak workspace (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 3 / 3 | 36.875 (34.833–37.044, 0.169) | 60.025 (57.857–61.395, 1.369) | 2.712 (2.699–2.871, 0.012) | 1,508.97 (1,507.71–1,511.10, 1.26) | 1,474.99 (1,468.63–1,476.23, 1.24) | 500.67 (484.13–503.47, 2.80) | 36.18 (36.17–36.20, 0.01) |
| 1,000 | 3 / 3 | 331.730 (331.276–331.872, 0.142) | 557.171 (551.799–557.681, 0.511) | 3.015 (3.013–3.019, 0.001) | 1,507.34 (1,504.99–1,517.97, 2.36) | 1,470.81 (1,468.37–1,477.33, 2.44) | 517.59 (511.82–520.63, 3.04) | 361.88 (361.79–361.89, 0.00) |

Each 100-page trial rendered all 100 pages and requested each of the JavaScript, CSS and SVG assets 100 times. All 398 rule IDs were present. There were no unavailable page renders, surviving application descendants or observed swap. The first sampled Chromium process appeared 20.6 ms after command start at the median. Median sampled Chromium-role CPU was 51.35 s. This lower bound sums last live process CPU ticks. The whole-tree exit CPU is reported separately. Values in the table are median (min–max, MAD).

All three 1,000-page trials rendered every page and made 11,015 fixture requests per trial. Each trial verified 398,000 result rows in both JSON and SQLite, all 20 categories and SQLite `quick_check`. Median logical WAL was 173.03 MiB at peak and zero after exit. The first sampled Chromium process appeared after 20.7 ms at the median. Median sampled Chromium-role CPU was 474.03 s. All measured trials ended with zero surviving descendants and zero observed swap.

An untimed diagnostic used the same adapted fixture for a rendered audit and an unrendered no-save control. It removed the test URL's source HTML anchors while keeping the JavaScript-generated anchors. The unrendered control reached 99 URLs and made zero requests for the target. The rendered audit reached all 100. Its evidence records JavaScript discovery and the target's own canonical declaration, which was available after the page was reached. The initial checker expected only the JavaScript label. Both the checker failure and the verified control remain in the receipts.

### MCP audits and retrieval

Each saved or retained case used a fresh MCP stdio server with the healthy fixture, all rules, concurrency 10, per-host concurrency 5, zero pacing delays, no external probes, no audit rendering and a 3,600-second collection budget. The client verified schema, compact summaries and seeded per-page evidence. Within each saved run the CLI compact projection of the same audit matched. At 1,000 pages, pairwise checks against equivalent CLI and Dashboard runs agreed on the shared score, coverage and seeded title-failure fields. CLI and Dashboard made identical requests by method and path. MCP used one additional robots request and one fewer entry-page request than the Dashboard in that matched cohort. The 100-page interfaces use different concurrency settings. Values are median (min–max, MAD).

| Pages and persistence | Valid / attempted | Audit completion upper bound (s) | Client session (s) | Process-tree CPU (s) | Peak sampled RSS (MiB) | Peak complete sampled PSS (MiB) | Peak workspace (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100, saved | 5 / 5 | 1.953 (1.883–2.140, 0.021) | 2.981 (2.939–3.243, 0.042) | 2.763 (2.731–2.992, 0.032) | 53.62 (51.26–58.88, 2.12) | 50.37 (50.00–52.32, 0.27) | 16.71 (16.68–16.71, 0.01) |
| 100, retained | 5 / 5 | 1.614 (1.514–1.624, 0.002) | 2.008 (1.923–2.034, 0.007) | 1.762 (1.721–1.782, 0.019) | 50.04 (49.52–50.36, 0.33) | 49.12 (48.63–49.56, 0.21) | 0.46 (0.45–0.46, 0.00) |
| 1,000, saved | 5 / 5 | 20.313 (19.719–21.108, 0.127) | 30.385 (29.687–31.540, 0.084) | 28.843 (28.243–29.820, 0.188) | 87.96 (83.51–101.77, 4.45) | 83.11 (82.53–101.10, 0.58) | 315.53 (302.93–338.37, 12.60) |
| 1,000, retained | 5 / 5 | 15.818 (15.511–16.346, 0.188) | 19.981 (19.498–20.457, 0.344) | 18.366 (18.031–18.887, 0.266) | 83.03 (82.72–93.63, 0.28) | 82.48 (82.17–91.85, 0.25) | 3.64 (3.62–3.65, 0.01) |

The first completion poll bounds app completion. Polling ran every 100 ms. The client session includes process startup, discovery, submission, polling and report calls. At 1,000 pages, saved and retained grouped findings took median 2.195 s and 1.282 s and returned about 48.2 kB including the wire envelope. The saved and retained compact `get_findings` summary-v2 calls took median 1.814 s and 0.208 ms. Each produced a 1,422-byte response. The saved compact path streams the stored report to build the projection. The retained path uses the projection already in memory. Individual rule-page evidence took median 1.86 ms and 49.84 ms. The raw series has per-call statistics and wire byte counts. All audited fixture pages were requested. The observed processes exited with zero swap and no surviving descendants.

The saved AI-readable MCP report overstated the severity of `core-title-length` within the same audit. Structured `get_findings` reported one failure and 999 warnings on the 1,000-page fixture. Saved `get_audit` printed a single critical issue affecting all 1,000 pages. The retained text kept one critical and 999 warning pages. The 100-page counterpart showed the same classification difference with 99 warnings. The discrepancy was reproduced in all ten measured saved sessions against their own audit IDs. The saved AI path renders an aggregate row with the worst status and the combined affected-page count. The structured rows preserve the separate severity counts. [Saved and retained report routes](https://github.com/sajaddp/sonjoo-seo-audit/blob/1d0b97f8e8e09298cd23de2d010aee1a1f84c878/src/mcp.rs#L1004-L1021) · [Saved per-rule aggregation](https://github.com/sajaddp/sonjoo-seo-audit/blob/1d0b97f8e8e09298cd23de2d010aee1a1f84c878/src/storage/detail.rs#L39-L68)

### Resource-heavy 1,000-page audit

The non-rendered audit used concurrency 10, per-host concurrency 5, zero pacing delays, standard robots handling and disabled external link probes. It saved to SQLite and wrote JSON.GZ directly. The fixture's source HTML ranged from 14,269 to 14,697 bytes per page, with a median of 14,447 bytes and 19 navigation anchors. The healthy 1,000-page fixture has a median of 2,248 bytes and three navigation anchors per page. Resource-heavy pages reference a script, stylesheet and SVG. Each timed audit made one distinct HEAD asset probe and no GET requests for those assets. Chromium workloads above exercise actual asset retrieval.

| Valid / attempted | Wall (s) | Total CPU (s) | Audit throughput (pages/s) | Peak RSS (MiB) | Peak complete sampled PSS (MiB) | Peak allocated workspace (MiB) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 3 / 3 | 36.009 (35.982–36.292, 0.027) | 34.281 (34.158–34.453, 0.123) | 27.77 (27.55–27.79, 0.02) | 147.85 (147.49–147.85, 0.00) | 147.16 (146.98–147.31, 0.14) | 347.52 (347.44–347.52, 0.01) |

Each audit verified all 1,000 expected URLs and 398,000 rule rows, matching ordered digests within the saved SQLite and compressed export pair. Each passed SQLite `quick_check`, made 7,014 fixture requests and showed zero swap or surviving descendants. Median final allocated workspace was 180.35 MiB, the native database was 171.67 MiB, peak logical WAL was 172.61 MiB and the compressed export was 8.67 MiB. The fixture calibration sustained 2,700 requests/s. The complete audit made about 195 requests/s.

## Limitations and independent review

The timed matrix contains 150 valid observations, including the single focused recovery trial. The execution controller interrupted one earlier HTML export attempt. Its partial trace remains separate from the valid timing samples. Ordinary cohorts have five measured repetitions and expensive cohorts have three. The JavaScript discovery control and Links reproduction are separate correctness diagnostics.

The independent reviewer recalculated resource statistics from individual receipts and checked the exact executable, fixture inventories, request counts, exported evidence, cleanup and sampling boundaries. JSON agreement is scoped to the paired storage and export within each audit. The matched CLI, Dashboard and MCP comparisons cover shared fields and seeded evidence. The two verified release behaviors above remain observable in the published binary.

An enforced 8 GiB workload test was unavailable. The observed memory measures apply to the shared 16 GiB environment and reported workloads. Sampling can miss transient peaks. These loopback tests establish behavior at the supported limits under the stated fixture and pacing policies. Live network performance and broader sites can differ.

## Preserved source-build measurements

The existing source build measured commit `7a7a4daf154a37ef5aae7b9f5c1b6f448ce9a81e`. Its workloads differ from the published executable cohorts above and retain their original scope, settings and measurement boundaries. Keep them separate from any v1.3.0 statistics. The stock collection row covers the collection phase. The saved CLI audit uses uncompressed JSON. The export source is a separately seeded, saved 1,000-page audit. The original report records the full provenance and reproduction commands. [Source-build receipts and method](https://github.com/sajaddp/sonjoo-seo-audit/blob/6ad5d2fed97b807e9a3e3b4772990a4d93144a6b/docs/benchmark-results/current.md)

The unmodified stock driver used fixture version 1 and seed 719777 on loopback. Each case had one warm-up and five scheduled measured repetitions. Values are median (minimum–maximum) across valid measured samples.

| Workload | Valid / scheduled | Stock verdict | Wall (s) | CPU (s) | HTML pages/s | Peak RSS (MiB) | Peak workspace (MiB) |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| Saved CLI audit and JSON export, 1,000 healthy records | 5 / 5 | Passed | 25.38 (23.80–30.38) | 22.70 (21.59–27.09) | 39.40 (32.92–42.02) | 90.15 (89.49–90.42) | 349.47 (349.40–349.51) |
| Crawl collection, 10,000 mixed records | 5 / 5 | Passed | 5.52 (4.84–5.98) | 5.78 (5.30–6.37) | 1,811.65 (1,672.36–2,066.22) | 393.93 (393.17–394.03) | 2.71 (2.71–2.71) |

HTML throughput divides eligible pages by each sample’s production elapsed time. The 1,000-record audit saved SQLite and exported complete JSON with all configured rules. The 10,000-record workload exercises collection and validates the expected mixed inventory at the production crawl ceiling.

The published saved-export cohort above now supplies the current measurements for the same export paths. The original source-build report preserves its own results.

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

Use a new fixture and application directory for each trial. The private benchmark handoff includes `sonjoo-v1.3.0-deep-evidence.tar.gz` with SHA-256 `2f4fbb6205c853445b0f77794ed81cf81a5e35adb228be1e79422336a04bc9e1`. It contains the exact harness, `REPRODUCE.md`, raw per-trial receipts, process samples, request counts, native/export digest comparisons, independent checks and the interrupted attempt. Verify each archived member with `sha256sum --strict --check SHA256SUMS` after extraction. Large generated databases and reports are represented by their verified digests and integrity receipts.

The bundle is available through the benchmark workspace handoff. Retrieval requires access to that workspace. Public download and long-term retention were unavailable.
