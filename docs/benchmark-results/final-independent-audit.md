# Final independent scalability audit

**NO-GO.** The PDF reporting workload missed the required memory reduction. The phased library audit exceeded both the 4 GiB target and the strict 5 GiB ceiling. The million-record native storage reference exceeded both disk targets.

| Revision | Commit |
| --- | --- |
| Release 1.2.1, peeled tag | `4d112c85b4fbc542a785e4c1c72c2331de22c880` |
| Previous optimized branch | `31142ef45d651aa339a69a01718ae90ac9d003ff` |
| Final audited branch | `ce33c14f264b68f38e5c9aa6a2e15102d4cbae8f` |

The previous binary was built at `ee8c1eff704cdc985c27b49161fbadc585fe1bbd`, whose production source matches the previous branch revision. The candidate rebuilt from the audited branch matched the SHA-256 from production revision `230ac1077ed294b4351e92025279d6c6eb8f2d89`. The archive contains executable and worker digests, raw samples, test receipts, and reproduction commands. [Download audit evidence](final-independent-audit.tar.gz)

## Existing crawl benchmarks

The tagged release and candidate were scheduled for one warm-up and five separate measured repetitions per case and build, with alternating order. The original cases, fixture seed 719777, production options, calibration, verification, and budgets were unchanged. All 140 timed runs passed their output oracles. Four of the 14 performance comparisons were inconclusive under stock calibration.

| Workload | Release/candidate samples | Status | Wall (s) | CPU (s) | Peak RSS (MiB) | Peak disk (MiB) |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| 1000-healthy-audit-local-throughput-10 | 5/5 | Passed | 31.40 → 19.76 | 29.68 → 18.22 | 139.43 → 91.23 | 331.82 → 331.50 |
| 10000-healthy-audit-local-throughput-20 | 5/5 | Passed | 447.82 → 260.62 | 429.33 → 244.51 | 1,071.80 → 411.76 | 3,314.07 → 3,314.04 |
| 100-rendered-rendered-local-throughput-3 | 5/5 | Passed | 34.54 → 33.96 | 26.41 → 25.27 | 1,510.35 → 1,485.74 | 17.78 → 17.78 |
| 1000-rendered-rendered-local-throughput-3 | 5/5 | Passed | 337.74 → 320.61 | 270.21 → 250.66 | 1,507.08 → 1,488.96 | 177.55 → 177.55 |
| 100-healthy-collection-production-default-3 | 5/5 | Passed | 19.84 → 19.84 | 0.17 → 0.19 | 20.20 → 20.26 | 0.03 → 0.03 |
| 1000-healthy-collection-local-throughput-1 | 5/5 | Passed | 0.73 → 0.66 | 0.46 → 0.42 | 42.83 → 44.01 | 0.26 → 0.26 |
| 1000-healthy-collection-local-throughput-3 | 5/5 | Passed | 0.41 → 0.37 | 0.45 → 0.41 | 43.27 → 44.57 | 0.26 → 0.26 |
| 1000-healthy-phases-local-throughput-10 | 5/5 | Inconclusive | 29.39 → 17.75 | 27.61 → 16.28 | 966.66 → 936.61 | 169.07 → 169.07 |
| 1000-healthy-collection-local-throughput-20 | 5/5 | Inconclusive | 0.35 → 0.36 | 0.47 → 0.44 | 43.73 → 45.18 | 0.26 → 0.26 |
| 1000-mixed-phases-local-throughput-10 | 5/5 | Passed | 34.35 → 22.38 | 29.19 → 17.76 | 977.42 → 947.40 | 170.12 → 170.12 |
| 1000-resource-heavy-collection-local-throughput-10 | 5/5 | Inconclusive | 0.49 → 0.45 | 0.71 → 0.63 | 136.32 → 129.42 | 0.52 → 0.52 |
| 10000-healthy-recovery-local-throughput-10 | 5/5 | Passed | 25.43 → 25.30 | 24.63 → 24.40 | 367.88 → 358.15 | 74.81 → 74.75 |
| 10000-mixed-collection-local-throughput-20 | 5/5 | Passed | 4.68 → 4.66 | 5.15 → 5.09 | 386.86 → 392.82 | 2.71 → 2.71 |
| 10000-healthy-phases-local-throughput-20 | 5/5 | Inconclusive | 409.51 → 230.17 | 387.79 → 212.87 | 9,402.15 → 9,085.01 | 1,692.05 → 1,692.04 |

The acceptance table applies the audit thresholds to saved CLI audits, phased audits, and rendered audits. Collection-only and checkpoint-recovery cases have separate timing in the table. Values are release → final medians in the same workload. The stock driver uses phase-specific process validation and fixture calibration. Rates near a saturated fixture are inconclusive. The primary audit CPU and wall metrics exclude the independent verifier. All 196 stock invocations, including calibration and warm-ups, left zero tracked child processes and zero entries in their dedicated temporary directories. The archive retains full ranges, paired deltas, throughput, final disk size, WAL and temporary-file statistics, and I/O counters.

## Reporting and synthetic scale

Five measured repetitions per build and format used one immutable 1,000-page stored fixture. All stored JSON matched across the three builds. All 15 PDFs matched byte for byte after masking their generated creation and modification timestamps.

| Workload | Peak RSS release → final (MiB) | CPU release → final (s) | Wall release → final (s) |
| --- | ---: | ---: | ---: |
| Saved CLI JSON | 872.21 → 32.55 | 4.609 → 2.302 | 4.685 → 2.306 |
| Dashboard JSON | 878.64 → 37.27 | 4.239 → 2.115 | 4.285 → 2.144 |
| Dashboard PDF | 1,060.27 → 1,057.96 | 2.596 → 3.234 | 2.047 → 2.698 |

The JSON memory reductions were 96.27% and 95.76%. PDF peak RSS fell 0.22%, while CPU rose 24.56% and wall time rose 31.79%. The observed peak included up to 14 Chromium children. Every report run released its monitored scratch files and child processes.

The graph, duplicate-evidence, and HTML component suite completed 108 runs over 15 workloads. Numeric graph inputs covered 10,000, 100,000, and one million vertices and included repeated targets, hubs, dangling vertices, and follow and nofollow links. The million-node graph scored 19,603,530 links, with bit-identical vectors and median RSS of 244.40 → 41.53 MiB versus the release. Its CPU and wall ranges overlapped. Duplicate cases at all three scales verified every page against an independent count and ordered-evidence oracle. The largest candidate component peak was 840.15 MiB. The HTML probe used 2 KiB, 16 KiB, and 512 KiB documents and matched every shingle.

The storage fixture uses deterministic 10,000-record archives with mixed HTML sizes, duplicate inputs, link density, resource-heavy records, and 4/8/12/24/40 findings per record. The run uses native SQLite, journal WAL, pretty JSON snapshots, and exact readback. The final native column includes the audit database and journals. Peak workspace includes the snapshots, private temporary files, and observed WAL growth.

| Page records | Finding rows | Wall (s) | Peak RSS (GiB) | Final native SQLite (GiB) | All persisted (GiB) | Peak workspace (GiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 10,000 | 99,076 | 15.19 | 1.109 | 0.134 | 0.221 | 0.316 |
| 100,000 | 985,712 | 128.25 | 1.109 | 1.343 | 2.206 | 2.244 |
| 1,000,000 | 9,886,180 | 1307.43 | 1.118 | 13.485 | 22.165 | 22.170 |

The full reference verified 9,886,180 findings, 17,015,540 links, and 1,000,000 URL evidence rows. It recorded a 110,898,072-byte WAL peak, 95,129,600 peak temporary bytes, 69,293,281,280 kernel-accounted write bytes, and exact native and snapshot digests. Storage throughput was 764.9 records/s, including generation and validation.

The synthetic workloads exercised components and stored data. The production crawl ceiling remains 10,000 pages. A full crawl and audit of one million pages has not been verified. In a separate schema calculation for the reference's 58-byte URLs and 398 stored findings per page, the repeated URL column alone would require 21.50 GiB per million pages. That figure is theoretical.

## Acceptance criteria

| Criterion | Status | Evidence |
| --- | --- | --- |
| Reporting and download peak memory 60% lower | Failed | JSON passed. PDF fell only 0.22%. |
| Peak audit memory 30% lower | Failed | Saved CLI audits reduced by 34.6% at 1,000 pages and 61.6% at 10,000 pages. The 1,000-page rendered case fell 1.2% and missed the threshold. |
| CPU at least 20% lower in each full-audit mode | Failed | Saved CLI audits reduced by 38.6% at 1,000 pages and 43.0% at 10,000 pages. The 100-page rendered case fell 4.3% and missed the threshold. |
| End-to-end audit wall time 20% lower | Failed | Saved CLI audits reduced by 37.1% at 1,000 pages and 41.8% at 10,000 pages. The 100-page rendered case fell 1.7% and missed the threshold. |
| Total CPU processing time 20% lower | Passed | Observed whole-suite production total 6,170.98 → 4,117.25 CPU s across 70 runs per build (33.3% lower). This sum retains all validated samples from cases with inconclusive rate calibration. |
| Aggregate 4 GiB observed target | Failed | Largest observed candidate peak in the listed routes and components is 8.87 GiB. Sampling limits apply. |
| Strict aggregate 5 GiB ceiling | Failed | The candidate reached 8.87 GiB. Workload-enforced cgroup testing remains unavailable. |
| No reliance on swap | Passed | The host had no swap configured. The resource receipts include sampled process swap. |
| Final native storage at most 10 GiB | Failed | One-million-record native SQLite ended at 13.485 GiB. |
| Peak workspace at most 20 GiB | Failed | One-million-record measured peak was 22.170 GiB allocated. |
| Zero rule coverage reduction | Passed | 398 of 398 rules and 2,495 validation cases. The differential retained all 398 rule IDs. |
| Zero result accuracy degradation | Passed | Scoped to the independent fixture oracles and exact cross-revision comparison. |
| Zero unintended score changes | Passed | Same score model, exact fixture outputs and bit-identical graph scores. |
| Zero functional regressions | Passed | Scoped to the passed integration, archive, recovery, browser, API and MCP checks. |
| Zero evidence loss | Passed | Scoped to exact stored output, findings, links, archived replay and component evidence verified by the oracles. |
| Complete existing suite with five measured repeats | Passed | All 14 cases measured for five repetitions per build, including any inconclusive calibrated comparisons. |

The independent functional audit matched the complete graph fixture across four builds, including all 398 rule IDs, 5,174 findings, scores, ordered link evidence, and all 105 requests. Native release and legacy replay matched after normalizing generated timestamps, runtime measurements, and random probe suffixes. The prior optimized and final builds matched 82 saved HTTP scenarios, 12 MCP calls, six CLI calls, and a 45,246-link historical comparison. Both release and candidate rejected 10,001 pages.

All 21 local checks passed at the audited revision. They include Clippy, 385 Rust tests, all 398 rules and 2,495 validation cases, 14 opt-in Chromium tests, Playwright, MCP, and the 10,000-page forced recovery test. Supplemental tests verified legacy archive errors, PDF output, and ten documentation site workflows. All 18 selected GitHub Actions jobs passed at the audited revision. [Development checks](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/47052730478)

The phased stock case calls `collect_pages_with_journal`, then `analyze_contexts_configured`, which builds the complete audit value before JSON export. The saved CLI follows the streamed path. Both paths remain within the 10,000-page production ceiling.

The manual architectural and security review covered archive parsing, temporary file ownership, SQL binding, historical graph reads, report authorization, and browser and request cleanup. The review found no verified functional or security regression in its scope. The formal security scan interface was unavailable. Transport admission remains advisory. Multiprocess enforcement would require a dedicated memory controller enclosing each workload and its children. The single-process component and storage probes used an OS address-space limit.

## Environment and reproduction

Debian GNU/Linux 13.7 (trixie), Linux 6.18.64, x86_64 AMD EPYC 9V74 80-Core Processor. Logical CPUs 0–4 were visible under a four-core quota (`cpu.max=400000 100000`). System measurements were 18,440,076 KiB total RAM and 16,703,072 KiB available at the initial observation. The shared cgroup limit was 16 GiB (`17179869184` bytes), with `memory.high=max` and `memory.swap.max=max`. The operating system had zero configured swap. Rust and Cargo were 1.100.1, `rustc` commit `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, with LLVM 23.1.5. Chrome for Testing was 143.0.7499.4 and Playwright was 1.57.0.

The archive SHA-256 is `b0466acbba673d811fcbab57bd452d70f39d8c6be3fd04d64bac66136dbff288`. Extract it and run `sha256sum --check SHA256SUMS`. Use the pinned binaries, fixture builders, and shell commands in `method/README.md`. The archive distinguishes production process RSS from supplemental tree RSS and PSS, final storage from sampled workspace peaks, and process I/O from shared cgroup I/O. It records limits, WAL growth, allocated temporary files, and child cleanup. RSS samples can miss brief peaks and can count shared pages more than once. The shared cgroup counters remain context for the measurements. [Raw audit bundle and methods](final-independent-audit.tar.gz)
