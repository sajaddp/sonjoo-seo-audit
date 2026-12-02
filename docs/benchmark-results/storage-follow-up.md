# Sonjoo storage and durability follow-up

Measured on 2026-12-02 against branch revision `9c2ecde28fae5ae98210b2f74d51f79984ea8134` (baseline binaries built from production-equivalent `7fa6d8fca0cf64d91f5974f13ed4d289e455e190`). The measured candidate is `44b2e2625de7de572ba705428c5c800def17117b`. [Measured data, reproduction and research archive](storage-follow-up.tar.gz)

## Production measurements

| Workload | Pairs | CPU (s) | Wall (s) | Peak RSS (MiB) | Peak workspace (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,000-page saved audit | 3 | 20.30 → 19.81 (-2.4%†) | 22.26 → 21.57 (-3.1%†) | 104.68 → 111.61 (+6.6%) | 332.53 → 332.42 (-0.0%†) |
| 10,000-page saved audit | 2 | 257.63 → 262.12 (+1.7%†) | 275.00 → 279.71 (+1.7%†) | 636.29 → 643.80 (+1.2%) | 3,314.09 → 3,314.74 (+0.0%) |
| Saved JSON + gzip pipeline → direct gzip | 5 | 2.82 → 1.98 (-29.7%) | 2.70 → 2.00 (-26.2%) | 33.27 → 32.39 (-2.6%) | 347.73 → 174.16 (-49.9%) |
| Plain saved CLI JSON | 5 | 2.11 → 2.00 (-5.5%†) | 2.12 → 2.00 (-5.8%†) | 30.50 → 32.04 (+5.0%) | 514.34 → 512.60 (-0.3%†) |
| Plain dashboard JSON | 5 | 1.97 → 2.02 (+2.4%†) | 1.93 → 2.00 (+3.8%†) | 34.26 → 35.93 (+4.9%) | 341.98 → 341.98 (+0.0%†) |

The table shows medians. † marks overlapping observed ranges. The 10,000-page case reports two pairs with opposite orders. Both directions passed the original oracles. CPU and elapsed deltas reversed between pairs. The reverse-order orchestration command returned status 1 after recording both passing worker exits and the passing case results. Independent checks verified its raw samples and calibration. The unchanged saved audits include SQLite persistence and JSON export. Their official disk sampler covers the isolated worker directory. The dedicated export and spool samplers also measure open temporary files. The gzip comparison and the plain export checks each use one identical 1,000-page saved database.

The direct gzip export reconstructed all 398,000 findings while using approximately half the peak workspace of the previous JSON renderer piped through system gzip. Its median output was 8,941,957 bytes versus 6,804,453 bytes for the system gzip pipeline. The selected fast implementation trades a larger compressed result for lower CPU, elapsed time and workspace use on this workload.

The 1,000-page no-save spool isolation held crawl concurrency at one for exact ordered comparisons. An exploratory concurrent run reordered page completion. The unchanged saved-audit cases keep their original concurrency. Category spool bytes fell 97.5% and sampled peak workspace fell 37.6%. CPU and wall-time ranges overlapped. Peak RSS increased 6.5%. Gross process-accounted writes fell 36.8%, with effectively unchanged writes after subtracting cancellations.

The resource-heavy journal input had 14,447 bytes of median HTML and about 19 anchors per page. A 1,000-page resource-heavy crawl with a forced stop completed recovery on both revisions with zero GETs repeated for committed pages and equivalent final snapshots after removing clock values. Its checkpointed journal shrank from 16,470,016 to 2,125,824 bytes (87.1%). The published JSON snapshot stayed around 15.2 MB. In three pairs of a separate SQLite transaction component, the gzip journal reduced final journal size by 84.5%, peak DB plus WAL by 65.1%, and Linux process-accounted writes by 48.7% (4.20× to 2.15× input bytes). Write-time ranges overlapped. Warm p95 page reads rose from 6.56 to 13.11 μs. The write ratio measures application and operating-system activity. Device-level amplification was outside the experiment. One 100-page resource-heavy saved CLI trace per revision measured 11,361,033 → 942,273 bytes of temporary writes (−91.7%). The DB plus WAL write ratio stayed near 2.15× final DB size, with the same synchronization counts. The traces verify bytes and integrity and exclude timing claims.

## Storage design

- SQLite keeps its existing audit schema and transaction semantics. New crawl journal pages of at least 4 KiB use a versioned gzip page only when it is smaller than the original. Each page decodes within its recorded length and checks its checksum. Historical TEXT can coexist with compressed rows. Resuming a journal with compressed rows requires updated Sonjoo. Published snapshots and saved audits remain readable by older versions.
- Snapshot and gzip file publication write to a private file on the destination filesystem, synchronize it and rename it when complete. Journal recovery removes only an abandoned staging file owned by the locked crawl. Gzip starts its real output member before rendering to catch unavailable space at the first write. Atomic publication and SQLite rollback handle failures at later writes. A killed gzip file writer can leave its private unpublished stage. Full-size space forecasting would require a reliable reservation for SQLite allocation, WAL, quotas and filesystem behavior.
- Standard `.json.gz` exports stream the serializer through gzip. Saved downloads use compressed scratch only and lease an export slot through response completion or disconnect. Uncompressed exports remain available. Incremental SQLite BLOB reads avoid an archive-sized compressed buffer for existing saved reports.
- Audit category spools use independent checksummed 256 KiB Zstandard level-1 frames. Lengths are validated before allocation, and the decoder limits the window to 256 KiB. Multi-frame findings preserve byte order and the full emitted row. The persisted audit compression remains gzip.
- Current saved audits retain the historical single-member gzip payload required by the existing saved-audit readers and frozen benchmark oracle. In the 1,000-page production baseline, queryable result rows and their four indexes accounted for 165,920,768 of 173,682,688 bytes. The native gzip archive accounted for 5,804,032 bytes. Compact indexed storage has the larger opportunity.

## Database and compression experiments

The engine comparison used 1,000 captured healthy fixture pages with 2,137–2,411 bytes of HTML and 3–7 links per page. Each URL had 398 findings. Durable page updates committed individually and findings in 20-page batches. Outputs and query digests matched across all engines.

| Measured implementation | Final disk (MiB) | Peak disk (MiB) | Peak RSS (MiB) | Durable wall (s) | Kernel writes / payload | Point-read p95 (μs) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SQLite WAL FULL | 104.87 | 112.68 | 64.42 | 4.81 | 5.55× | 9.1 |
| SQLite WITHOUT ROWID | 102.46 | 110.28 | 62.71 | 4.64 | 4.87× | 11.6 |
| RocksDB synchronous WAL + Snappy | 35.08 | 70.77 | 73.64 | 4.35 | 2.23× | 11.1 |
| DuckDB, one thread | 225.51 | 241.12 | 353.98 | 7.75 | 4.15× | 1,132.0 |
| LMDB synchronized | 225.54 | 225.54 | 258.89 | 4.26 | 8.57× | 20.1 |

The medians describe these adapters. The comparison includes measured CPU, insertion and query latency distributions and transient flush, checkpoint and compaction space in the archive. RocksDB had the smallest store in its tested compressed configuration. SQLite already provides the query model, compatible on-disk data, process coordination, and transactional recovery Sonjoo uses. Automated process-exit checks recovered committed data and discarded uncommitted changes across all four engines. [SQLite WAL](https://sqlite.org/wal.html) [O’Neil et al., *The Log-Structured Merge-Tree*](https://www.cs.umb.edu/~poneil/lsmtree.pdf) [Dong et al., *Optimizing Space Amplification in RocksDB*](https://www.cidrdb.org/cidr2017/papers/p82-dong-cidr17.pdf) [Raasveldt and Mühleisen, *DuckDB*](https://hannes.muehleisen.org/publications/SIGMOD2019-demo-duckdb.pdf) [LMDB C API](https://github.com/LMDB/lmdb/blob/mdb.master/libraries/liblmdb/lmdb.h)

The codec matrix tested gzip and Zstandard levels, 64 KiB to 1 MiB frames, stream modes, trained dictionaries and random block reads with exact byte reconstruction. At the selected 256 KiB block size, Zstandard level 1 used less disk and CPU than gzip level 1 across captured crawl and finding inputs and their higher-entropy variants. Detailed sizes, codec versions, repeat ranges, resident memory and random-read latencies are in the archive. A separate prototype reduced the SQLite projection for 39,800 findings from 16,420,864 to 4,468,736 bytes with numeric IDs and byte-exact detail interning. Median storage results are distinct from this exploratory single-run-per-layout projection. It kept all 15 columns, with a warm p95 row lookup increase from 7.0 to 9.2 μs. [Zstandard format](https://www.rfc-editor.org/rfc/rfc8878) [Gzip format](https://www.rfc-editor.org/rfc/rfc1952) [SQLite WITHOUT ROWID](https://sqlite.org/withoutrowid.html)

## One-million-page design envelope

The scratch SQLite prototype assigns compact page and rule ordinals, stores independently readable page blocks, and uses a sparse numeric failure index. The test corpus includes 1,000 real fixture URL groups and 398,000 findings, with a deterministic 0, 2, 8 or 24 KiB binary appendix on HTML before Base64. The appendix assignment was 50%, 30%, 10% and 10%. The tested 8-page Zstandard layout used 8,474,624 bytes native and had a 0.91 ms p95 page read. The 32-page version used 7,028,736 bytes and had a 2.96 ms p95. Exporting 32-page blocks with gzip levels 1, 6 and 9 took 0.747, 2.029 and 5.729 seconds. Workspace peak fell from 31,137,564 bytes at level 1 to 27,030,254 bytes at level 9.

Multiplying these component bytes by one million similarly composed pages gives **6.55 GiB native** and **25.17 GiB peak with the gzip-9 export** for the 32-page layout. The conditional peak exceeds 20 GiB. One-million-record aggregate RAM was unmeasured, so the 4 GiB goal and 5 GiB ceiling are unverified at that size. The results describe this corpus with repeated rule templates and a controlled HTML entropy distribution. A future mode can make the versioned blocks authoritative and index only the page and rule ordinals its queries need. Readers can use the format marker to select the matching archive reader, and direct gzip export can consume blocks in recorded order. That mode would need measured checkpoint and destination reservations and an audit engine that streams page contexts under the aggregate memory limits. The production crawl ceiling remains 10,000 pages.

## Verification

- All 346 standard Rust tests, formatting, Clippy, 14 opt-in Chromium tests, Playwright workflows, MCP SDK compatibility, and the 10,000-page recovery fixture passed. The documentation site built and all 10 site tests passed. The complete rule validation passed all 398 rules and 2,495 cases.
- Independent comparisons matched fresh and stored output, scoring model 9, legacy TEXT and gzip archives, saved and retained dashboard reports, and a 320,048-byte finding crossing a spool boundary. The five injected failure checks preserved earlier outputs and recovered committed data. Compressed exports passed checks for CRC errors, concurrent leases, and interrupted cleanup.
- One rendered comparison initially selected different Largest Contentful Paint elements. The failure is archived. All three isolated reruns passed unchanged, with 12 rendered pages each for baseline-self and both comparison orders.

## Environment

| Specification | Observed value |
| --- | --- |
| OS | Debian GNU/Linux 13.7 (trixie), Linux 6.18.64, glibc 2.41 |
| CPU | AMD EPYC 9V74 80-Core Processor, x86_64, five visible logical CPUs (`0–4`) |
| CPU quota and RAM | cgroup `cpu.max=400000 100000` (four CPU equivalents), 16 GiB cgroup memory limit |
| Available capacity at capture | 18,440,076 KiB visible RAM, 17,350,520 KiB available RAM, 46,606,622,720 bytes free workspace disk |
| Other limits | 16,384 open files, no active swap, `memory.swap.max=max`, `pids.max=max` |
| Tools | Rust 1.100.1 (`20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`), Cargo 1.100.1, Python 3.12.14, Node 24.22.3 |
| Browser | Playwright 1.57.0 with Chrome for Testing 143.0.7499.4 |

The archive includes raw readings, executable hashes and input hashes. Audits and export tests use deterministic fixtures inside a loopback-only network namespace.
