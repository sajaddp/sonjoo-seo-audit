# Sonjoo crawl benchmark

Sonjoo's benchmark suite measures the production crawler, rule analysis,
reporting, and journal recovery against deterministic websites served on
loopback. The results describe these workloads on the recorded machine.

The fixed architectural ceiling is **10,000 page records per crawl**. The
engine and configuration accept up to 10,000 records, as does
`sonjoo crawl --max-pages`. The scale CLI audit sets `crawler.max_pages`
in its configuration file. The `sonjoo audit --max-pages` flag and
dashboard HTTP API accept up to 1,000 records. List mode accepts up to
1,000 seeds, and the engine accepts concurrency up to 20.

## CPU and memory optimization results

See the release-to-release comparison for the six-run crawl suite, saved JSON
download measurements, and complete verification record.
[Sonjoo 1.2.1 performance comparison](benchmark-results/v1.2.1-comparison.md)

The follow-up compares the previously optimized revision with the crawl record,
compiled-expression, and stored replay changes.
[Algorithm and Rust performance follow-up](benchmark-results/algorithm-rust-follow-up.md)

The storage follow-up measures journal recovery, gzip exports, and embedded database alternatives.
[Storage and durability follow-up](benchmark-results/storage-follow-up.md)

The out-of-core follow-up measures streamed captures, bounded audit processing, and Chromium recovery.
[Out-of-core crawl and audit benchmarks](benchmark-results/out-of-core-follow-up.md)

The graph and reporting follow-up measures link scoring, cross-page analysis,
stored comparisons, and saved HTML downloads.
[Graph, cross-page analysis, and report benchmarks](benchmark-results/graph-report-follow-up.md)

The final independent audit compares the tagged release and the optimized branch,
including the stock workloads, isolated million-record workloads, and release gates.
[Final independent scalability audit](benchmark-results/final-independent-audit.md)

The Task 5 acceptance audit records the fresh comparisons, the forced-exit
cleanup correction, and the release and storage acceptance decisions.
[Task 5 acceptance audit](benchmark-results/task-5-acceptance-audit.md)

## Release 1.2.1 reference measurements

The 2026-11-28 benchmark measured commit
`b94cda4a6cf772e1661faa9b05c9180e349758f3` on an Apple M4 using Rust 1.100.1
and `--release --locked`. Each workload ran once. Disk usage is unavailable
in the recorded results.

### CLI audit

The healthy fixture used version 1 and seed 719777 with all 398 default
rules. Configured concurrency was 10 for 1,000 pages and 20 for 10,000,
with per-host concurrency of 5, zero configured crawl delays, and
external link checks disabled.

| Workload | Wall time | Peak RSS |
| --- | ---: | ---: |
| 1,000 pages, SQLite and JSON | 16.03 s | 157 MiB |
| 10,000 pages, SQLite and JSON | 237.77 s | 1.12 GiB |
| 10,000 pages, JSON with `--no-save` | 209.63 s | 1.14 GiB |

The saved audits passed SQLite and JSON round-trip checks. The
`--no-save` run exported a complete 10,000-page report.

### Saved audit reads

Each request workload ran in a fresh process against the same saved
1,000-page audit. Download timing includes the request, response body
delivery, and checksum calculation.

| Workload | Request time | Peak RSS |
| --- | ---: | ---: |
| MCP, one rule-page request | 0.6 ms | 10.6 MiB |
| MCP, two concurrent rule-page requests | 0.7 ms | 10.9 MiB |
| Dashboard JSON download | 892 ms | 881 MiB |

## Reproduce the workloads

Run commands from the repository root. The default Rust smoke test checks
a 100-page crawl and validates the hard page limit without Python. The
fixture smoke also exercises the generated healthy and mixed sites,
oracle, and worker cleanup.

```sh
cargo test --locked --test crawl_benchmark
SONJOO_BENCH_FIXTURE_SMOKE=1 \
  cargo test --locked --test crawl_benchmark smoke -- --exact
```

The measured profiles require Linux or macOS and Python 3 with its standard
library. Select one of the four profiles per invocation. For `rendered`,
set `SONJOO_CHROMIUM` to an installed Chromium-compatible executable.

| Profile | Workloads |
| --- | --- |
| `baseline` | 100 healthy records with default politeness. At 1,000 records, healthy collection at concurrency 1, 3 and 20, healthy and mixed crawl and analysis at 10, resource-heavy collection at 10, and a CLI audit at 10. |
| `scale` | 10,000 records at concurrency 20. Mixed collection, healthy crawl and analysis, and a healthy CLI audit. |
| `rendered` | 100 and 1,000 records at concurrency 3. Chromium collection followed by analysis and export. |
| `recovery` | 10,000 healthy records at concurrency 10. Graceful checkpoint, resume in a fresh process, and uninterrupted control crawl. |

```sh
SONJOO_BENCH_PROFILE=baseline \
  cargo test --release --locked --test crawl_benchmark -- \
  --ignored --nocapture --test-threads=1
```

Use a clean checkout and keep other resource-intensive jobs idle for a
reference run. Cargo builds the release worker and CLI before measurement.
By default, the runner creates a unique output directory under
`target/crawl-benchmark/`. Set `SONJOO_BENCH_OUTPUT` to a new or empty
directory to choose the location.

Each run writes `results.json`, `summary.md`, and diagnostics under
`diagnostics/` when available. Start with `results.json` for full metrics
and the recorded Git revision, source digest, and environment. The
runner publishes intermediate results and records failure reasons.
Keep the JSON and diagnostics for failed, blocked, or inconclusive runs
as well. The manual **Crawl Benchmark Lab** workflow uses the same profile
selection and uploads the output even when execution fails.

### Forced-stop recovery check

The graceful profile requests a stop at 500 completed pages, verifies the
persisted journal and pending frontier, then resumes from that journal.
Use the separate public CLI check to verify durable recovery after a
forced stop.

```sh
cargo build --locked --release
python3 tests/fixtures/crawl_benchmark/verify_cli_recovery.py target/release/sonjoo
```

The check kills the CLI after at least 500 pages have committed to
SQLite, resumes by crawl ID, and validates the final journal and snapshot
against the 10,000-page fixture. In-flight requests can be retried if
their results had yet to commit.

## Measurement method

The driver starts an on-demand HTTP fixture on an ephemeral loopback port
and verifies readiness before launching workers. Each sample has an
isolated working directory and `SONJOO_HOME`. A fresh sample resets
application state. OS caches remain under normal operating-system
behavior. Fixture startup, calibration, and compilation are outside
the timed workload.

- **Crawl policy.** The 100-record default-policy case uses a 100 ms crawl
  delay, a 200 ms per-host delay, and per-host concurrency of 2. Local
  throughput cases use zero configured delays and per-host concurrency of
  at most 5. All cases retain robots enforcement and disable external link
  checks. The benchmark leaves sitemap discovery off. The mixed fixture
  verifies sitemap evidence and includes a redirect alias and three
  terminal failures in the record budget. Network requests also include
  retries, asset fetches, and rule probes.
- **Elapsed time.** Collection covers the production crawler and context
  construction. Phase workloads time rule analysis separately from
  snapshot writing and JSON export, reported together as storage. CLI
  end-to-end time covers process startup, collection, analysis, SQLite
  persistence, and JSON export. The separate CLI verification step checks
  the saved and exported reports after measurement. Checkpoint and resume
  times come from their respective collection workers.
- **Peak memory.** The runner uses the greater of the highest simultaneous
  process-group RSS sampled every 200 ms and the worker's `wait4` RSS
  high-water mark. The sampled group includes Chromium processes that
  remain in it. The reported figure is a lower-bound observation.
- **Disk usage.** Peak disk is the highest observed sum of logical file
  sizes in the worker's isolated workspace, sampled during the run and
  checked at process exit. It includes generated outputs, including
  SQLite and JSON for CLI audits. For recovery, peak memory and disk are
  the per-sample maxima across the checkpoint, resume, and control
  processes.
- **Additional metrics.** The JSON includes CPU time from `wait4` for the
  worker and descendants it reaps, with utilization normalized to one core.
  It records final workspace size per process and separates collection
  request counts from analysis probes where phase-level counts are
  available. Fixture and driver resources are recorded separately.

The fixture oracle derives expected URLs, terminal outcomes, canonical
targets, and link evidence from the scenario definitions. The driver
checks exact coverage, expected failures and exclusions, and duplicate
records. Analysis cases use the default rule selection and verify
representative seeded findings and coverage. Rendered cases verify
Chromium's DOM output and local asset requests. See
[independent rule validation](RULE_VALIDATION.md) for rule-specific contracts.

The runner checks Linux or macOS resource-sampling support, available disk
space, memory capacity, and browser availability where needed. It enforces
the following per-process budgets from `scenarios.json`.

| Page-record tier | Wall time (s) | RSS (MiB) | Disk (MiB) |
| ---: | ---: | ---: | ---: |
| 100 | 180 | 4,096 | 256 |
| 1,000 | 900 | 6,144 | 1,024 |
| 10,000 | 2,400 | 12,288 | 8,192 |

A case is `passed` when the warm-up and all measured samples pass their
checks, `failed` when a workload or resource check fails, or `blocked`
when preflight fails.
Calibration records per-request p95 latency, request rate and fixture
CPU use. The runner marks a case `inconclusive` when calibration fails or
when the workload approaches a CPU-saturated fixture's calibrated rate.

## Check for regressions

Collect both runs with the same toolchain, lockfile, fixture, and effective
settings on a controlled machine. The comparator checks compatibility,
case status, and correctness before a performance verdict.

```sh
python3 scripts/compare_crawl_benchmarks.py \
  --baseline path/to/reference/results.json \
  --candidate path/to/candidate/results.json \
  --case 1000-healthy-phases-local-throughput-10
```

Repeat `--case` to select multiple workloads. Optional `--thresholds`
accepts a JSON file mapping a metric to an approved relative tolerance,
such as `{"collectionSeconds": 0.20}`. The performance gate fails when
every candidate sample breaches the tolerance beyond the worst reference
sample. Use hosted workflow results as informational evidence.
