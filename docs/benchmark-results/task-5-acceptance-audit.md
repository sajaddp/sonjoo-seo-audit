# Task 5 acceptance audit

**NO-GO.** PR #32 is not ready for release acceptance. The branch does not contain the approved unified execution pipeline, so no post-unification candidate could be frozen. The latest branch revisions were audited as pre-unification builds. Passing CI establishes the covered functional checks. It does not satisfy the missing architectural prerequisite or the performance and storage thresholds.

| Revision | Commit | Role |
| --- | --- | --- |
| Published v1.2.1 | `4d112c85b4fbc542a785e4c1c72c2331de22c880` | Authoritative baseline. Verified by peeling the published annotated tag. |
| Initial optimized implementation | `db355e1dd9c644a279f392c6b43eb27798247b15` | Diagnostic comparison. |
| Pre-unification head at audit start | `53c3814e78d7c21217fe12d4aa6ff9198e57028a` | Exact checkout and PR head at audit start. |
| Audit cleanup correction | `3d240206f772be7082b586ee4738b1e9ffc67a98` | Adds OS-owned finding-spool cleanup. The execution pipeline remains pre-unification. |
| Post-unification candidate | Unavailable | No matching commit identified. |
| Earlier audited build | `ce33c14f264b68f38e5c9aa6a2e15102d4cbae8f` | Prior full-suite evidence, identified separately below. |

At audit start the most recent production change had been `230ac1077ed294b4351e92025279d6c6eb8f2d89`. The starting head, earlier audited build, and that commit have identical production source, packaged assets, Rust manifests, lockfile, toolchain declaration and tests. The locked Cargo command at the starting head reused matching release artifacts. The executable and benchmark worker match the earlier audited binaries by SHA-256. The subsequent correction changes the finding-spool file ownership and adds a separate regression test. Existing tests, benchmark workloads and crawl limits are unchanged. [Earlier audit and raw baseline evidence](final-independent-audit.md)

## Architecture and interface parity

Selected fresh crawl JSON and JSON.GZ CLI paths call `audit_spooled` and, when saving is enabled, `save_spooled_with`. Dashboard/API including scheduled and scoped-validation execution calls `audit_configured`, receives a complete result, then persists or retains it. MCP also calls `audit_configured`. Both fresh crawl routes share disk-backed page capture and rule analysis. Their evidence staging and persistence boundaries differ. The Dashboard can retain a complete result in memory when temporary storage is unavailable. The public phased library route collects a complete set before configured analysis. The disk-backed ready queue is used on journal-backed crawls with discovered URLs. Exact visited, source and depth maps remain in memory, and the fresh spooled route does not supply a journal. The measured phased RSS and the incomplete cross-interface validation therefore remain independent acceptance blockers. [CLI boundary](https://github.com/sajaddp/sonjoo-seo-audit/blob/53c3814e78d7c21217fe12d4aa6ff9198e57028a/src/main.rs#L737) · [Dashboard boundary](https://github.com/sajaddp/sonjoo-seo-audit/blob/53c3814e78d7c21217fe12d4aa6ff9198e57028a/src/server.rs#L2267) · [MCP boundary](https://github.com/sajaddp/sonjoo-seo-audit/blob/53c3814e78d7c21217fe12d4aa6ff9198e57028a/src/mcp.rs#L742)

Supported native saved JSON and HTML downloads use streaming routes. Legacy or unsupported JSON layouts can fall back to a materialized value. Saved JSON.GZ sends a compressed spool, and its encoder writes directly to the destination or compression spool. The recent-run JSON.GZ handler first loads the result, then compresses directly. An unsaved run may already have an independent uncompressed temporary result for retention. Saved PDF and XLSX read a projection of the archived report. CSV materializes the requested crawl inventory and response. PDF materializes its print document and renders it using Chromium. These source-level findings do not establish peak resource use on untested routes. The CLI production ceiling remains 10,000 pages. Manual Dashboard/API audits cap `maxPages` and imported URL rows at 1,000. Scheduled jobs can inherit a saved crawl within the engine ceiling. [Saved download routing](https://github.com/sajaddp/sonjoo-seo-audit/blob/53c3814e78d7c21217fe12d4aa6ff9198e57028a/src/server.rs#L3039) · [Recent-run JSON.GZ](https://github.com/sajaddp/sonjoo-seo-audit/blob/53c3814e78d7c21217fe12d4aa6ff9198e57028a/src/server.rs#L2757)

## Environment and method

Debian GNU/Linux 13.7 (trixie), Linux 6.18.64, x86-64, AMD EPYC 9V74 80-Core Processor. The machine exposed five logical CPUs (0–4) under a four-CPU quota. The kernel reported 18,440,076 KiB total memory and 16,390,552 KiB available at inspection. The shared cgroup allowed 16 GiB and had no `memory.high` or `memory.swap.max` limit. The operating system had zero configured swap. No dedicated per-workload cgroup was writable. The overlay filesystem exposed 25,304,293,376 available bytes at preflight. Physical storage medium, I/O scheduling on the host, CPU frequency controls and filesystem cache eviction were unavailable.

Rust and Cargo were 1.100.1, with rustc commit `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf` and LLVM 23.1.5. The benchmark browser was Chrome for Testing 143.0.7499.4, paired with Playwright 1.57.0. System Chromium 156.0.8078.79 was installed separately. Python was 3.12.14 and Node was 24.22.3.

Measured comparisons use locked release builds, loopback-only fixtures, an untimed warm-up, rotated revision order, and separate output and temporary roots. The original cases and oracles are unchanged. The archive retains order, build digests, raw samples, diagnostic failures, and summaries. Medians exclude the designated warm-ups. No timed sample was dropped for its speed. Minimum, maximum, and median absolute deviation describe dispersion. The raw receipts retain fixture saturation and unsuccessful comparisons when present. Five samples on a shared host do not support general platform confidence bounds. The kernel's shared cgroup measurements include other tasks. Sampled process-tree RSS can double-count shared pages or miss short peaks. PSS and per-process exit accounting also have scope limits. Filesystem allocation and kernel-attributed write counts describe different quantities. An address-space cap on one probe does not enforce a per-job multiprocess ceiling. [Kalibera and Jones, ISMM 2013](https://doi.org/10.1145/2464157.2464160) · [Mytkowicz et al., ASPLOS 2009](https://doi.org/10.1145/1508244.1508275) · [Linux cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html)

## Fresh measurement cohorts

Three saved-report paths used the same immutable 1,000-page stored fixture. Each path completed five measured runs and one warm-up per revision, for 45 measured observations and nine warm-ups. Values are medians in release, initial optimization, and starting-head order. Changes compare the starting head directly with v1.2.1. The correction does not change these saved-report routes, which read a preexisting SQLite archive and never create a fresh audit finding spool.

| Path | Peak RSS (MiB) | CPU (s) | Wall (s) | Change in RSS / CPU / wall |
| --- | ---: | ---: | ---: | ---: |
| CLI saved JSON | 873.92 → 33.18 → 32.54 | 4.029 → 1.902 → 1.898 | 4.075 → 1.909 → 1.916 | -96.28% / -52.89% / -52.98% |
| Dashboard saved JSON | 880.26 → 36.80 → 37.54 | 3.678 → 1.843 → 1.970 | 3.776 → 1.961 → 2.009 | -95.74% / -46.44% / -46.79% |
| Dashboard saved PDF | 1,052.12 → 1,052.99 → 1,050.50 | 2.495 → 2.445 → 3.054 | 1.959 → 1.873 → 2.516 | -0.15% / +22.39% / +28.48% |

Dashboard wall time measures the download after backend readiness. CPU and sampled memory include backend startup, transfer and shutdown, and child Chromium for PDF. These numbers do not account for a browser presenting the Dashboard UI. Each of the five PDF pairs consumed more CPU and took longer. Marginal CPU and wall ranges overlap, so the exact regression size remains uncertain. Both sampled PSS and RSS rule out a 60% reduction for this PDF. All PDF outputs matched bytes after masking only the PDF creation and modification dates and had identical rendered text layout. The preserved JSON warm-up bodies matched semantically for each path. The timed JSON outputs retained per-run hashes and lengths. Their key order varies, as JSON permits.

A separate five-pair **exact cleanup-commit PDF rerun** confirmed the failure. Median peak RSS changed from 1,054.06 to 1,051.56 MiB (**0.24% lower**, with a 60% target). CPU rose from 2.408 to 2.976 s (**23.58% higher**) and elapsed time from 1.877 to 2.382 s (**26.94% higher**). The observed CPU and wall ranges were disjoint in this repeat. Median sampled PSS rose 9.61% from 326.00 to 357.32 MiB, and median allocated workspace increased 2.14%. All PDFs matched after masking the creation and modification dates, with identical extracted text. This cohort is reported separately from the earlier three-revision timing.

The saved CLI JSON result uses scratch storage to reduce RAM. Median sampled allocated workspace increased **35.22%**, and median kernel-attributed process write high-water increased **68.19%**. The baseline and current max sampled allocation were 358,596,608 and 525,479,936 bytes. Dashboard JSON peak workspace was unchanged in the sampled medians. These figures include the immutable working copy and downloaded output. They measure overlay allocation and kernel attribution, not physical storage writes.

The saved CLI JSON.GZ probe at the starting and exact cleanup revisions verified a valid gzip member and exact decoded JSON values versus the plain CLI output. Only JSON object key order differed. The cleanup probe compared exact decimal tokens and rejected duplicate object keys. A syscall trace showed a single anonymous report scratch file whose first write was the gzip member header. No plain JSON intermediate was created by this export and no scratch entry remained. The ordinary JSON output was generated separately for comparison. v1.2.1 has no JSON.GZ option, so a baseline-relative gzip speedup is unverified.

The existing 1,000-page healthy saved CLI audit passed all three fixture calibrations, all three warm-ups and all 15 measured output checks. Every measured run issued 7,013 requests under the same effective configuration. The release, initial optimization and starting-head medians were 140.54 → 105.72 → 90.46 MiB peak production RSS, 30.16 → 20.39 → 19.19 CPU s and 31.99 → 22.10 → 21.03 s elapsed. The starting head reduced RSS by 35.63%, CPU by 36.38% and wall time by 34.25%. Throughput rose from 31.26 to 47.55 pages/s. Peak workspace was effectively unchanged at 331.55 MiB. All 21 stock invocations left zero monitored processes and temporary entries.

The changed path was rerun on the same stock case against v1.2.1, with five accepted measurements for each build. The exact cleanup revision reduced median peak production RSS from 139.44 to 90.45 MiB (**35.14%**), CPU from 31.057 to 19.492 s (**37.24%**) and elapsed time from 32.974 to 21.155 s (**35.84%**). Throughput rose from 30.327 to 47.270 pages/s. Peak workspace ranges overlapped. All 14 invocations, including calibration and warm-ups, left zero tracked processes and temporary entries. The reference generator, rules, settings and full output checks were unchanged. Native and historical archive replay also matched exactly at 13 records and 5,174 findings each. The 10,000-page saved-CLI timing remains pre-correction evidence.

### CLI and Dashboard/API diagnostic

A separate 13-record graph fixture used five measured runs for each revision and surface in both saved and unsaved modes. All 40 measured runs matched their same-surface full-output and request oracles. Values below compare v1.2.1 to the exact cleanup revision.

| Mode | Wall (s) | CPU (s) | Sampled live backend RSS (MiB) |
| --- | ---: | ---: | ---: |
| CLI unsaved | 0.416 → 0.309 | 0.363 → 0.261 | 35.17 → 39.45 (+12.2%) |
| CLI saved | 0.512 → 0.345 | 0.458 → 0.289 | 38.83 → 45.88 (+18.2%) |
| Dashboard/API unsaved | 0.440 → 0.324 | 0.398 → 0.309 | 60.81 → 64.60 (+6.2%) |
| Dashboard/API saved | 0.479 → 0.382 | 0.441 → 0.366 | 62.89 → 66.57 (+5.9%) |

CLI wall time includes launch and local JSON output. API wall time starts after readiness and covers submission, completion plus the result response. It includes persistence or retention and 25 ms polling. The saved API result request took a median 0.036 → 0.032 s, and the unsaved request 0.047 → 0.039 s. API CPU includes backend launch and teardown. CLI writes a 2.27 MB full result, while this API request returns the roughly 520 KB aggregate projection. No frontend presentation time or isolated per-engine or persistence time was measured. These differences prevent treating the interface figures as interchangeable end-to-end workloads.

Exact peak RAM for this short fixture is **inconclusive**. The kernel exit high-water counter inherited the larger pre-exec Python launcher footprint. Separate post-exec live-process samples showed higher memory in all four candidate modes with disjoint observed ranges. The sampling interval can miss transient peaks. This regressive direction is specific to the small fixture and does not establish a general percentage. The stock 1,000-page case uses a separate fresh driver per sample and does not show that launcher floor.

### Additional saved reports and queries

The metrics below use separate stored-report and query routes, with five measured runs per participating lane where the format is supported. Values compare v1.2.1 to the exact cleanup revision. The script emits a relative result only when the observed response contract and semantic digest match. The initial optimization's raw samples are retained for diagnosis. The archive includes 205 successful measured route invocations, with 13 comparable shared routes and two saved JSON.GZ routes introduced after v1.2.1. Stored query cases use the documented fixture selected for each route. These results cannot be combined into an audit latency.

| Path | Peak RSS (MiB) | CPU (s) | Wall (s) | Evidence |
| --- | ---: | ---: | ---: | --- |
| Dashboard HTML download | 1,109.47 → 45.68 (-95.9%) | 8.197 → 9.604 (+17.2%) | 9.075 → 10.012 (+10.3%) | Response and contract matched |
| Dashboard XLSX download | 33.05 → 34.86 (+5.5%) | 1.311 → 1.763 (+34.5%) | 1.314 → 1.758 (+33.8%) | Response and contract matched |
| Dashboard crawl CSV | 20.09 → 22.16 (+10.3%) | 0.028 → 0.031 (+8.1%) | 0.021 → 0.024 (+13.9%) | Response and contract matched |
| Dashboard filtered crawl page | 20.25 → 18.41 (-9.1%) | 0.022 → 0.027 (+22.5%) | 0.014 → 0.019 (+35.6%) | Response and contract matched |
| Dashboard page evidence | 10.04 → 11.55 (+15.0%) | 0.016 → 0.017 (+11.0%) | 0.009 → 0.011 (+24.4%) | Response and contract matched |
| Dashboard rule-detail page | 9.87 → 11.41 (+15.6%) | 0.013 → 0.010 (-24.4%) | 0.002 → 0.002 (+7.1%) | Response and contract matched |
| Dashboard stored comparison | 35.70 → 19.50 (-45.4%) | 0.094 → 0.042 (-55.2%) | 0.082 → 0.030 (-63.3%) | Response and contract matched |
| MCP v1 findings | 886.57 → 887.77 (+0.1%) | 3.530 → 3.369 (-4.6%) | 3.623 → 3.418 (-5.7%) | Response and contract matched |
| MCP summary-v2 | 20.80 → 16.38 (-21.2%) | 1.783 → 1.732 (-2.9%) | 1.782 → 1.737 (-2.6%) | Response and contract matched |
| CLI saved console | 1,634.63 → 875.52 (-46.4%) | 5.587 → 3.646 (-34.7%) | 5.695 → 3.692 (-35.2%) | Response and contract matched |
| CLI saved JSON.GZ | 32.41 | 1.866 | 1.870 | Current-only capability |
| Dashboard saved JSON.GZ | 37.05 | 1.822 | 1.817 | Current-only capability |
| CLI summary-v2 | 19.79 → 14.99 (-24.3%) | 1.692 → 1.649 (-2.5%) | 1.705 → 1.652 (-3.1%) | Response and contract matched |
| CLI evidence JSON | — | 0.004 → 0.004 (-8.6%) | 0.015 → 0.015 (-1.6%) | Response matched. RSS unsampled. |
| Dashboard historical graph comparison | 1,408.53 → 28.75 (-98.0%) | 5.730 → 4.969 (-13.3%) | 5.231 → 4.997 (-4.5%) | Response and contract matched |

The saved HTML body matched all 233,377,910 bytes. Lower RAM came with higher temporary storage and kernel-attributed process writes. Median sampled app-owned workspace changed from 173,719,552 to 498,151,424 bytes. Median sampled write high-water changed from 188,416 to 334,299,136 bytes. All tracked scratch cleared. The HTML elapsed ranges overlap. The exact XLSX workbook comparison decoded its members and excluded only generated creation and modification clocks. XLSX RSS, CPU and wall regressions had disjoint observed ranges and missed the memory reduction target. The saved CLI console reduction was 46.4%, below the 60% target. The MCP v1 findings workload showed essentially unchanged memory while returning a small filtered response. The dense historical fixture held 25,000 records and 425,000 links per snapshot. It showed bit-for-bit response equivalence with a 98.0% live RSS reduction and higher workspace allocation, from 159,125,504 to 288,149,504 sampled allocated bytes. Its elapsed ranges overlapped.

The supplemental harness initially sent the summary-v2 selector to the wrong MCP method, and its small CLI evidence query had no live sample in the RSS polling interval. The raw original attempt and corrected MCP run are both retained. CLI evidence output matched and its CPU and elapsed measurements remain available. Exact RSS for that route is unverified.

Short API timings are post-readiness intervals. Their sampled backend peaks and small absolute timings are sensitive to sampling, startup and shared-runner variability. The complete sample ranges, absolute times, actual response bytes, WAL, scratch, kernel writes, return status and digest checks are archived.

## Prior complete benchmark and scalability evidence

The earlier two-revision stock benchmark ran all 14 original workloads with five timed samples for each build. The independent re-read of its raw receipts is supplemental to this audit. Four comparisons were inconclusive under fixture calibration. The two rendered workload medians missed all three audit reduction targets. At 1,000 pages, peak process-group RSS was 1,507 → 1,489 MiB, CPU 270.21 → 250.66 s and elapsed time 337.74 → 320.61 s. At 10,000 pages, saved CLI auditing showed clear gains (1,072 → 412 MiB, 429.33 → 244.51 CPU s and 447.82 → 260.62 s elapsed), while the phased candidate still peaked at a median 9,085 MiB. The calibrated rate was inconclusive. The five individual worker high-water RSS observations ranged from 9,084 to 9,085 MiB. The leader alone exceeded 5 GiB in every sample. The separately sampled PSS of the surrounding tree, including the fixture and verifier, was approximately 8.91 GiB at peak in all five candidate samples. [Original cases, limits and raw repetitions](final-independent-audit.md#existing-crawl-benchmarks)

Each applicable historical audit workload is shown below. The minimum reductions were 30% peak RSS, 20% CPU and 20% wall. The two saved CLI rows predate the finding-spool correction. The phased and rendered workers do not enter the changed spool path.

| Stock audit workload | Peak RSS reduction | CPU reduction | Wall reduction | Interpretation |
| --- | ---: | ---: | ---: | --- |
| 1,000-page healthy saved CLI | 34.57% | 38.60% | 37.06% | Historical CLI cohort passed |
| 10,000-page healthy saved CLI | 61.58% | 43.05% | 41.80% | Historical CLI cohort passed |
| 100-page rendered | 1.63% | 4.33% | 1.70% | Missed at least one target |
| 1,000-page rendered | 1.20% | 7.23% | 5.07% | Missed at least one target |
| 1,000-page healthy phased | 3.11% | 41.04% | 39.59% | Missed at least one target. Rate calibration inconclusive |
| 1,000-page mixed phased | 3.07% | 39.16% | 34.87% | Missed at least one target |
| 10,000-page healthy phased | 3.37% | 45.11% | 43.79% | Missed at least one target. Rate calibration inconclusive |

The collection-only and checkpoint-recovery rows are retained separately in the original workload table and raw receipts. They measure collection or recovery and do not stand in for audit reductions.

The native SQLite reference uses deterministic 10,000-record site shards. The five classes use HTML sizes of 2,048, 4,096, 12,288, 40,960 and 98,304 bytes with 4, 12, 24, 48 and 96 directed links and 4, 8, 12, 24 and 40 findings per page, respectively. The million-record input contains 8,798,552,774 HTML bytes and 50,000 duplicate-document assignments. Large pages include deterministic non-dictionary data and resource evidence. Archived output uses the production SQLite, gzip and journal compression paths plus uncompressed published snapshots.

In the earlier full storage run, at one million pages it verified 9,886,180 findings and 17,015,540 links, used 13.485 GiB of final native SQLite and 22.170 GiB of peak total workspace, and took 1,307.43 s. It reached 1.118 GiB sampled RSS in a single worker with a hard 5 GiB address-space cap. The observed WAL peak was 110,898,072 bytes, while kernel-attributed write_bytes was 69,293,281,280 bytes. There was zero swap. The measured disk figures exceed both storage targets.

The separate million-node compact graph probe verified bit-identical scores over 19,603,530 links, with median RSS 244.40 → 41.53 MiB. Its CPU and wall ranges overlapped. Separate historical-query experiments used a pair of million-record archive inputs with one finding per record, a different workload from the native reference. Prior comparisons against the graph predecessor showed slower saved HTML generation at lower RAM and added scratch storage for large historical comparisons and the disk-backed graph. Those runs use a diagnostic predecessor and different data. They are reported separately from release acceptance. These data sets and the graph results cannot establish million-page end-to-end audit support. [Reference composition and raw component receipts](final-independent-audit.md#reporting-and-synthetic-scale)

The same native reference ran again at the cleanup revision. The **one measured million-record run** verified all 100 shards, 9,886,180 findings, 17,015,540 links and 1,000,000 URL evidence rows. Capture and report digest values matched the earlier reference exactly, and SQLite 3.50.2 `quick_check` returned `ok`.

| Pinned native reference | Wall (s) | CPU (s) | Records/s | Peak RSS (GiB) | Final native SQLite (GiB) | All persisted allocated (GiB) | Peak workspace allocated (GiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10,000 records, five measured runs | 13.94 | 11.50 | 717.25 | 1.108 | 0.134 | 0.221 | 0.302 |
| 100,000 records, five measured runs | 130.87 | 109.40 | 764.12 | 1.109 | 1.343 | 2.206 | 2.291 |
| 1,000,000 records, one measured run | 1,286.21 | 1,027.87 | 777.48 | 1.118 | **13.484** | 22.165 | **22.166** |

The worker ran under a 5 GiB hard process address-space limit with zero observed swap. Peak WAL was 110,943,392 bytes and temporary allocation peaked at 94,633,984 bytes. Anonymous files separately peaked at 5,709,824 bytes. The process reported 69,292,294,144 written bytes and 603,099,136 canceled write bytes. The integrity readback is within the timed boundary. Output hashing occurs after it. The disk limits fail in both historical and fresh executions. In the fresh audit database, normalized findings occupied 4,516,048,896 bytes, their four indexes occupied 923,643,904 bytes, and native audit summaries occupied 4,127,518,720 bytes. The separate pretty snapshots occupied 9,320,460,341 logical bytes. With one new measurement at a million records, timing dispersion at that scale is unverified. The generated databases and snapshots were checked and hashed before releasing the workspace. The receipts and dataset generator are retained.

The 10,000- and 100,000-record rows show separate five-run medians after a warm-up. Wall ranges were 13.50–14.29 s and 125.77–132.52 s, respectively. All ten runs matched the published dataset digests, retained zero WAL or scratch files after checkpoint and teardown, and used zero swap. The archive retains all sample-level CPU utilization, I/O, WAL, sizes and dispersion.

A separate pinned URL-frontier component used the production SQLite crawl journal. All five runs at each of 10,000, 100,000 and 1,000,000 keys verified exact pending order, first depth, and completed membership after reopening. At one million keys each run processed 1,040,000 attempted duplicate inserts and verified 980,000 pending and 20,000 completed items. Median wall time was 0.114, 0.767 and 8.787 s at the three scales. At one million keys the median CPU was 4.824 s, sampled live worker RSS was 6,066,176 bytes, final journal size was 150,220,800 bytes, and peak allocated workspace was 155,971,584 bytes. Kernel-attributed writes were 1,362,358,272 bytes. Zero swap, worker leakage, retained WAL or scratch files were observed. The raw exit high-water may include the pre-exec launcher, so the component's live RSS is reported separately. This fixture stores URL membership and checkpoints. It contains no live fetches, HTML audit, or report retention.

## Correctness, compatibility and reliability

The original rule verifiers ran on the published tag evidence and both matching tested trees from the optimized branch. The verifier independently compared the cleanup revision’s whole rule artifact directly against v1.2.1. All 398 rule definitions and contracts across 20 categories and all 2,495 cases matched, including every case's findings and evidence. The breakdown is 1,889 Context, 193 crawl, 273 HTTP and 140 browser cases. All three verification receipts reported zero failed or skipped cases. [Published v1.2.1 validation](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/46837448288) · [Starting-head validation](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47101720134) · [Cleanup revision rule artifact](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47106360014/artifacts/15719577282)

The publication commit `df45629d200f78feecc796faf3d18769d376f745` passed the unchanged validator again. Its strict differential found one array-order difference in `links-inbound-mixed-follow.all-nofollow`. The same two `nofollowFrom` URLs appeared in reverse order. All other normalized rule outputs matched. Ten separate loopback replays on each exact release binary reproduced both permutations in both builds using the existing fixture response bodies and concurrent fetches. This establishes inherited completion-order variability for this fixture. The comparison keeps the difference visible. [Publication rule artifact](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47116202278/artifacts/15726917402) · [Raw order check and replay](task-5-publication-order-check.tar.gz)

The fresh cross-interface fixture exercised release and starting-head CLI and HTTP API in saved and unsaved modes, then repeated the comparison at the fixed release build. All eight runs in each cohort issued the same 105 method-and-route requests and reported 13 inventory rows, 398 rule IDs and score 89 under scoring model 9. The fixed-build cohort also matched the full method, URL and request-header multisets. Complete saved results matched across both interfaces and revisions, including 5,174 findings, evidence and ordered link scores. The comparison excluded generated timestamps, documented measured timing fields, the random missing-page probe suffix and interface-specific gate/provenance when comparing the CLI with HTTP. The recent-run API intentionally returns aggregated results and a projected inventory. That shape difference was identical between release and current. The gzip HTTP download parsed to the same JSON as the plain download. The unsaved result became unavailable when superseded, and the checked SQLite database passed its integrity check. These fixture runs verify behavior, not large-scale latency, repeated retention bounds, or full signed-off interface parity.

The exact audited-head hosted run passed the aggregate gate and all 16 selected jobs, including Rust tests, formatting and Clippy, Chromium and Playwright workflows, MCP SDK checks, documentation tests and native package verification on Linux, macOS and Windows. The Windows MSI install and runtime checks and Windows-latest MCP SDK checks passed. The repository still lists verification of the published MSI on Windows 11 as open, and no separate Windows investigation record was found on the branch or PR. This audit confirms neither a previously suspected Windows issue nor its resolution. [Exact-head jobs](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47101720134) · [Windows installation follow-up](https://github.com/sajaddp/sonjoo-seo-audit/blob/53c3814e78d7c21217fe12d4aa6ff9198e57028a/docs/todo.md)

The prior archive's stock forced-recovery comparison and current CI's signal cleanup demonstrate scoped recovery and active Chromium cleanup. In the new PDF runs the harness acted as a child subreaper and reaped adopted children. Automatic reaping under a non-reaping init remains unverified. Historical archive, score-model and MCP v1 and optional summary-v2 receipts are included by reference alongside the new exact differential. Checks of every concurrent route, interrupted download and long-lived server retention scenario remain open. [Earlier integration and recovery receipts](final-independent-audit.md)

A fresh 100-page audit reproduced an inherited forced-stop leak at the starting head. After a confirmed `SIGKILL`, 20 mode-0600 named finding spools remained, totaling 267,849 bytes. The cleanup correction keeps each category in an OS-managed temporary file while allowing readers to maintain private cursors through an owned, mutex-protected handle. Frame encoding, row order and evidence are unchanged. The fixed release probe verified 20 open Linux anonymous files by decoding them to actual rule findings, then killed the process and found no scratch entries. A new regression interleaves independent readers over more than 128 KiB of compressed data after the report owner is dropped. An independent external Rust consumer also compiled against the unchanged commonplace `SpooledRows` API spelling.

The fixed forced-stop test did leave a 990,479-byte incomplete plain JSON destination because the writer had already opened it. Direct writes to that user-specified output path are inherited from v1.2.1. Making that destination atomic would change existing path, inode and symlink behavior. This audit leaves the plain JSON output contract in place and records that interruption as a separate reliability failure.

Five targeted durability probes passed at the corrected revision. The tests injected ENOSPC for audit WAL, crawl WAL, snapshot and gzip writes, and also verified interrupted snapshot staging ownership. They preserved prior outputs, produced no partially committed audit, and passed SQLite integrity and foreign-key checks. The unchanged 10,000-page forced-stop workload resumed after 546 committed pages and 1,967 queued entries. It repeated zero completed fetches and finished with an empty tracked scratch directory. The fault probes cover the specified error boundaries. They do not model hardware failure or every interrupted download.

All 16 hosted jobs passed on the exact cleanup commit. This includes the new reader regression, the unchanged Chromium signal-cleanup tests, full rule validation, MCP SDK checks, release package builds and native installation tests. The forced-stop finding-spool comparison was performed on Linux. The native smoke matrix did not repeat that exact kill probe on macOS or Windows. [Exact cleanup-commit checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47106360014)

## Acceptance matrix

| Requirement | Status | Evidence |
| --- | --- | --- |
| Approved unified pipeline and post-unification SHA | **Failed** | Separate materialized Dashboard/API and MCP result paths remain. |
| Complete four-revision, five-repetition matrix | **Not verified** | No post-unification revision. This report separates fresh samples from historical ones. |
| Reporting and download peak RAM reduction of at least 60% | **Failed** | Exact cleanup-commit PDF, XLSX and saved console missed the target. Saved JSON and HTML passed on the verified fixtures. |
| Audit peak RAM reduction of at least 30% | **Failed** | Prior rendered audits missed the target at the byte-identical starting build. The correction leaves their materialized result path unchanged. |
| Total CPU reduction of at least 20% per applicable audit workload | **Failed** | Prior rendered audits missed the target. Whole-suite totals cannot substitute for individual cases. |
| Audit elapsed time reduction of at least 20% per applicable workload | **Failed** | Prior rendered audits missed the target. |
| Preferred aggregate RAM at most 4 GiB | **Failed** | Each prior phased 10,000-page worker exceeded the target in its own kernel RSS high-water mark. |
| Strict aggregate RAM ceiling at most 5 GiB | **Failed** | Each phased worker alone exceeded the ceiling. Per-workload cgroup enforcement was unavailable. |
| Zero swap dependence in measured workloads | **Passed** | No swap configured, and no use in available counters. |
| Native storage at most 10 GiB for one million reference records | **Failed** | Reference result above 13 GiB. |
| Peak reference workspace at most 20 GiB | **Failed** | Reference result above 22 GiB. |
| Zero rule coverage reduction | **Passed** | Complete unchanged 398-rule validation and 2,495 cases. |
| Zero accuracy reduction and zero unintended score changes across the mandatory matrix | **Not verified** | Exact comparisons passed all checked rule, graph and interface cases. The full matrix remains open. |
| Zero functional regressions and zero evidence loss across the mandatory matrix | **Not verified** | All checked differential cases retained complete evidence. No general claim covers the unfinished validation matrix. |
| CLI and Dashboard/API request, configuration and output parity at shared scales | **Not verified** | Functional scenarios cover parts of this surface. The 13-record fixture matched. Larger scales, frontend and independent stage accounting remain open. |
| Bounded repeated Dashboard retention, transient routes and every report format | **Not verified** | Source review identifies remaining materialization. A repeated high-scale format matrix is incomplete. |
| Existing forced-stop recovery and signal checks | **Passed** | Scoped fixture and tracked active Chromium cleanup. Other interruptions remain open. |
| Plain JSON destination remains complete under forced interruption | **Failed** | The fixed-path probe left an incomplete user output after SIGKILL. |
| Disk full, concurrent requests, partial downloads and corrupted temporary artifacts in all supported routes | **Not verified** | Only the explicit tests and component probes in the evidence are credited. |
| Hosted Linux, macOS and Windows native packages and MCP | **Passed** | Exact-head hosted native package and MCP jobs. |
| Windows investigation outcome | **Not verified** | No standalone investigation receipt located. Passing supported Windows jobs establish observed behavior only. |
| Million-page end-to-end crawling and auditing | **Not verified** | Synthetic probes bypass no public limit and cover isolated components. |

A release GO requires evidence for every mandatory workload. This audit leaves both release acceptance and million-record infrastructure acceptance at **NO-GO**. A successful million-page end-to-end crawl or audit has not been demonstrated.

## Reproduction and evidence

Download the raw evidence bundle and verify its manifest after extracting it. The raw bundle contains locked-build receipts and executable digests, raw samples, route oracles, recovery logs, and commands. The separate fixture archive contains all three exact stored databases. The earlier cohort has its own separately versioned archive. [Task 5 raw evidence](task-5-acceptance-audit.tar.gz) · [Exact stored fixtures](task-5-reference-fixtures.tar.gz) · [Earlier raw evidence](final-independent-audit.tar.gz)

```sh
mkdir task-5-evidence
tar -xzf task-5-acceptance-audit.tar.gz -C task-5-evidence
tar -xzf task-5-reference-fixtures.tar.gz -C task-5-evidence
(cd task-5-evidence && sha256sum --check SHA256SUMS && sha256sum --check root/fixture/SHA256SUMS)
```

See the extracted `README.md`, `method/README.md`, `perf/README.md`, and `storage/NEW-METHOD.md` for the exact stock case selectors, setup and fixture identities, paired report and interface commands, scale builds, resource limits, and fault probes. The raw bundle SHA-256 is `35dcdb81cd2e5731130074e69b88edeb022a6988712217eda7c5f81767772f49`. The fixture archive SHA-256 is `1d4b54c073930dd0bd8d9f74840c3379cc21daae96e31b374d36e7e9ff54fbab`.

The publication order-check archive SHA-256 is `1787468151b946b6cdf238c174f2d131e6b11301445b5e8d2950677112c496fb`. Verify it with its included `SHA256SUMS`.
