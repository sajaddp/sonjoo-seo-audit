# Out-of-core crawl and audit benchmarks

The comparison starts at branch revision `022ba5bb2312f3aaec22c3895cda625032769f5f`. Its production binary was built from `44b2e2625de7de572ba705428c5c800def17117b`. The candidate is `ee8c1eff704cdc985c27b49161fbadc585fe1bbd`. All runtime requests used deterministic loopback fixtures. [Raw measurements, verification and reproduction](out-of-core-follow-up.tar.gz)

## Results

| Workload | Pairs | Peak RSS (MiB) | CPU (s) | Wall (s) | Peak disk (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fresh CLI crawl, 240 large pages | 3 | 557.85 → 199.69 (-64.2%) | 2.22 → 1.91 (-14.1%†) | 2.68 → 2.19 (-18.4%†) | 61.29 → 61.29 (+0.0%†) |
| Resume 1,000 committed pages | 3 | 141.24 → 24.41 (-82.7%) | 0.41 → 0.70 (+70.2%) | 0.43 → 0.72 (+65.9%) | 16.57 → 28.90 (+74.4%) |
| Full audit, 24 large pages | 3 | 589.03 → 97.33 (-83.5%) | 28.15 → 34.39 (+22.2%) | 28.58 → 35.01 (+22.5%) | 4.38 → 4.42 (+0.9%) |
| Unchanged saved audit, 1,000 pages | 3 | 110.94 → 89.78 (-19.1%) | 19.19 → 20.33 (+5.9%) | 20.61 → 22.22 (+7.8%) | 332.34 → 331.51 (-0.2%†) |
| Unchanged saved audit, 10,000 pages | 1 | 644.44 → 413.93 (-35.8%) | 244.75 → 256.32 (+4.7%) | 260.41 → 272.39 (+4.6%) | 3,314.27 → 3,316.50 (+0.1%) |
| Chromium, 12 pages | 3 | 1,026.90 → 1,027.19 (+0.0%†) | 5.28 → 5.08 (-3.8%†) | 13.54 → 13.28 (-1.9%†) | 3.83 → 3.86 (+0.9%) |

Values are medians. † marks overlapping observed ranges. The unchanged 10,000-page case has one pair, so its CPU and wall changes are directional. The original saved-audit workloads passed their benchmark oracles, preserving 7,013 requests and 398,000 rule rows per 1,000-page run, and 70,013 requests and 3,980,000 rule rows per 10,000-page run. Raw samples include throughput and final output sizes.

The supplemental 240-page crawl uses 62,908,835 HTML bytes in total, with repeated markup nodes, roughly 256 KiB per page, and 19–25 discovered anchor references per page. The 24-page full audit uses 2 MiB of padding on captured HTML and on the synthetic 404 body. Each full audit preserves all 9,552 findings and the original request counts. The Chromium case uses 128 KiB of padding and retains all 4,776 findings per export. Fixed HTTP dates make the added workloads reproducible without removing response headers from comparison.

The supplemental sampler sums simultaneous process RSS and also records sampled PSS and the CLI's exit high-water mark. The table uses the larger of sampled RSS and that leader mark for supplemental workloads. Simultaneous RSS alone fell from 557.85 to 24.98 MiB (95.5%) for the 240-page crawl and from 588.38 to 82.04 MiB (86.1%) for the large-body audit. The conservative table includes higher exit marks that tracked the measuring parent's pre-exec high-water. Chromium shares memory across processes. The measured candidate peak was under 1.06 GiB in its largest rendering sample, while median sampled PSS moved from 384.90 to 383.31 MiB. The Chromium CPU, wall and RSS ranges overlapped.

The 1,000-page replay reopened the same committed journal in both versions, emitted exact snapshots and repeated zero committed-page requests. Its sampled named-workspace peak includes a prior published snapshot and the staged replacement. Final disk usage matched. The unchanged benchmark also samples named workspace files. The added sampler counts allocated blocks of open anonymous files in the tested directories.

In the isolated 10 MiB Chromium fulfillment codec comparison, median peak RSS fell 62.0% and elapsed ranges overlapped. This component test measures serialization and excludes Chromium, HTTP, and rule execution.

## Architecture

- Resumable CLI crawls keep exact normalized URL keys in SQLite. An indexed, disk-backed SQLite ready queue preserves FIFO order, host eligibility, and retry priority. A URL stays in the durable frontier until its record, compressed page and discoveries commit. The final JSON snapshot streams replayed pages through an atomic, synchronized file publication.
- Fresh audits retain their exact in-memory ready frontier. They capture original HTML and browser evidence in independently readable, checksummed temporary frames. Page-local processing reopens one parsed Context at a time. Cross-page rules use indexed inventory metadata and read the original peer HTML on demand. Stored analysis also reads one page at a time, including historical JSON snapshots with shared metadata after their pages arrays.
- The HTTP memo keeps up to 16 MiB of response body allocations per run in memory and compresses larger entries into an anonymous file. Cache hits preserve bytes, decoded text, status, headers, redirects and original response times. A staging error stops the audit before it can publish incomplete findings. Chromium fulfillment avoids redundant body copies and owns its process and scratch cleanup.
- Worker admission uses a per-slot transport byte estimate and Linux host and cgroup headroom. It allows running workers to finish under pressure and preserves the existing concurrency limit. Pending retries, browser delays and crawl deadlines use the existing scheduling rules.

The design follows the disk-resident frontier used in Mercator and the block-I/O model of external-memory algorithms. SQLite unique keys preserve exact membership, and short transactions separate durable frontier state from its current ready order. [Heydon and Najork, *Mercator*](https://research.google/pubs/mercator-a-scalable-extensible-web-crawler/) [Aggarwal and Vitter, *The Input/Output Complexity of Sorting and Related Problems*](https://doi.org/10.1145/48529.48535) [SQLite query planning](https://www.sqlite.org/queryplanner.html) [SQLite WAL](https://sqlite.org/wal.html)

## Verification and limits

All 21 validation commands passed, including 361 default Rust tests, Clippy, 398 rules and 2,495 fixture cases, 14 opt-in Chromium tests, Playwright, MCP, and the original forced-stop 10,000-page recovery test. The documentation site built and all 10 site tests passed. The existing tests, fixtures, benchmark workloads, and rule definitions are byte-identical to the starting revision.

The independent audit verified exact fresh and stored reports, authenticated dashboard and saved exports, historical TEXT and compressed journals, disk-full rollback, large findings across frame boundaries, cleanup on disconnect, and lossless replay. In the graceful Chromium interruption test, the candidate recovered all 12 rendered pages and the baseline recovered 11. Both preserved committed SQLite records and repeated zero completed-page GETs. Ten candidate pre-DevTools SIGTERM runs exited with status 130, preserved the previous report, and left no observed live Chromium descendants or private scratch paths. One exploratory pair captured different LCP candidates. The raw mismatch is preserved. The final baseline self-control and both comparison orders matched exactly on all 12 pages.

The CLI production ceiling remains 10,000 pages. The admission estimate covers transport buffers. Cross-page graphs, URL and evidence indexes, near-duplicate features, Chromium internals, and response APIs that return a complete report still have workload-dependent memory costs. All recorded candidate RSS peaks were below 4 GiB, including Chromium, with zero observed swap. This account could not delegate a 5 GiB per-run cgroup, so a strict aggregate ceiling for all supported inputs remains unverified. No swap was configured. [Linux cgroup v2 memory controller](https://docs.kernel.org/admin-guide/cgroup-v2.html)

## Environment

Debian GNU/Linux 13.7 (trixie), Linux 6.18.64, x86_64 AMD EPYC 9V74 80-Core Processor. The task could use logical CPUs 0–4 with a four-core quota (`cpu.max=400000 100000`). Linux exposed 18,440,076 KiB total RAM and 15,356,052 KiB available at the environment observation. The shared cgroup limit was 17,179,869,184 bytes (16 GiB), with `memory.high=max`, `memory.swap.max=max` and zero configured swap. Both binaries used Rust 1.100.1 (`20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`), Cargo 1.100.1 and LLVM 23.1.5. Browser tests used Chrome for Testing 143.0.7499.4. The archive includes the commands' original output and executable checksums.
