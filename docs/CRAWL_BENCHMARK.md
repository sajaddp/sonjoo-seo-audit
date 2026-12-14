# Sonjoo crawl benchmark

Sonjoo's benchmark suite measures the production crawler, rule analysis,
reporting, and journal recovery against deterministic websites served on
loopback. The results describe these workloads on the recorded machine.

The engine accepts explicit positive page budgets. Set
`SONJOO_BENCH_SCALE_PAGES` to override the `scale` profile's default of
10,000 pages across all three workloads. The mixed fixture needs at least
eight pages. The verification scripts take `--pages` directly. Larger
counts retain the same time, disk and memory safeguards. The fixture and
verifier also need memory for their inventories. The CLI defaults to
Automatic. For the 2 GiB reference checks, run
`export SONJOO_PROCESS_MEMORY_BYTES=2147483648` before starting Sonjoo.
This sets a shared reservation ceiling within each process. Keep independent
cgroup isolation for the combined peak. Set `crawler.memory_budget_bytes`
for a smaller per-run maximum (minimum 512 MiB). Unset the environment
variable to test Automatic above the reference budget.
Record the requested policy, effective budget and measured peak separately.
A run with more memory cannot establish capacity at 2 GiB.

## Current measurements

The benchmark report records measured workloads, the environment, raw
samples, and reproduction commands. [Current benchmark results](benchmark-results/current.md)

### Automatic and Custom validation

On 2026-12-14 an independent reviewer exercised the Linux dashboard, API,
memory sampler and shared admission policy. The initial build at `2edd8e1`
accepted `2.4999999999999999` GiB after conversion to binary64. The reviewer
retested the fix at `d5ed702c15134270a2b66c0fc33915f687d3a8d0`. Chromium
blocked submission of this value, `24999999999999999e-16` and
`0.024999999999999999e2`. Flat and nested API requests returned HTTP 400.
The minimum, its exponent equivalents and 4.125 GiB produced the expected
2,684,354,560 and 4,429,185,024 bytes. Automatic omitted the run limit.

#### Reproduce the comparison

Use Linux, Python 3 with `ijson==3.4.0.post0` and the stock loopback
fixture. The verifier reads one small capture once, then starts fresh CLI
processes with separate homes. The two Custom settings use the byte values
produced by the dashboard. The independent dashboard checks cover the
conversion into those settings. Run from the repository root.

```sh
unset SONJOO_PROCESS_MEMORY_BYTES
cargo build --locked --bin sonjoo
binary="${CARGO_TARGET_DIR:-target}/debug/sonjoo"
fixtures=tests/fixtures/crawl_benchmark
work="$(mktemp -d)"
python3 "$fixtures/verify_phase_zero.py" --binary "$binary" --pages 64 \
  --mode collection --work "$work/source"
python3 "$fixtures/verify_memory_modes.py" --binary "$binary" \
  --snapshot "$work"/source/.sonjoo/crawls/*.json --work "$work/modes"
cargo test --locked --lib -- dashboard_memory_is_a_checked_per_run_maximum resource:: --test-threads=1
cargo test --locked --test memory_pressure -- --test-threads=1
./proofs/verify.sh
```

Check `modes/receipt.json` for the capture hash and per-mode metrics.
The verifier checks SQLite integrity, foreign keys, the stored maximum,
64 distinct fixture URLs, one result per rule and URL, the seeded title
failure and every field of the direct analysis against the corresponding
saved JSON.GZ projection. It separately compares the complete saved envelopes,
including the inventory, link records, evidence and scores. Object keys are
sorted. Array order is preserved. Only audit IDs, audit start and completion
times, report timestamps and random 16-digit hexadecimal suffixes of
`technical-404-page` probe URLs are excluded from cross-run comparisons.

#### Results and limits

Both 64-page captures passed all six configurations. Each produced 25,536
findings across 399 rules, 254 link records and score 96.63869382022472.
The older capture also matched the direct analysis at `48ae4e1` across all
six runs. Each capture has its own origin and timing data. Compare hashes
only within a capture.

| Input SHA-256 | Normalized saved report SHA-256 |
| --- | --- |
| `71668d109ece43390284e5041c1ccaadb632b60a93f4ee3cfdc29aa6180f7ab8` | `1d515ffec0a04c4bd3403c71a4e824e5d017dcc8b4be760d3a4556ea5a306799` |
| `7761830c6d4b7c9018f32f5de313eba3a4551c4069964373978adb27061f218b` | `f9564613be3543486f716d0796038a18baafa3a62158206d04cb418904dbc8ed` |

The first capture ran with Rust 1.100.1, a debug CLI and four shared
CPUs in a 16 GiB Linux cgroup. Wall time, CPU time and Linux `wait4`
maximum RSS cover analysis and saving. Final disk includes input, outputs
and SQLite after export. Other jobs overlapped. These are observations
for correctness checks, unsuitable for ranking performance.

| Per-run choice | Process ceiling | Wall s | CPU s | Pages/s | Max RSS MiB | Disk MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Automatic | Automatic | 24.14 | 21.45 | 2.65 | 87.77 | 30.40 |
| Automatic | 2 GiB | 24.67 | 23.52 | 2.59 | 114.78 | 30.40 |
| Automatic | 512 MiB | 23.74 | 18.48 | 2.70 | 122.82 | 30.40 |
| 2.5 GiB | Automatic | 17.49 | 15.75 | 3.66 | 125.05 | 30.40 |
| 4.25 GiB | Automatic | 19.01 | 17.60 | 3.37 | 125.25 | 30.40 |
| 4.25 GiB | 512 MiB | 16.29 | 16.04 | 3.93 | 125.59 | 30.40 |

The reviewer independently replayed five pages under five configurations.
All 1,995 ordered findings and the provisional score of 79 matched.
Separate live Chromium 156 checks with `verify_phase_zero.py` and
`--mode render --pages 5` used Automatic and `--worker-budget-bytes 2684354560`.
They verified 85 JS findings per run and exact equality of each
direct and saved logical result. Live captures differ between runs.

The reviewer also held an oversized reservation with a saved-page reader.
To exercise this case, load an HTML comment containing
`floor((process_limit - 256 MiB - 0.5 MiB) / 520)` repeated `<` characters
through `crawl_store::load_value`. Keep it live while starting two stored
five-page analyses with title and H1 checks, one Automatic and one at
2.5 GiB. At shared limits of 512 MiB, 2 GiB and 4 GiB both jobs reported
`resource-exhausted` at the finding spool. After dropping the reader,
both audits completed alongside two concurrent saved-report readers.
All four results matched the baseline categories. At 4 GiB the reported
effective budgets were 4 GiB and 2.5 GiB. Peak RSS was 69,780 KiB. The
parser estimate deliberately charges possible markup inside comments.

A separate sampler harness redirected Linux statistics paths to fixtures.
768 MiB and 8 GiB available yielded targets of 640 MiB and 7 GiB.
A drop to 1 GiB available stopped new admissions while 6,010,437,632 bytes
remained reserved. The 896 MiB target became effective after drain and work
resumed. These readings were simulated. The replay matrix used the
production CLI.

#### Automatic on a 2 GiB Linux VM

**Task 26 passed on 2026-12-14** at `20d45ab4f2ec2cee7bc13a93624f6e20b4bedb81`.
The locked debug CLI (Rust 1.100.1, SHA-256
`4f5edc6faa3169f4d97751973d9edb92754a0c6249220fe1a280480dabb733c7`)
was built at 6 GiB and tested after rebooting Lima/VZ with 2 GiB guest
RAM, four arm64 vCPUs on Apple M4, 20 GiB disk and no swap. Debian 13.8
(`6.12.121+deb13-cloud-arm64`) reported 2,024,108 KiB MemTotal and initially
1,787,332 KiB MemAvailable. The session and its ancestors had no finite
memory limits. Automatic omitted the process, run and worker overrides.

| Automatic workload | Available MiB before / minimum / after | Peak RSS MiB | CPU s | Wall s | Disk MiB | Pages/s | Exit |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Collect 64 | 1722 / 1723 / 1724 | 37.75 | 0.088 | 0.128 | 0.481 | 498.55 | 0 |
| Analyze and save 64 | 1722 / 1670 / 1699 | 82.95 | 5.634 | 5.678 | 30.403 | 11.27 | 0 |
| Live audit 64 | 1707 / 1676 / 1709 | 87.70 | 7.018 | 7.139 | 18.282 | 8.96 | 0 |
| Analyze under pressure | 898 / 860 / 880 | 82.97 | 5.611 | 5.645 | 30.402 | 11.34 | 0 |
| Refused analysis | 553 / 549 / 549 | 28.82 | 0.026 | 0.042 | 0.180 | 0.00 | 2 |
| Retry after release | 1749 / 1684 / 1710 | 82.93 | 5.622 | 5.674 | 30.402 | 11.28 | 0 |
| Traced crawl, 21 committed | 1764 / 544 / 544 | 36.61 | 0.103 | 1.372 | 0.133 | 15.30 | 2 |
| Resume, 43 new | 1688 / 1688 / 1700 | 37.42 | 0.131 | 0.171 | 0.481 | 251.36 | 0 |

MemAvailable samples bracket each CLI process. The minimum covers samples
during execution. CPU and RSS use Linux `wait4`. Disk is final logical
workspace size, including the saved export for replays. The separate
`--mode audit` run matched all direct and saved JSON.GZ result events.

The comparison above used capture SHA-256
`42a264d8c2ed99459ba9947b5072711954abc1696ab1f7e24bcc27ca639c27c6`.
Both six-mode passes, the pressured replay and the retry matched normalized
SHA-256 `f56446dfcbdc906403e7f504dda3812c081e3c02c7fe2f06e8018ab83af16a38`.
All 64 expected URLs, 399 rules, 25,536 unique findings, 254 links and
score 96.63869382022472 agreed. Direct projections, SQLite integrity and
foreign keys passed.

A separate process held touched memory in 8 MiB increments. At 553 MiB
available, analysis returned `resource-exhausted` before creating a database.
Releasing the memory and retrying in the same home succeeded. In a paced
fixture crawl, pressure began after six commits. `strace` showed Sonjoo
reading MemAvailable from `/proc/meminfo` as it fell from 1,804,832 to
557,212 KiB. HTML admission stopped with a zero target. After release,
`crawl --resume` preserved all 21 committed payload hashes with zero repeat
GETs for those URLs and completed 64/64. The guest OOM kill counter stayed
at zero. RSS cannot establish the reservation invariant. See the separate
[Task 27 measurements](#task-27-isolated-cgroup-validation).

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
| `scale` | 10,000 records by default at concurrency 20. Mixed collection, healthy crawl and analysis, and a healthy CLI audit. |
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
python3 tests/fixtures/crawl_benchmark/verify_cli_recovery.py target/release/sonjoo --no-render
```

The check kills the CLI after at least 500 pages have committed to
SQLite, resumes by crawl ID, and validates the final journal and snapshot
against the 10,000-page HTTP fixture. It checks SQLite integrity, compares
SHA-256 hashes of each committed page payload before and after restart and
rejects repeated GETs for committed URLs. In-flight requests can be retried
if their results had yet to commit.

### Saved audit recovery

Repeat an interrupted `audit URL --crawl --save` with the same Sonjoo home,
options, configuration and caller. The CLI reports a resumed checkpoint.
Use `--refresh` to force a fresh capture. It bypasses earlier checkpoints.
Unsaved runs use temporary storage. A separate scheduled occurrence has
its own identity and cannot inherit an earlier occurrence's observations.

The private `audits.db.audit-work` directory beside the database holds
sensitive captured content. Protect it like the report store. An active
job holds a file lock. A crash or failed save can leave the journal and
frames there for recovery. The journal stores a request digest, frontier,
retries, records and frame positions. Recovery discards an uncommitted
tail and rebuilds indexes before running live analysis. A changed robots
policy stops the restart. Rules may repeat auxiliary network probes.
After the report and its unique receipt commit, Sonjoo removes the work
files. A failed subsequent export can be retried with `sonjoo report`.

Use the Python dependencies in the next section. Run both checks from
the repository root with a release build.

```sh
binary=target/release/sonjoo
check=tests/fixtures/crawl_benchmark/verify_audit_recovery.py
python3 "$check" "$binary" --pages 128
SONJOO_CHROMIUM=/usr/bin/chromium python3 "$check" "$binary" --pages 5 --render
```

These checks force a process kill and append an uncommitted frame tail.
They inspect committed URLs and pending work, count document requests
separately from rule probes, check the SQLite receipt and compare the
complete direct and saved JSON.GZ event streams. The rendered check
also compares all JS findings and evidence, coverage, scores and Link
Score with an uninterrupted audit of the same origin. It serves an icon
so a new browser session cannot introduce a spurious missing icon.
Independent network timings and browser resource observations can vary.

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
"$python" "$verify" --binary "$binary" --pages 10001 --work /tmp/sonjoo-audit-10001
SONJOO_CHROMIUM=/usr/bin/chromium "$python" "$verify" --binary "$binary" --pages 5 \
  --mode render --work /tmp/sonjoo-render-5
SONJOO_CHROMIUM=/usr/bin/chromium "$python" "$verify" --binary "$binary" --pages 5 \
  --mode render --worker-budget-bytes 536870912 --work /tmp/sonjoo-render-reduced-budget
```

Use explicit HTTP-only configuration for the static runs. The rendered case
checks JavaScript captures, persistence and report equality. Each
`receipt.json` records the command, elapsed and CPU times, RSS, logical
workspace disk usage, throughput and verification outcome. Unnamed temporary
files and kernel file-cache charges are outside the workspace size sample.
The verifier runs separately from the measured command.

Successful practical checks cover the sampled workloads. The [Phase 0 roadmap](todo.md#phase-0--large-audit-architecture)
defines the architectural acceptance criteria.

### Practical validation results

#### Reference checks after the seven corrections

Revision `88ca777a45f4fdf2bb7b94c2fa8bef6101edf7b7` used the release CLI
on the shared Linux worker with Rust 1.100.1, Chromium 156 and a 16 GiB
parent cgroup. The CLI SHA-256 was
`d1eda51510ff11c0af13112c7a8ed844f50fcdbce8e80e5fb8b604c2cb60f297`.
Run the [practical checks](#phase-0-practical-checks) with the 2 GiB reference
budget for 1,000 and 10,001 HTTP pages. Use 512 MiB for the five rendered
pages. The larger HTTP run covers both approximately 10,000 pages and the
threshold crossing.

| Workload | Wall (s) | CPU (s) | Sonjoo PID HWM (MiB) | Workspace peak (MiB) | Pages/s | Findings |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 HTTP | 77.04 | 58.51 | 69.26 | 345.08 | 12.98 | 399,000 |
| 10,001 HTTP | 600.21 | 520.06 | 67.39 | 3413.87 | 16.66 | 3,990,399 |
| 5 rendered, JS rules | 14.59 | 10.74 | 31.60 | 0.27 | 0.34 | 85 |

All three receipts recorded complete URL coverage, SQLite checks and
equality of ordered findings and the full direct and saved JSON.GZ event
streams. CPU time can include reaped child processes. The HWM column
samples only the Sonjoo PID. These are individual observations under
variable concurrent load. The workspace sample excludes unnamed files.
No dedicated cgroup was available. These results apply only to the
measured workloads and do not establish a hard memory guarantee.

#### Earlier practical checks

The release CLI built from `4ad1437a078d9ee939b4e242206a1e852f08c915`
ran on a shared Linux worker with Rust 1.100.1, Chromium 156 and a
16 GiB parent cgroup. The verifier at `06c4fda` checks all JSON events
inside the saved result and all ordered finding rows, including evidence.
The times cover the audit command including persistence and direct export.
The verifier's additional export and equality checks run afterwards.
These single observations include other concurrent workloads. The worker
had no delegated cgroup for isolation.

| Workload | Wall (s) | CPU (s) | Sonjoo PID HWM (MiB) | Workspace peak (MiB) | Pages/s | Finding rows |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 HTTP pages | 213.18 | 130.28 | 70.52 | 330.75 | 4.69 | 399,000 |
| 10,001 HTTP pages | 956.66 | 791.21 | 66.07 | 3,396.30 | 10.45 | 3,990,399 |
| 5 rendered pages, JS rules | 24.97 | 10.25 | 47.84 | 0.26 | 0.20 | 85 |
| 5 rendered pages, JS rules, 512 MiB | 25.26 | 10.98 | 32.80 | 0.26 | 0.20 | 85 |

The 10,001-page audit exercises the approximate 10,000-page workload
and crosses the page threshold. The exact 10,000-page run here was a
recovery check. A preliminary 10,001-page run on `dbc3b60` during compilation
hit the 1,500-second watchdog and produced no verified report. All table
entries use the same watchdog. Avoid inferring scaling ratios from concurrent
runs with different CPU contention.

The forced-stop check recovered 501 committed captures and 1,882 queued
URLs. All committed page hashes matched and no committed URL was fetched
again. A separate 100-page audit with a 1 MiB per-file OS limit failed
during storage with exit code 2. SQLite integrity passed. No saved audit,
finding, archive chunk or published report survived the failed transaction.

For SEO validation, run the complete local suite with a fresh evidence
directory and the configured browser.

```sh
export SONJOO_CHROMIUM=/usr/bin/chromium
export SONJOO_VALIDATION_OUTPUT="$(mktemp -d)"
cargo test --locked --test rule_validation -- --include-ignored --test-threads=1
python3 scripts/verify_rule_validation.py --input "$SONJOO_VALIDATION_OUTPUT" --require-complete
cargo test --locked --test browser_live -- --ignored --test-threads=1
cargo test --locked --lib browser::tests -- --ignored --test-threads=1
```

All 399 built-in rules passed the 2,520 labeled cases at `06c4fda`,
including 144 browser cases. For the 64-page recorded crawl, run
`sonjoo analyze --latest --no-save --json --fail-under 0` with the same
snapshot and external links disabled. Compared with `48ae4e1`, all 25,536
ordered findings, evidence, scores, coverage and gate fields matched.
The comparison ignored only the root timestamp and the random 16-digit
hex suffix of each missing-page test URL. Fixture results do not estimate
accuracy across the public web.

### Quality and recovery recheck

The production sources, rule fixtures and verifier at `85626bf` matched
`06c4fda`. The 2,520-case result above comes from that earlier run.
Replaying the 64 recorded pages with the same release CLI and a 512 MiB
budget again matched the baseline on all 25,536 rows. Reopening the four
saved audits confirmed the recorded page and finding counts, completed
status, SQLite quick checks and foreign keys. These checks reused the
existing large reports.

With `verify_cli_recovery.py "$binary" --pages 10002 --no-render`, the
interrupted crawl had 505 committed URLs and 1,775 queued. It resumed to
10,002 pages with identical hashes for the committed observations and zero
repeat GETs for them. The 1 MiB file limit, browser exhaustion and concurrent
memory pressure checks reproduced the recovery outcomes described here.

#### Reservation and crawler review

The debug CLI at `bd17076` replayed the same 64 pages at 512 MiB. All
25,536 rows and report fields matched `48ae4e1` after the two exclusions
above. The five-page rendered JS fixture at 512 MiB verified 85 rows,
SQLite integrity and equality of the direct and saved JSON.GZ contents.
These checks ran on a shared worker without a dedicated memory controller.

The HTTP-only recovery command above with 10,002 pages stopped after
504 committed URLs with 1,809 queued. Resumption preserved each committed
hash and repeated zero GETs for those URLs. The renderer cancellation and
panic tests separately checked that the interrupted page remains pending.
The external-link summary test compared the indexed and owned outputs for
1,001 broken targets, including the complete count and the ordered 500
examples. These are regression checks on the Rust implementation.

#### CPU contention

The extraction limits are 50 ms per rule and 150 ms per page, including
time waiting for CPU. The engine compiles the JavaScript extraction
function once per runtime. Each call receives the current subject and
uses the earlier of the rule and page deadlines. An expired evaluation
returns `failed` with an empty value list. It contributes no partial
values or output charge. Treat `missing` as evidence only after a
completed evaluation. Recheck failed measurements with CPU available.

The rendering deadline starts before the CDP connection. For timed-out
captures, `renderDiagnostics.timeoutPhase` identifies the stage reached
(`connection`, `context`, `setup`, `navigation`, `readiness`, `settling`
or `collection`). A timeout before the selector check provides no evidence
about the selector. The 1,500 ms missing-selector test requires the
readiness phase, the selector diagnostic, one blocked image and no
rendered HTML or CWV. An earlier timeout still fails that test.

**Reproduction on Linux.** Run the strict checks serially with an installed
browser and no competing build. Use a separate stress run to distinguish
a missed deadline from incorrect extracted values. Set `SONJOO_CHROMIUM`
to the executable. Pick CPUs allowed by the host. This Bash example
starts three competitors on CPU 0. Repeat with zero and six competitors
and retain both exit codes for every run.

```bash
cargo test --locked --lib --test browser_live --no-run
(
  jobs_to_stop=()
  trap 'for pid in "${jobs_to_stop[@]}"; do kill "$pid" 2>/dev/null || true; done; wait' EXIT
  for ((i=0; i<3; i++)); do
    taskset -c 0 sh -c 'while :; do :; done' &
    jobs_to_stop+=("$!")
  done
  extract=0
  render=0
  taskset -c 0 cargo test --locked --lib \
    custom::extraction::tests::prepared_extraction_rules_cover_ten_thousand_pages \
    -- --exact --test-threads=1 || extract=$?
  taskset -c 0 cargo test --locked --test browser_live \
    configured_rendering_blocks_resources_and_checks_readiness \
    -- --exact --ignored --test-threads=1 || render=$?
  printf 'extraction=%d render=%d\n' "$extract" "$render"
  exit "$((extract != 0 || render != 0))"
)
```

**Observed limits.** On a shared Linux worker with a four-CPU quota,
Rust 1.100.1 debug tests and Chromium 156, the same-CPU stress runs at
`67c9a22` failed both checks with three and six competitors. Timed traces
showed the browser could still be attaching the page at expiry. With
six competitors only 140 ms of the 1,500 ms remained at attachment
in one run. A regex evaluation took 80.6 ms of elapsed time.

The following probes ran the updated test executables directly while
other regression tests ran on the worker. CPU affinity applies to the
test and its children. The extraction column shows the first failed
rule in the 10,000-page check. The render column shows where the
missing-selector check stopped. Different runs can expire at different
stages. Even with zero extra loops the shared worker can be busy.

| Test CPUs | Busy-loop CPUs | Loops | Extraction | Render |
| --- | --- | ---: | --- | --- |
| 0 | — | 0 | Failed CSS | Failed setup |
| 0 | 0 | 3 | Failed XPath | Failed setup |
| 0 | 0 | 6 | Failed XPath | Failed connection |
| 0–1 | 2–3 | 3 | Passed | Passed |
| 0–1 | 2–3 | 6 | Passed | Failed navigation |
| 0–2 | 3 | 3 | Failed regex | Failed setup |
| 0–2 | 3 | 6 | Failed regex | Passed |

For an end-to-end check, replay the 64 recorded pages with
`analyze --latest --no-save --categories js --json --fail-under 0`.
Use three original-source extractions for the same heading, CSS
`main h1`, XPath `//h1` and regex `<h1>([^<]+)</h1>` group 1.
Check the full URL set and compare each value against the fixture HTML.
On the original pages, all 192 values matched with zero or six competitors
on CPU 0. Adding 220 list items inside each main element also gave 192
matches with zero, three and six competitors.

In a heavier variant, insert 1,200 copies of `<li data-color="blue">Item</li>`
inside a list before `</main>` on every fourth original page starting
with the first. All 192 values matched without competing loops. With
six loops sharing CPU 0, 181 matched exactly and 11 expired (nine XPath,
one CSS and one regex). All 11 were explicit failures with empty values.
On eight pages regex still matched after XPath expired. The final page
had all three matches. Moving the six loops to CPUs 2–3 with Sonjoo on
0–1 gave 192 matches. With the loops on CPU 3 and Sonjoo on 0–2, 191
matched and one XPath expired. These single observations cannot establish
a minimum CPU count. Keep the strict checks and report overload failures
separately. No retry or timeout extension is used.

### Isolated Linux measurements

Use a unified cgroup v2 hierarchy with the memory controller delegated to
an ordinary user. The [measurement wrapper](../tests/fixtures/crawl_benchmark/measure_phase_zero.py)
expects a dedicated service with `Delegate=memory` and
`DelegateSubgroup=observer`. The service must allow moving processes
between its own children. Use a kernel exposing memory and swap peaks.
Build the locked release CLI and prepare the verification environment as
above. From the repository root inside that subgroup, use Bash with
`python` pointing to the absolute path of the virtual environment's
interpreter. For the original run, a systemd service delegated memory,
CPU and I/O to its unprivileged user. Only the memory controller was
enabled for the new leaves. Task 27 delegated memory alone and set
the reference process ceiling as shown below.

```bash
work=$(mktemp -d "$HOME/phase-zero.XXXXXXXX")
mkdir "$work/tmp"
export TMPDIR="$work/tmp" SQLITE_TMPDIR="$work/tmp"
export SONJOO_CHROMIUM=/usr/bin/chromium
export SONJOO_PROCESS_MEMORY_BYTES=2147483648
unset SONJOO_CHROMIUM_NO_SANDBOX
measure_phase_zero() {
  "$python" "$PWD/tests/fixtures/crawl_benchmark/measure_phase_zero.py" \
    --binary "$PWD/target/release/sonjoo" --work "$work/$1" --pages "$2" "${@:3}"
}
measure_phase_zero render 5 --render
measure_phase_zero render-512 5 --render --worker-budget-bytes 536870912
measure_phase_zero static-1000 1000
measure_phase_zero static-10001 10001
```

The wrapper calls the same verifier. Each invocation creates two fresh
sibling leaves alongside the observer. Bash launchers move their own PID
before `exec`, check both `/proc/self/cgroup` and `cgroup.procs`, log starts
and forward the original arguments and descriptors. The CLI, its helpers,
CDP buffers and proxy remain together across `audit` and `report`.
Chromium starts in the browser leaf and its children inherit membership.
The verifier, its fixture threads and the sampler stay in the observer.
No browser RSS is subtracted. Placement relies on startup checks,
inheritance and repeated observations, without tracing every fork.

Inspect `limits.json`, `starts`, `samples.jsonl`, `cgroup.json` and
`run/receipt.json` together. Require successful commands, verified outputs,
valid placement, a positive kernel peak at most 2,147,483,648 bytes,
zero swap peak and no OOM. Review any `memory.events` max increments for
reclaim pressure. The group remains in place through verification.

#### Interpreting pressure at the limit

The Linux sampler in `src/resource.rs` estimates headroom at most once
per 250 ms per sampler. For each visible finite limit (the lesser of
`memory.max` and `memory.high`), it subtracts the current charge after
discounting inactive file pages, using saturating arithmetic. It takes
the minimum across ancestors and host availability. Admission keeps a
128 MiB margin and applies the configured and process limits. Outstanding
leases drain before a lower target takes full effect. The scheduler
checks admission before dispatch. The HTTP memo reduces its SQLite cache
target under pressure while retaining the stored observations.

Inactive file pages may require writeback. They still count toward the
kernel limit. The earlier 10,001-page run shows direct reclaim, but its
event count cannot tell how long tasks stalled. For a repeat run, inspect
`samples.jsonl` for `memory.events.max`, `file_dirty`, `file_writeback`,
`pgscan_direct` and `pgsteal_direct`. The last two count pages. When the
kernel exposes PSI, compare deltas of `memory.pressure.some.us` and
`memory.pressure.full.us` with elapsed time. The two stall counters
overlap. Missing counters are unavailable. Correlate changes with the
audit and saved export. A peak at the cap gives no evidence of spare
capacity. The dedicated rerun below measured direct reclaim and PSI
at the hard limit during the 10,001-page audit.

#### Task 27 isolated cgroup validation

**Passed, 2026-12-14.** Built `3536434dca9a2b2625dc5f490a55c711910e9e78`
inside the Lima VZ guest with `cargo build --locked --release --bin sonjoo`.
CLI SHA-256 before and after the runs was
`7523390e874216becb0af77df073bc98200f185d915e7c244ab26cf0c9912e45`.
The [earlier rerun](#isolated-pressure-rerun-2026-12-14) and this run used
Debian 13.8 arm64, six vCPUs, 6 GiB RAM, no swap, systemd 257.13, Rust
and Cargo 1.100.1, Chromium 156.0.8078.149 and Python 3.13.5 with ijson
3.4.0.post0 and assertions enabled. This guest used the cloud kernel
`6.12.121+deb13-cloud-arm64`, UID 501 and 28,020,875,264 free ext4 bytes.

Each fresh Sonjoo leaf reported `memory.max=2147483648`, `memory.high=max`
and `memory.swap.max=0` before execution. The service and system
slice reported `max` for all three. Peaks are kernel `memory.peak`.
Current is the highest sampled `memory.current`. RSS is the sampled audit
PID high-water mark. Disk is peak logical audit workspace size. CPU covers
the Sonjoo leaf and cycle time includes saved export and verification.

| Workload | Prior peak MiB | Peak MiB | Current MiB | RSS MiB | Disk MiB | Audit s | Pages/s | CPU s | Cycle s | Findings |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| render | 29.82 | 29.97 | 28.11 | 36.00 | 0.27 | 2.035 | 2.46 | 0.085 | 2.576 | 85 |
| render-512 | 11.03 | 11.72 | 9.87 | 28.86 | 0.27 | 3.665 | 1.36 | 0.082 | 4.187 | 85 |
| static-1000 | 403.50 | 409.81 | 409.56 | 67.46 | 344.93 | 10.058 | 99.42 | 10.423 | 24.822 | 399,000 |
| static-10001 | 2,048 | 2,048 | 2,048 | 65.40 | 3,412.45 | 112.856 | 88.62 | 116.368 | 263.779 | 3,990,399 |

Only the 10,001-page audit showed pressure. Max increments appeared at
101.532–104.178 s, during audit, with none during saved export. At the
first increase, 1,948.61 MiB was file cache, 40.60 anonymous and 58.54
kernel. Inactive file, dirty and writeback were 1,942.71, 75.25 and
0 MiB respectively. Compared with the earlier run, max events rose from
9,485 to 9,729. Direct reclaim freed 621,012 of 621,888 scanned pages
(99.86%), previously 605,622 of 606,464. PSI some and full each fell
from 527,246 to 110,900 µs (0.042% of the new cycle each, overlapping).
Audit time fell from 122.748 to 112.856 s. The changed environment limits
causal comparisons. The capped peak shows no spare capacity and gives
no bound on unrestricted demand.

All four exited 0 with `verified=true`, completed coverage of every
expected URL, matching persisted counts and identical ordered findings
and result event hashes across direct and saved JSON.GZ within each run.
Full SQLite integrity and foreign key checks passed. Swap peaks, OOM
events and kills were zero. Startup checks and samples found no placement
violations. Both short render exports fell between samples. Chromium
stayed in its sibling leaf (28 and 27 sampled PIDs), separate from
Sonjoo and the observer. JavaScript doubled link counts on all five pages
in both runs.

An extra first-sample sandbox check failed for 4 of 40 renderer PIDs
with `Seccomp=0`. Repeating only the renders with a 10 ms sampling delay
showed four 0-to-2 transitions. All 41 renderer PIDs in the repeats had
`Seccomp=2` at last sighting, nested PID namespaces and `NoNewPrivs=1`.
Both repeats passed with the sandbox enabled. The table uses only the
primary runs.

#### Isolated pressure rerun, 2026-12-14

The CLI, measurement wrapper, fixture and verifier all came from
`aee82e537fa320eeb0fa4e20d1660f1b1be4203a`. The freshly built
Linux binary had SHA-256
`54aa2dba683d8469bf550d6818f240fe0710f43359f2653eca949337242f5514`
both in the build container and inside the guest.

- The rebuilt arm64 VM ran on macOS 27.2.1 with Debian 13.8, kernel
  `6.12.121+deb13-arm64`, systemd 257.13, six vCPUs, 6 GiB RAM,
  4 KiB pages, loopback only and no guest swap. There were
  17,375,965,184 bytes free to the user on ext4. Both `TMPDIR` and
  `SQLITE_TMPDIR` pointed to the private ext4 directory `$work/tmp`.
- Build with `cargo build --locked --release --bin sonjoo` using Rust
  and Cargo 1.100.1 on Debian arm64. Check `sha256sum` before and after
  transfer. Install the pinned ijson 3.4.0.post0 wheel offline in a fresh
  Python 3.13.5 virtual environment. Check for the `yajl2_c` backend
  and enabled assertions. Use sandboxed Chromium 156.0.8078.149.
- Run the four commands above in order as UID 1000 in the system
  service's `observer` subgroup with `Delegate=memory` and
  `DelegateSubgroup=observer`. Use a fresh workspace and sibling
  cgroups per case. Record the wrapper exit code alongside each log.
  A preliminary disk-space command failed before any workload started.
  Correcting it to `df -T -B1` required no change to the benchmark.

**Four primary runs.** Each fresh Sonjoo leaf read back
`memory.max=2147483648`, `memory.high=max` and `memory.swap.max=0`.
The service and system slice both reported `max` for all three settings.
The 512 MiB setting changed only the internal worker budget. Every run
kept the same leaf through both commands and verification. Only Sonjoo
appeared in sampled workers. Each render had 27 distinct sampled browser
PIDs, including crash handlers, in its sibling leaf. The HTTP browser
leaves were empty. The fixture, verifier and sampler stayed in the
observer. Startup checks and samples found no placement violations.

Audit time, throughput, sampled audit PID HWM and peak logical workspace
size come from the receipt. Cycle time includes verification and saved
export. CPU is the final Sonjoo leaf `usage_usec` converted to seconds.
Neither browser CPU nor process-tree RSS enters the group measurements.

| Workload | Audit s | Pages/s | PID HWM MiB | Disk MiB | Cycle s | Group CPU s | Finding rows |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Render 5 | 2.878 | 1.74 | 49.16 | 0.29 | 3.019 | 0.107 | 85 |
| Render 5, 512 MiB | 4.179 | 1.20 | 30.73 | 0.29 | 4.755 | 0.105 | 85 |
| HTTP 1,000 | 12.096 | 82.67 | 66.42 | 339.74 | 28.272 | 12.271 | 399,000 |
| HTTP 10,001 | 122.748 | 81.48 | 64.64 | 3,395.95 | 286.913 | 123.272 | 3,990,399 |

| Workload | Samples | Kernel peak bytes | Highest sampled current bytes | Δmax | Δoom | Δoom_kill | Δoom_group_kill |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Render 5 | 59 | 31,268,864 | 30,973,952 | 0 | 0 | 0 | 0 |
| Render 5, 512 MiB | 92 | 11,567,104 | 10,067,968 | 0 | 0 | 0 | 0 |
| HTTP 1,000 | 534 | 423,104,512 | 423,104,512 | 0 | 0 | 0 | 0 |
| HTTP 10,001 | 5,412 | 2,147,483,648 | 2,147,483,648 | 9,485 | 0 | 0 | 0 |

All swap current samples, swap peaks, swap events and changes in
the `low` and `high` counters in `memory.events` were zero. To locate each
command, match its `app-entry` PID in `starts` against `workers` in
`samples.jsonl`.
These are first and last sightings in seconds since cycle start.
The sampler slept 50 ms between observations.

| Workload | Audit sightings (s) | Report sightings (s) | Highest report current MiB |
| --- | ---: | ---: | ---: |
| Render 5 | 0.102–2.917 | Between samples | Unknown |
| Render 5, 512 MiB | 0.102–4.157 | 4.700 only | 2.08 |
| HTTP 1,000 | 0.103–12.119 | 14.844–16.245 | 200.37 |
| HTTP 10,001 | 0.105–122.736 | 157.829–171.267 | 1,150.51 |

Neither render report duration is resolved. Both launchers checked
membership, and the kernel peak covers even unsampled intervals.

**Pressure during the 10,001-page audit.** At 105.328694 s the
`memory.events.max` counter was still zero. At 105.384167 s it read
131. This was also the first of 129 observations tied for highest
current. The last observed increase was at 113.298215 s. Both samples
below were taken with the audit PID present. Values are MiB.

| Sample | current | anon | file | kernel | inactive_file | file_dirty | file_writeback |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| First increase and first highest current | 2,048.00 | 40.14 | 1,948.79 | 58.95 | 1,917.29 | 123.20 | 0.00 |
| Last max increase | 2,048.00 | 40.14 | 1,964.38 | 43.24 | 1,558.40 | 75.64 | 59.68 |

File cache dominated the charge. The counters update independently.
Dirty and writeback pages are already part of the cache. Adding them
again would double count. At cycle end, current was 1,058.02 MiB,
including 1,025.66 MiB of file cache and zero anonymous memory.

Subtract the first sample from the last. Direct reclaim scanned 606,464
pages (`pgscan_direct`) and reclaimed 605,622 (`pgsteal_direct`), a
difference of 842 pages and a ratio of 99.861%. For PSI, divide each
stall delta by the same 286,911,412 µs sampling interval. Both
`memory.pressure.some.us` and `memory.pressure.full.us` increased by
527,246 µs, or 0.1838% each. These intervals overlap. All increases in
max, direct reclaim and PSI occurred between observations of the audit
PID. None occurred during saved export. For each of the other three
cases both PSI deltas were zero (0% each), as were both direct reclaim
deltas, so the reclaim ratio is undefined.

**Output checks.** All four wrappers, verifiers and audits exited 0.
Each saved report also exited 0 as required by the verifier's checked
subprocess call. Every receipt had `verified=true`. Coverage and
completion matched. The ordered findings and full result event streams
matched between direct and saved JSON.GZ, with the expected SQLite row
counts. After timing, comparing full URLs against the fixture origin
plus every `node(i)` found no differences. SQLite 3.46.1 returned
`ok` for every integrity check and no foreign key violations.

| Workload | Matching result event SHA-256 |
| --- | --- |
| Render 5 | `8201600778e05c6668b7e7d1b7a168b2257447c9f07f64ebb3ab6af2936e4822` |
| Render 5, 512 MiB | `86fd9df215cf22a65dc794ce2e1a75469301fa8664d1344d38de640330c1372d` |
| HTTP 1,000 | `996ba7ac1565d34d0340fd517a8ecc8fe3dde8c2ea5cc9b4082156a5f23c0676` |
| HTTP 10,001 | `00889e159ac88fe3e98d1345f82bb73f96d418d5e02bf57e60df9e7c3ea9cdaa` |

Both render receipts passed the five-page JavaScript check. For each,
the five saved `js-rendered-links` rows matched the fixture. The root
went from 6 to 12 anchors and the other four pages from 3 to 6 each.
`SONJOO_CHROMIUM_NO_SANDBOX` was unset. A separate observer's exact argument
filter captured no renderer status records. Two fresh render repeats
with the same binary and wrapper passed. Matching `--type=renderer`
within the browser PIDs' raw command lines and reading `/proc/PID/status`
showed nested PID namespaces, `NoNewPrivs: 1` and `Seccomp: 2` for all
20 and 18 observed renderers respectively. This process-level evidence
comes from the repeats only. The tables use the original four runs.

**Comparison with 2026-12-13.** The 10,001-page group again reached
2 GiB with zero OOM and swap. Max events rose from 9,467 to 9,485,
pages scanned from 604,544 to 606,464 and pages reclaimed from 603,720
to 605,622. The earlier run lacked comparable PSI data. Audit time fell
from 193.764 to 122.748 s (36.65%). The VM architecture, CPU count,
RAM and filesystem type matched, but the ext4 image was rebuilt and
host load was uncontrolled. System-wide macOS swap usage varied from
about 603 to 1,795 MiB in host samples. These measurements cannot
attribute timing differences to a code change or host swap to Sonjoo.

The max events show pressure. The page counters show successful reclaim
without an OOM. Neither establishes a leak. The capped peak leaves no measured
headroom and cannot bound unconstrained demand below 2 GiB. These
fixtures do not establish architectural acceptance.

#### Local run, 2026-12-13

The CLI, PDF test and unmodified verifier came from
`3fcba308414550bbba63867628af881f1ee840dc`. The locked Linux release
binary had SHA-256
`80708ecb76215967a51dc6de9292f5ed6cf74f7086bd5b74773f58f274ded897`.
The measurement wrapper was added separately in this change.

- Local arm64 VM on macOS 27.2.1 (Darwin 27.2.0). Debian 13.8,
  Linux `6.12.121+deb13-arm64`, systemd 257, six vCPUs, 6 GiB RAM,
  no guest swap, loopback only, 16,053,325,824 bytes available on ext4
  before testing. Both `TMPDIR` and `SQLITE_TMPDIR` used private ext4
  storage for the CLI runs. The runner sampled logical workspace size,
  excluding unnamed scratch files and temporary storage outside that tree.
- Rust and Cargo 1.100.1, Python 3.13.5, ijson 3.4.0.post0 with
  `yajl2_c`, Chromium 156.0.8078.149. Built in a Debian Linux container,
  verified the binary hash in the VM and ran as UID 1000. Discarded the
  first guest after an ext4 checksum error during test compilation. All
  results below use the rebuilt image, checked with `e2fsck -fn` and a
  matching SHA-256 before boot.
- The system service and its parent `system.slice` both reported
  `memory.max`, `memory.high` and `memory.swap.max` as `max`. Both had
  `cpu.max=max 100000`. The service had `pids.max=6986`, the slice
  `max`. The hierarchy root exposed no such limits. Every Sonjoo leaf
  read back `memory.max=2147483648`, `memory.high=max` and
  `memory.swap.max=0`, including the 512 MiB internal budget case.

**Offline PDF.** Run with the normal sandbox and local file permissions.

```sh
export SONJOO_CHROMIUM=/usr/bin/chromium
"$SONJOO_CHROMIUM" --version
cargo test --locked --lib browser::tests::pdf_stream_prints_local_html_without_network_requests -- --ignored --exact --nocapture --test-threads=1
```

Exactly one test ran and passed in 0.96 s (zero failed or ignored, 407
filtered). Its assertions checked the streamed `%PDF-` prefix, the
`%%EOF` marker and `WouldBlock` on the listener shared by the image
and script probes. The renderer showed nested PID namespaces,
`NoNewPrivs: 1` and `Seccomp: 2`. Local navigation succeeded. This
does not identify the policy behind the earlier cloud denial.

**CLI measurements.** Each row is one serial invocation. Audit wall time,
PID high-water RSS, sampled peak disk and throughput come from the receipt.
Cycle wall time includes the verifier and second export. CPU comes from the
Sonjoo leaf's `cpu.stat` over the cycle. This excludes browser CPU, unlike
the receipt's `wait4` accounting.

| Workload | Audit s | Pages/s | PID HWM MiB | Disk MiB | Cycle s | Group CPU s | Group peak bytes | Finding rows |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP 1,000 | 15.143 | 66.04 | 66.36 | 339.67 | 48.037 | 15.787 | 423,223,296 | 399,000 |
| HTTP 10,001 | 193.764 | 51.61 | 64.38 | 3,395.80 | 496.143 | 200.465 | 2,147,483,648 | 3,990,399 |
| Render 5 | 3.485 | 1.43 | 49.13 | 0.33 | 4.205 | 0.169 | 31,363,072 | 85 |
| Render 5, 512 MiB | 4.810 | 1.04 | 31.02 | 0.29 | 5.031 | 0.138 | 12,251,136 | 85 |

The sampler slept 50 ms between observations. The first current reading
was zero in each leaf. Values below are MiB. The `memory.stat` columns
come from the sample with the largest `memory.current`. Counters update
asynchronously and need not sum to the current reading. The acceptance
peak above is the kernel's `memory.peak` across both CLI invocations.

| Workload | Samples | Highest current | anon | file | kernel | Final current | Δmax |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP 1,000 | 905 | 403.62 | 37.61 | 354.69 | 11.31 | 193.84 | 0 |
| HTTP 10,001 | 9,286 | 2,048.00 | 40.25 | 1,949.45 | 58.27 | 1,058.60 | 9,467 |
| Render 5 | 80 | 29.59 | 28.73 | 0.24 | 0.25 | 0.34 | 0 |
| Render 5, 512 MiB | 97 | 11.68 | 11.03 | 0.29 | 0.19 | 0.57 | 0 |

The 10,001-page audit **hit the hard limit**. At 163.80 s the first
sample at the cap included 1,930.94 MiB of inactive file cache. During
the audit `memory.events.max` rose by 9,467. A separate read of
`memory.stat` showed 604,544 pages scanned and 603,720 reclaimed by
direct reclaim. These are cumulative page counts. There was no spare
capacity at peak. The capped run cannot establish an unconstrained
peak below 2 GiB. During saved export the highest sampled current was
1,120.98 MiB in that same group.

The internal reservation ledger estimates admitted work. PID RSS includes
resident mappings, including shared pages that may already be charged
elsewhere. The cgroup counts charged anonymous memory, kernel overhead
and file cache that can persist after exit. For example, 187.81 MiB of
file cache remained after the 1,000-page case. The render process-tree
RSS sample reached 2,276,839,424 bytes with the browser included. It
cannot be used to calculate the isolated peak.

All four invocations passed. Each had zero placement violations, exit
code 0 for both commands and the verifier, `verified=true`, zero changes
in low, high, oom, oom_kill and oom_group_kill, zero swap current and
peak, and zero swap events. The verifier checked completion, measured
coverage, exact fixture paths, SQLite quick checks and row counts. It
compared ordered findings and the full event stream of the direct JSON.GZ
with the saved JSON.GZ result. As a separate check, compare
`coverage.pages` with the fixture origin plus every `node(i)` and run
`PRAGMA integrity_check` and `PRAGMA foreign_key_check` on each saved
database. All full URL sets matched, all integrity checks returned
`ok` and all foreign key checks returned no rows.

The matching event digests identify these particular runs. Timestamps
and ephemeral ports can change on repetition.

| Workload | Result event SHA-256 |
| --- | --- |
| HTTP 1,000 | `5a5284227f2b99bb502b69af4f6a595fc8314f9177b6f39c61d9c83ce686a6cb` |
| HTTP 10,001 | `62ef804225ee57dc33adbb24ae2b2b67c71be558d696c5509bb24907e7493903` |
| Render 5 | `8821290af7e5a5de9bb290fbadd7d155eecd217c1eeb167480f9363a66615523` |
| Render 5, 512 MiB | `334226ddd4ce74beb05209d74a1c4b12e6ce240e83ee47d8ce4aeb3e8223caac` |

Both rendered runs reported five pages rendered. To check execution,
query `page_url, details_json` from `audit_results` for
`rule_id='js-rendered-links'`. Compare each row with the corresponding
`Site('rendered', 5).links(index)` count. In both runs the root went
from 6 to 12 anchors and each of the other four pages from 3 to 6.
The `addedByJs` counts matched on all five URLs. Each renderer sampled
had seccomp filtering and nested PID namespaces. The browser groups
contained 31 and 27 distinct sampled PIDs respectively, including
Chromium and crash handlers. Both short rendered `report` commands fell
between samples. Their launchers verified placement before exec, and the
kernel peak remained active throughout.

These observations apply only to these fixture invocations. Independent
architectural acceptance remains open.

### Browser communication

Apply the 2 GiB reference budget to Sonjoo and its helpers for any rendering
engine. An external browser and its children are outside that budget.
With the current HTTP and WebSocket limits, a rendered worker reserves
42 MiB for HTTP and stack, 40 MiB for response handling and 64 MiB for
an incoming protocol message. These are simultaneous planning allowances.
The WebSocket layer receives the wire message before JSON admission.

Sonjoo charges JSON bytes and structural slots before decoding. The page
charge accumulates across desktop and mobile, including messages whose
decoded values can be discarded early. It covers retained replies,
notifications and evidence conservatively. Script and stylesheet source
replies and sequential PDF chunks reuse the largest temporary charge.
Interleaved messages are charged separately before retention. The bridge
also charges retained response headers and repeated redirect history.
A failed reservation stops the page even inside an optional probe.
A journaled URL stays pending for a fresh attempt. The estimates do not
measure allocator slack, WebSocket growth, TLS or native-library overhead.

The earlier shared-worker checks covered 100 successive browser contexts,
cancellation, scope enforcement and cleanup. That worker denied local PDF
navigation with `net::ERR_BLOCKED_BY_ADMINISTRATOR`. The [isolated Linux
run](#isolated-linux-measurements) verified the offline stream separately.

The capture deadline covers CDP setup and navigation as well as waiting
for the selector. Under CPU contention a capture can expire before the
selector-specific error is available. See the [timing checks](#cpu-contention).

To exercise recovery under browser pressure, serve a loopback page whose
script runs `console.warn(i + "x".repeat(1048576))` for 30 iterations.
Use `sonjoo crawl URL --render --max-pages 1` with `memory_budget_bytes`
set to 536870912 in `[crawler]`. The run exited with code 2, reported
insufficient browser evidence memory and left the URL pending with zero
committed pages. Remove the console traffic, insert a link to
`/rendered-only` through JavaScript and run `sonjoo crawl --resume ID`.
The resumed crawl committed the page once, retained the browser measurements
and recorded the new link in both `crawlRenderedLinks` and the frontier.

On Linux the runner samples the command PID's `VmHWM` from
`/proc/<pid>/status` every 200 ms as `sampledProcessHwmBytes`. A missing
sample is unavailable. The value excludes child processes and can miss the
last interval. Use it for these direct CLI runs only. CPU time from `wait4`
can include reaped child processes. Process-group limits protect the
benchmark host and have no role in Sonjoo memory acceptance. For isolated
validation place Sonjoo and all its helpers in a dedicated cgroup v2.
Keep the external browser, fixture server and verifier outside that group.
Verify placement throughout the run. Without isolation the bound stays
unverified.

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

The test sets a 2 GiB shared ceiling in a fresh process. The loopback
fixture runs with a 512 MiB crawl budget, up to 20 workers
and five requests per host. A journal commits the entry page and discovers
16 children. Ten threads then compete to restore one captured page each.
The fixture combines 4,000 raw `<br>` elements with stored rendered markup.
It exercises admission without launching a browser.

| Tags per capture | Admitted readers | Rejected readers | Process budget remaining | Expected result |
| ---: | ---: | ---: | ---: | --- |
| 490,000 | 7 | 3 | 12.47 MiB | Reject the 40 MiB robots response on each of three attempts |
| 482,000 | 7 | 3 | 41.52 MiB | Admit robots and reject the 42 MiB worker on each of three attempts |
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

The following measurements predate the separate robots admission check.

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
  Use it for benchmark safety only. It cannot verify the 2 GiB reference target.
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
