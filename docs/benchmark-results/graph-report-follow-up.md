# Graph, cross-page analysis, and report benchmarks

The starting branch revision was `31142ef45d651aa339a69a01718ae90ac9d003ff`, using production code `ee8c1eff704cdc985c27b49161fbadc585fe1bbd`. The candidate production revision is `230ac1077ed294b4351e92025279d6c6eb8f2d89`. Production workloads and component measurements used deterministic synthetic or loopback fixtures. [Raw samples, exact output checks, and reproduction commands](graph-report-follow-up.tar.gz)

## Results

| Workload | Pairs | Wall (s) | CPU (s) | Peak RSS (MiB) | Peak disk (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Link scoring, 100,000 nodes | 3 | 0.174 → 0.097 (-44.6%) | 0.181 → 0.099 (-45.4%) | 25.55 → 13.13 (-48.6%) | 0.00 → 0.00 |
| Link scoring, 1 million nodes | 3 | 1.928 → 1.991 (+3.3%) † | 1.977 → 1.992 (+0.7%) † | 244.34 → 41.43 (-83.0%) | 0.00 → 59.82 |
| Link scoring, 1 million nodes (in-memory experiment) | 3 | 1.928 → 1.221 (-36.6%) | 1.977 → 1.225 (-38.1%) | 244.34 → 91.72 (-62.5%) | 0.00 → 0.00 |
| Duplicate cohorts, dense (256 pages) | 3 | 9.038 → 0.003 (-99.97%) | 9.007 → 0.002 (-99.97%) | 66.21 → 4.98 (-92.5%) | — |
| Duplicate cohorts, grouped (320 pages) | 3 | 2.831 → 0.003 (-99.9%) | 2.823 → 0.003 (-99.9%) | 21.37 → 4.98 (-76.7%) | — |
| Duplicate cohorts, disjoint (20,000 pages) | 3 | 0.457 → 0.131 (-71.4%) | 0.456 → 0.130 (-71.5%) | 99.10 → 18.41 (-81.4%) | — |
| Saved CLI comparison, two 1M-page archives | 3 | 50.33 → 15.87 (-68.5%) | 48.08 → 15.73 (-67.3%) | 8,163.11 → 21.95 (-99.7%) | 0.38 → 156.70 |
| Saved HTML download, 398,000 findings | 3 | 8.30 → 10.16 (+22.5%) | 7.74 → 9.69 (+25.2%) | 1,096.43 → 30.80 (-97.2%) | 0.00 → 324.76 |
| Saved console, 398,000 findings | 3 | 7.55 → 4.29 (-43.1%) | 7.50 → 4.26 (-43.2%) | 1,616.30 → 866.75 (-46.4%) | — |
| Crawl with duplicate/canonical/sitemap evidence, 128 pages | 3 | 14.46 → 6.62 (-54.2%) | 13.87 → 6.18 (-55.5%) | 62.85 → 63.62 (+1.2%) | 23.65 → 23.59 (-0.2%) |
| Historical crawl comparison, 25,000 pages per side (sparse) | 3 | 1.88 → 0.80 (-57.4%) | 1.95 → 0.88 (-54.9%) | 420.87 → 45.18 (-89.3%) | 0.03 → 25.54 |
| Historical crawl comparison, 25,000 pages per side (dense) | 3 | 5.54 → 4.90 (-11.5%) | 6.14 → 4.96 (-19.3%) | 1,426.77 → 45.25 (-96.8%) | 0.07 → 123.09 |
| Original saved CLI audit, 1,000 pages | 3 | 21.86 → 20.64 (-5.6%) | 19.98 → 19.01 (-4.9%) | 89.33 → 91.17 (+2.1%) | 331.55 → 331.49 † |
| Original saved CLI audit, 10,000 pages | 1 | 263.42 → 271.75 (+3.2%) | 247.91 → 255.75 (+3.2%) | 409.54 → 411.49 (+0.5%) | 3,314.27 → 3,314.05 |

Values are medians, with changes relative to the preceding implementation. † marks overlapping observed ranges. The 10,000-page result comes from one pair and is directional. The original audits passed their workload oracles, including 7,013 requests and 398,000 rule rows per 1,000-page run, and 70,013 requests and 3,980,000 rule rows per 10,000-page run. Throughput was 45.76 → 48.45 pages/s at 1,000 pages and 37.96 → 36.80 pages/s at 10,000 pages. Peak candidate RSS across those original audits and the cross-page crawl was 411.5 MiB.

The million-node link workload had 19.6 million input links and 15.7 million followed links, with degrees ranging from 0 to 96. All score vectors matched bit for bit. The duplicate-cohort component checks at one million pages verified every URL against the fixture oracle. The dense and disjoint inputs took 4.39 s and 5.46 s and peaked at 422 MiB and 839 MiB, respectively, in single candidate runs.

The isolated page lookup over one million finding rows took 334.51 ms → 27.72 µs over seven warmed pairs. Query plans and a separate CLI check verify exact matching when different URLs share the same index hash. Each of the two one-million-page CLI archives contains one million findings, one million crawl rows, and one million coverage entries. The historical crawl comparison covered 75,000 and 425,000 links per side and returned identical ordered JSON at both densities.

All 240,626,216 bytes of the 398,000-finding HTML download matched. The HTML path traded wall time and temporary disk for lower RAM. The terminal archive returned the same 43,722 output bytes. Each cross-page crawl returned all 50,944 findings, preserved all 902 fixture requests, and matched normalized complete reports. The HTML, cross-page crawl, and historical crawl comparisons use sampled RSS. Their raw artifacts also retain exit or in-process high-water counters. Disk measures allocated scratch for HTML, graph, and stored comparisons, and the benchmark workspace where the runner includes output files. The first stored CLI pair overlapped a short functional check. The raw artifacts retain it, and the reported medians use its quiet replacement.

## Implementation

- Link scoring uses numeric node IDs and source-ordered compressed sparse rows. The destinations spill to an anonymous file when they exceed 32 MiB. Degree calculations count the same links, and score propagation keeps the recorded source order and existing floating-point operations. Dashboard graph views share compact adjacency offsets and reuse exact aggregation of groups and recorded depth lanes.
- Cross-page rules reuse indexed hreflang, sitemap, and duplicate-content observations while page Contexts are processed one at a time. Dependency-count propagation computes the same isolation fixed point with work proportional to the affected graph. Near-duplicate summaries keep exact counts and the existing ordered evidence, with the established candidate selection unchanged.
- Detail and rule-page queries project the fields they use and read native text incrementally. Rule-page lookup verifies the original URL after seeking its indexed hash. Historical comparisons use bounded SQLite staging and exact ordered sets. Large crawl-relationship comparisons stream changes, including every differing inbound-link triple, through a private file.
- Saved and retained HTML exports stage finding rows on disk and stream the same complete report. Stable category, severity, and brief ordering survived byte comparison. Their own download slots keep existing gzip and professional-export admission intact. Console grouping indexes findings and keeps exact distinct counts and the original examples.

The graph and data layouts follow locality and block-I/O principles from graph processing and external sorting. Sonjoo preserves its existing mathematics and order, including full numerical vectors in the graph experiment. Ordered B-tree projections support exact membership and indexed subset queries. [GraphChi](https://www.usenix.org/conference/osdi12/technical-sessions/presentation/kyrola) [X-Stream](https://doi.org/10.1145/2517349.2522740) [WebGraph](https://doi.org/10.1145/988672.988752) [Aggarwal and Vitter](https://doi.org/10.1145/48529.48535) [Graefe](https://doi.org/10.1145/152610.152611) [Bayer and McCreight](https://doi.org/10.1007/BF00288683) [SQLite query planning](https://www.sqlite.org/queryplanner.html)

The near-duplicate experiment retains the current shingle similarity and candidate process. It changes how exact matching cohorts and each requested result are represented. [Broder](https://doi.org/10.1109/SEQUEN.1997.666900) [Xiao et al.](https://doi.org/10.1145/1367497.1367516)

## Verification and limits

All 21 validation commands passed, including 385 default Rust tests, Clippy, all 398 rules and 2,495 validation cases, 14 opt-in Chromium tests, Playwright, MCP, and the existing 10,000-page forced-stop recovery test. The documentation site built and its 10 tests passed. Existing tests, fixtures, benchmarks, and rule assets are byte-identical to the starting revision.

The independent audit matched 82 HTTP scenarios, 12 MCP calls, and 6 CLI calls across native and legacy saved archives. It checked the complete fresh output, graph mathematics, exact ordered historical diffs, PDF text and raster comparisons, stalled HTML clients alongside gzip, and scratch cleanup. The encoding checks verified the original behavior for invalid UTF-8, strict JSON escapes, and valid legacy UTF-16 databases. The evidence includes the independent findings, fixes, and individual revision receipts.

The one-million-record fixtures exercise isolated components and synthetic stored data. The production crawl ceiling remains 10,000 pages. Graph vertices and numeric rank vectors still scale with page count. Some inventory sorting, graph and report metadata, full structured responses, CSV output buffers, and Chromium's PDF layout remain proportional to the data or output size. Legacy shapes that require the compatibility reader can still materialize the archive. The measured candidate workloads stayed below 4 GiB RSS. A universal 5 GiB hard memory ceiling remains unverified. These runs used the observed 16 GiB shared cgroup and zero configured swap. The evidence archive includes a complexity inventory by production path. [Linux cgroup v2 memory controller](https://docs.kernel.org/admin-guide/cgroup-v2.html)

## Environment

Debian GNU/Linux 13.7 (trixie), Linux 6.18.64, x86_64 AMD EPYC 9V74 80-Core Processor. Logical CPUs 0–4 were visible with a four-core quota (`cpu.max=400000 100000`). Linux exposed 18,440,076 KiB total RAM and 17,153,936 KiB available at the environment observation. The shared cgroup limit was 17,179,869,184 bytes (16 GiB), with `memory.high=max`, `memory.swap.max=max` and zero configured swap. Both application builds used Rust 1.100.1 (`20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`), Cargo 1.100.1, and LLVM 23.1.5. Browser tests used Chrome for Testing 143.0.7499.4. The archive includes the raw environment readings, operating-system resource limits, and executable checksums.
