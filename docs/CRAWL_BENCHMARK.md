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

## Current measurements

The benchmark report records measured workloads, the environment, raw
samples, and reproduction commands. [Current benchmark results](benchmark-results/current.md)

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

### Phase 0 practical checks

The [verification driver](../tests/fixtures/crawl_benchmark/verify_phase_zero.py)
runs the production CLI against real HTTP responses from the indexed loopback
fixture. It verifies the exact URL set against the fixture, checks SQLite
integrity, and compares the directly exported JSON.GZ report with the result
read back from the saved audit. The gzip verification streams finding rows
and JSON events. The fixture and verifier keep an in-memory URL set for these
practical workload sizes.

Run each command with a fresh work directory.

```sh
cargo build --locked --release --bin sonjoo
python3 -m venv /tmp/sonjoo-verification
/tmp/sonjoo-verification/bin/python -m pip install ijson==3.4.0.post0
verify=tests/fixtures/crawl_benchmark/verify_phase_zero.py
python=/tmp/sonjoo-verification/bin/python
binary=target/release/sonjoo
"$python" "$verify" --binary "$binary" --pages 1000 --work /tmp/sonjoo-audit-1000
"$python" "$verify" --binary "$binary" --pages 10000 --work /tmp/sonjoo-audit-10000
"$python" "$verify" --binary "$binary" --pages 10001 --mode collection \
  --work /tmp/sonjoo-collection-10001
SONJOO_CHROMIUM=/usr/bin/chromium "$python" "$verify" --binary "$binary" --pages 5 \
  --mode render --work /tmp/sonjoo-render-5
SONJOO_CHROMIUM=/usr/bin/chromium "$python" "$verify" --binary "$binary" --pages 5 \
  --mode render --worker-budget-bytes 536870912 --work /tmp/sonjoo-render-reduced-budget
```

The complete 1,000- and 10,000-page cases run with rendering disabled by
explicit test configuration. The rendered case requires Chromium and verifies
the requested JavaScript captures, persistence, and report equality. The
10,001-page case verifies the capture budget and durable records. Each
`receipt.json` records the command, elapsed and CPU times, RSS, logical
workspace disk usage, throughput, and verification outcome. Unnamed temporary
files and kernel file-cache charges are outside the workspace size sample.
RSS can double-count shared pages. Use a delegated cgroup v2 with independent
Sonjoo and Chromium placement for the five-million-page acceptance run.
Successful practical checks cover the sampled workloads. Architectural and
empirical capacity gates are defined in the [Phase 0 roadmap](todo.md#phase-0--large-audit-architecture).

The Phase 0 implementation at `9ffc69e6b2887feef2c08932ccab2226b1a1ad8d`
ran on a shared Linux worker with Rust 1.100.1, Chromium 156, and a 16 GiB parent
cgroup v2. These are single runs during concurrent validation. The worker had
read access to cgroup metrics and no delegated subgroup for process isolation.

| Workload | Wall (s) | CPU (s) | Peak tree RSS (MiB) | Peak workspace (MiB) | Pages/s |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,000-page static audit | 45.85 | 33.74 | 92.03 | 337.45 | 21.81 |
| 10,000-page static audit | 713.24 | 497.76 | 441.01 | 3,373.01 | 14.02 |
| 10,001-page static collection | 43.14 | 16.40 | 52.60 | 70.13 | 231.81 |
| 5-page Chromium audit | 16.36 | 5.66 | 1,358.55 | 0.31 | 0.31 |
| 5-page Chromium audit with a 512 MiB reservation ceiling | 7.43 | 4.68 | 773.79 | 0.23 | 0.67 |

Tree RSS includes Chromium in both rendered trials. Throughput divides the
verified page population by the end-to-end command time. The 10,000-page
forced-stop check recovered 519 committed captures and 1,984 pending URLs.
The resumed crawl completed all 10,000 pages without repeating a GET for any
committed URL.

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
  remain in it. This estimate can miss brief peaks and count shared pages
  more than once.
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
