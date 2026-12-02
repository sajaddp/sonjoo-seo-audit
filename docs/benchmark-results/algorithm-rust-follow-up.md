# Sonjoo algorithm and Rust performance follow-up

Measured on 2026-12-02. The comparison starts at branch revision `a449b9370abe0e734da498e3f686c3ee95531e4a`. The baseline binaries were built from its production-equivalent parent `db355e1dd9c644a279f392c6b43eb27798247b15`. The candidate binaries were built from `7fa6d8fca0cf64d91f5974f13ed4d289e455e190`. Both used the same lockfile and deterministic local fixture version 1, seed 719777. [Raw measurements, research notes, and reproduction files](algorithm-rust-follow-up.tar.gz)

## Production measurements

| Workload | Paired runs | Peak RSS (MiB) | CPU (s) | Wall (s) | Throughput | Peak disk (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Saved CLI audit, 1,000 pages | 5 | 104.77 → 105.05 (+0.3%†) | 21.58 → 19.13 (-11.4%) | 23.31 → 20.95 (-10.1%) | 42.89 → 47.73 (+11.3%) | 331.52 → 331.53 (+0.0%†) |
| Saved CLI audit, 10,000 pages | 3 | 635.10 → 636.69 (+0.3%) | 348.29 → 255.41 (-26.7%) | 367.73 → 272.40 (-25.9%) | 27.19 → 36.71 (+35.0%) | 3,311.09 → 3,314.03 (+0.1%†) |
| Stored CLI replay, 1,000 resource-heavy pages | 3 | 1,101.93 → 1,085.14 (-1.5%) | 30.48 → 25.28 (-17.1%) | 32.41 → 27.34 (-15.6%) | 30.86 → 36.58 (+18.5%) | 201.37 → 201.37 (+0.0%†) |
| Saved CLI JSON, 1,000 pages | 5 | 30.73 → 31.71 (+3.2%) | 2.15 → 2.17 (+1.1%†) | 2.15 → 2.19 (+1.7%†) | 81.87 → 80.50 (-1.7%†) | 515.26 → 509.15 (-1.2%†) |
| Dashboard JSON download, 1,000 pages | 5 | 34.54 → 35.43 (+2.6%) | 1.85 → 2.14 (+15.7%†) | 1.83 → 2.15 (+17.0%†) | 96.11 → 82.16 (-14.5%†) | 341.98 → 341.98 (+0.0%†) |

Values are medians from alternating baseline and candidate runs. † marks overlapping observed ranges. Throughput is pages/s for audit and replay and MiB/s for saved JSON. The CLI audit cases use the original fixture, oracle, preflight, and saturation check. They evaluate all 398 default rules and include SQLite save and JSON export.

The saved CLI and dashboard JSON outputs each contained 398,000 findings and matched after normalizing JSON object key order. Their median peak RSS rose by 1,000 and 908 KiB, respectively, and their CPU and wall-time effects are inconclusive. The dashboard median wall-time ratio rose 17.0%, with mixed paired directions and a median paired change of +1.6%.

The intermediate replay revision lowered peak RSS by 1.4%. Median CPU and wall time rose about 4.6%, with overlapping ranges. The pilot launcher inflated later RSS observations before the comparison was moved to a separate process. The table uses only the corrected replay harness.

## Algorithm and ownership decisions

- Crawl records use separate first-position indexes for exact and normalized URLs. Across an audit's own-record lookups, expected hash operations and URL normalizations now grow linearly with inventory size. A scan per page could inspect `P(P+1)/2` rows for `P` distinct pages. The indexes use linear audit-scoped space and return borrowed records. For mutable public inputs, the inventory identity and normalization policy still govern which lookup is valid. Near-duplicate shingles, candidate generation, scoring, and evidence order follow the same algorithm. [Broder, *On the resemblance and containment of documents* (1997)](https://www.cs.princeton.edu/courses/archive/spring13/cos598C/broder97resemblance.pdf) [Rust collection complexity](https://doc.rust-lang.org/std/collections/index.html#performance) [Rust `Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html)
- Stored replay drops the file buffer before building contexts and moves its parsed snapshot into the result. Single-page and stored analysis avoid building a discarded site inventory. In six isolated loader pairs with identical structures, modeling the old borrowed lifetime using the public borrowed loader, peak RSS fell from 145,848 to 112,054 KiB, a 23.2% reduction. The isolated wall and CPU ranges overlapped. [Rust `Cow::into_owned`](https://doc.rust-lang.org/std/borrow/enum.Cow.html#method.into_owned)
- Robots product tokens, unprefixed sitemap structures, and fixed visible-text patterns reuse compiled expressions without changing patterns or evidence precedence. Three paired 1,000-page audits isolated this change and measured 11.6% lower CPU, 10.8% lower wall time, and 0.8% higher peak RSS. The profiling sampler reported a timer warning, so its stack weights were used to select candidates and are reported separately in the archive. [Rust `LazyLock`](https://doc.rust-lang.org/std/sync/struct.LazyLock.html) [Rust regex performance guidance](https://docs.rs/regex/1.13.2/regex/#sharing-a-regex-across-threads-can-result-in-contention)

The isolated lookup test builds each index and performs four exact lookups and one normalized lookup per query on the existing healthy fixture URL inventory. All designs returned identical row offsets, including duplicates, tracking parameters, fragments, and misses.

| Records | Linear scan | Sorted index | Selected hash index |
| ---: | ---: | ---: | ---: |
| 1,000 | 322.195 ms | 3.350 ms | 1.767 ms |
| 10,000 | 34,773.036 ms | 45.448 ms | 17.782 ms |

The 10,000-record linear control ran once. Each other cell is a five-run median. At 10,000 records the sorted and hash indexes had estimated payloads of 762,487 and 1,642,478 bytes, respectively. These estimates exclude allocator and hash-table control overhead. The three early index-only 1,000-page CLI pairs had overlapping CPU, wall, and peak RSS ranges.

The existing crawler frontier, near-duplicate candidate representation, and streamed report storage were also reviewed. A different frontier would need mixed-origin evidence and preserve dispatch and retry order. The largest pinned near-duplicate corpus produces 1,980 pairs from 600 representatives, a sparse workload under the evaluated bitmap density bound. Existing sequential report spooling keeps large output off the heap. [Heydon and Najork, *Mercator* (1999)](https://research.google/pubs/mercator-a-scalable-extensible-web-crawler/) [Chambi et al., *Better bitmap performance with Roaring bitmaps* (2016)](https://arxiv.org/abs/1402.6407) [Vitter, *Algorithms and Data Structures for External Memory* (2006)](https://www.ittc.ku.edu/~jsv/Papers/Vit.IO_book.pdf)

## Verification

- All 336 standard Rust tests, formatting, Clippy with warnings denied, all 14 opt-in Chromium tests, Playwright workflows, MCP SDK compatibility, and 10,000-page forced recovery passed. The documentation site built and all 10 site tests passed. The complete validation passed 398 of 398 rules and 2,495 of 2,495 fixture cases.
- Independent comparison preserved scoring model 9, matched fresh 100-page healthy and resource-heavy audits, matched 12 Chromium-rendered pages, and analyzed one identical captured 100-page snapshot on both revisions. Saved CLI, API and export comparisons included PDF and XLSX, historical archives, concurrent downloads, disconnect cleanup, and error responses.
- Additional checks preserved exact and normalized first-match lookup, near-duplicate evidence order, visible-text precedence, six sitemap variants, and the historical stored-crawl schema. Existing tests, fixtures, benchmarks, dependency locks and audit assets are byte-identical to the starting revision.

## Environment and reproduction

| Specification | Observed value |
| --- | --- |
| Operating system | Debian GNU/Linux 13.7 (trixie), Linux 6.18.64, glibc 2.41 |
| CPU and architecture | AMD EPYC 9V74 80-Core Processor, x86_64, five visible logical CPUs (`0–4`) |
| CPU and memory limits | cgroup `cpu.max=400000 100000` (four CPU equivalents), 16 GiB cgroup memory limit |
| RAM and disk at capture | 18,440,076 KiB visible RAM, 17,031,024 KiB available RAM, 50,718,396,416 B free workspace disk. At the start of the final 1,000-page and 10,000-page audit runs, available RAM was 17,353,044 KiB and 17,328,516 KiB |
| Other limits | 16,384 open files, no active swap, cgroup `memory.swap.max=max` and `pids.max=max` |
| Tools | Rust 1.100.1 (`20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`), Cargo 1.100.1, target `x86_64-unknown-linux-gnu`, Python 3.12.14, Node 24.22.3 |
| Browser | Playwright 1.57.0 with Chrome for Testing 143.0.7499.4 |

The archive includes the commands for reading the environment directly, building release binaries at both revisions, running the original fixture cases and calibration, repeating the stored crawl and saved report workloads, and running the independent differential. Both revisions ran serially in alternating order with loopback-only networking. Process CPU is user plus system time. Audit and replay RSS use the greater of sampled process-group RSS and the worker high-water mark. Saved JSON reports use the process RSS high-water mark and include open temporary spool files in peak logical disk use. The original CLI audit budgets were 900 s, 6,144 MiB RSS, and 1,024 MiB disk for 1,000 pages, and 2,400 s, 12,288 MiB RSS, and 8,192 MiB disk for 10,000 pages.
