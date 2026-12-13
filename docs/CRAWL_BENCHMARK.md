# Sonjoo crawl benchmark

Sonjoo's benchmark suite measures the production crawler, rule analysis,
reporting, and journal recovery against deterministic websites served on
loopback. The results describe these workloads on the recorded machine.

The engine accepts explicit positive page budgets. Set
`SONJOO_BENCH_SCALE_PAGES` to override the `scale` profile's default of
10,000 pages across all three workloads. The mixed fixture needs at least
eight pages. The verification scripts take `--pages` directly. Larger
counts retain the same time, disk and memory safeguards. The fixture and
verifier also need memory for their inventories. Set
`crawler.memory_budget_bytes` for the reservation ceiling (512 MiB to 2 GiB).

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

Successful practical checks cover the sampled workloads. Architectural and
empirical capacity gates are defined in the [Phase 0 roadmap](todo.md#phase-0--large-audit-architecture).

### Practical validation results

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

On Linux, pin the test process and its descendants to one logical CPU and
run three, then six busy loops on that same CPU. In both trials the
10,000-page extraction test failed on a regex observation with status
`failed` and message `Extraction exceeded the time limit.` The per-rule
50 ms and per-page 150 ms deadlines use elapsed time, including time
waiting for CPU. An empty value list on a failed observation must retain
that status. It cannot establish that the page lacks the value.

In both trials the 1,500 ms missing-selector capture returned
`captureState=timeout` and the general render-budget error. The test
requires the selector-specific diagnostic and failed. No rendered HTML
or CWV measurement was returned. All eight extraction tests and all 11
live browser tests passed serially without the artificial load. Both
timing-sensitive assertions and the production deadlines remain in force.
During the reservation review a serial suite run on the shared worker
also reported `XPath evaluation interrupted` at index 4,716. The same
10,000-page test passed on rerun with unchanged deadlines. The first
failure was not isolated to a specific cause. Reproducibility under
CPU contention remains open.

### Isolated Linux measurements

Use a unified cgroup v2 hierarchy with the memory controller delegated to
an ordinary user. The [measurement wrapper](../tests/fixtures/crawl_benchmark/measure_phase_zero.py)
expects a dedicated service with `Delegate=memory` and
`DelegateSubgroup=observer`. The service must allow moving processes
between its own children. Use a kernel exposing memory and swap peaks.
Build the locked release CLI and prepare the verification environment as
above. From the repository root inside that subgroup, use Bash with
`python` pointing to the absolute path of the virtual environment's
interpreter. For the recorded run, a systemd service delegated memory,
CPU and I/O to its unprivileged user. Only the memory controller was
enabled for the new leaves.

```bash
work=$(mktemp -d "$HOME/phase-zero.XXXXXXXX")
mkdir "$work/tmp"
export TMPDIR="$work/tmp" SQLITE_TMPDIR="$work/tmp"
export SONJOO_CHROMIUM=/usr/bin/chromium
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
capacity. A dedicated rerun with the additional counters is pending.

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

These observations apply only to these fixture invocations. They leave
independent architectural acceptance and the separate five-million-page
live validation open.

### Browser communication

Apply the 2 GiB design budget to Sonjoo and its helpers for any rendering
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
