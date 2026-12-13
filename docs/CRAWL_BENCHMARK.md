# Sonjoo crawl benchmark

Sonjoo's benchmark suite measures the production crawler, rule analysis,
reporting, and journal recovery against deterministic websites served on
loopback. The results describe these workloads on the recorded machine.

The engine accepts explicit positive page budgets. The size of each fixture
limits the benchmark workload. Set `crawler.max_pages` for the scale CLI audit
and `crawler.memory_budget_bytes` for the reservation ceiling (512 MiB to 2 GiB).

## Current measurements

The benchmark report records measured workloads, the environment, raw
samples, and reproduction commands. [Current benchmark results](benchmark-results/current.md)

## Reproduce the workloads

Run commands from the repository root. The default Rust smoke test checks
a 100-page crawl and checks explicit page budgets without Python. The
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
RSS can double-count shared pages. For the five-million-page validation
on Linux, place Sonjoo and all its helpers in a dedicated cgroup v2. Keep
the external browser and its children, fixture server and verifier outside
that group. Verify process placement throughout the run. Count all rendering
buffers and evidence held by Sonjoo, regardless of the browser engine. If
isolation is unavailable, leave the memory bound unverified.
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

## Parser and native memory

The 256 MiB infrastructure allowance covers planned runtime overhead, including
SQLite connections, codec state, stacks and bindings. It is shared across the
process. Individual reservations add to it. The Lean suite in `proofs/`
checks the ledger operations. Estimation errors, allocator retention, kernel
charges and overlapping library calls require independent measurement.

### Component checks

These Linux measurements used the locked debug build and a fresh process per
case. Repeat each HTML fragment as many whole times as fit in 1 MiB. Construct
`Context::from_html` at `https://example.test/`, retaining the input and context
while counting nodes and links. Compare the estimate from `resource::html_cost`
with peak process RSS from `wait4`. RSS includes the executable and process
startup, with a launcher floor of about 8 MiB.

| Repeated fragment | Estimated bytes | Peak RSS (KiB) |
| --- | ---: | ---: |
| `hello world` followed by a space | 8,392,672 | 9,236 |
| `<br>` | 142,610,432 | 40,840 |
| `<a href='p'>z</a>` | 80,743,216 | 36,068 |
| `div` with 80 boolean attributes | 45,179,408 | 18,864 |
| `div` with 80 attributes set to `'x'` | 26,805,016 | 13,460 |

The last two cases join `a0` through `a79` with single spaces and close each
element. The estimate charges eight times the byte length, 512 bytes per
opening angle bracket, 128 bytes per apparent attribute, one base URL per
apparent anchor or image reference, and 4 KiB overhead. This linear scan
can miscount quoted delimiters, script content, malformed HTML and parser
repairs. It cannot bound the number of copies made by arbitrary selectors
or nested text extraction. Extended extraction also limits input to 2 MiB,
16 rules, 25,000 nodes and depth 128. XPath uses a separate Rust tree.

SQLite connections use file-backed temporary storage, disabled database
mapping and helper threads, and enabled cache spilling. Main and temp cache
targets are 1,024 and 512 KiB per connection. Sitemap roots use 512 KiB.
Each response memo adjusts its main cache to 64, 256 or 1,024 pages of 4 KiB.
Apply the policy before creating temp tables. Changing temp storage later
can discard them. Cache targets leave statement memory, sort buffers,
large rows, JSON operations, WAL and OS file cache outside the estimate.

To sample SQLite, open a private file with the same policy. In one transaction
insert descending integer keys and 240 identical ASCII bytes per value into
`items(k INTEGER, v TEXT)`. Build an index on `(v,k)` and check the row count.
SQLite's process high-water counter reached 2,357,776, 2,464,712 and 2,931,400
bytes at 10,000, 100,000 and 500,000 rows. The live counter was 1,215,040
bytes in each case. This measures a single connection and one sort pattern.

QuickJS search and extraction each use a 64 MiB heap limit and 1 MiB stack
limit. Reserve one slot per enabled regex path for the audit runner, up to
130 MiB together, irrespective of the number of patterns. Testing `/^x+$/`
on 1 and 4 MiB ASCII subjects gave `memory_usage().malloc_size` of 1,155,400
and 4,301,128 bytes. Rust conversions and standalone configuration validation
lie outside those audit reservations.

Zstandard bulk level 1 compression and round-trip decoding of bytes cycling
from 0 to 250 at 256 KiB and 4 MiB reported 582,688 and 95,984 bytes for
the compressor and decoder contexts respectively (`sizeof` at both sizes).
Input, output and streaming scratch buffers are additional. Finding frames
limit decoded blocks and the streaming window to 256 KiB. HTML staging
reserves by row. The concurrent checks below include gzip and SQLite.
They cannot isolate TLS and ring scratch, Rust regex caches, Brotli state,
runtime stacks or allocator fragmentation. None of these samples establishes
a worst-case executable memory bound.

### Integration checks

Run these checks from the repository root with the locked dependencies.

```sh
cargo test --locked --lib resource::tests -- --test-threads=1
cargo test --locked --lib crawl_store::out_of_core_tests
cargo test --locked --test rule_validation -- --test-threads=1
```

At the 512 MiB minimum, 510,000 repetitions of `<br>` in stored rendered
HTML request 277,444,096 additional bytes. The CLI rejects this tree before
parsing, with exit code 2 and a `resource-exhausted` JSON error. No browser
process is needed for this check.

Three serial HTTPS fixture tests (HSTS and CSP, resumed HTTPS robots, and
test CA origin and leaf verification) reached 150,988 KiB peak child RSS
on Linux. The figure includes the test server, HTTP transport, TLS and rule
processing. It cannot isolate ring's native scratch memory.

On a 64-page stored crawl with a 512 MiB ceiling, compare the parsed JSON
from `sonjoo analyze --latest --no-save --json` against revision `325b170`.
The ordered reports matched across 25,536 results after normalizing the
report timestamp and the 64 random test URL suffixes for the 404 check.
Both runs returned status 1 because incomplete observations made the score
provisional. This comparison checks parity on identical recorded evidence.

## Concurrent memory pressure

Run the regression in its own Rust test process so all concurrent readers
and crawls share the production process counter. Use the normal Rust CI
target selection or run it directly.

```sh
cargo test --locked --test memory_pressure -- --test-threads=1
```

The loopback fixture runs with a 512 MiB crawl budget, up to 20 workers
and five requests per host. A journal commits the entry page and discovers
16 children. Ten threads then compete to restore one captured page each.
The fixture combines 4,000 raw `<br>` elements with stored rendered markup.
It exercises admission without launching a browser.

| Tags per capture | Admitted readers | Rejected readers | Process budget remaining | Expected result |
| ---: | ---: | ---: | ---: | --- |
| 490,000 | 7 | 3 | 12.47 MiB | Reject a new 42 MiB worker on each of three attempts |
| 478,000 | 7 | 3 | 56.04 MiB | Resume with capacity for one worker and the parser |

The test holds each admitted capture on its owning thread through the
journal attempt. Only the reservation estimate approaches 2 GiB. Most of
the rendered markup remains text in this phase. Check that the committed
entry receives no further requests and each pending URL receives one.
After releasing the captures, run a reference audit and two parallel
audits. Start two saves and two JSON.GZ downloads of the reference audit
at the same barrier. Verify all 34 page and rule pairs in each download,
including the missing title on `/page/1`, and compare both reference
downloads to the original. The test decodes these small reports in memory
to check the production streaming output.

Measure the compiled test executable in a fresh directory, excluding Cargo
and compilation. For each run, set `TMPDIR`, `SQLITE_TMPDIR` and `SONJOO_HOME`
to private paths there. Use `observed_process` in the fixture runner with a
180 s timeout, a 2,048 MiB RSS threshold and a 1,024 MiB disk threshold.
Each run counts 68 completed page observations across the resumed crawl
and three audits. Wall time also includes contention, persistence and export.

| Trial | Wall (s) | CPU (s) | Peak RSS (MiB) | Sampled disk (MiB) | Pages/s |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 12.01 | 21.40 | 84.51 | 0.52 | 5.66 |
| 2 | 12.77 | 23.01 | 83.07 | 0.52 | 5.33 |
| 3 | 11.24 | 19.87 | 82.71 | 0.52 | 6.05 |

These are Linux debug builds with Rust 1.100.1, four CPU cores and a shared
16 GiB cgroup v2. The worker lacked permission to create a dedicated cgroup.
RSS includes the loopback server and test assertions. Disk samples miss
unnamed temporary files. The thresholds detect excursions after sampling.
They do not impose an OS memory limit.

A separate CLI check used one stored two-page crawl. The first page had a
title and H1 followed by 500,000 `<br>` elements. The second had only an H1.
Run `sonjoo analyze <id> --save --json` with external checks disabled and
only `core-title-present` and `core-h1-present` enabled. At 512 MiB the CLI
returned `resource-exhausted` before creating a database. Two simultaneous
processes at 768 and 1,024 MiB then saved to the same database. Both
returned exit code 1 for provisional scoring and produced the same four
results. The reports matched after removing the timestamp. The original
snapshot hash was unchanged. SQLite integrity and foreign key checks passed
with exactly two saved audits. These processes have separate reservation
counters. Only the Rust test above exercises the shared process ceiling.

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
  high-water mark. This process-tree metric can include external browser
  processes, miss brief peaks and count shared pages more than once.
  Use it for benchmark safety only. It cannot verify Sonjoo's 2 GiB limit.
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
the following fixture safety limits from `scenarios.json`.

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
