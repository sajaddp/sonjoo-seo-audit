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
cgroup isolation to measure Sonjoo and its helpers. Set `crawler.memory_budget_bytes`
for a smaller per-run maximum (minimum 512 MiB). Unset the environment
variable to test Automatic above the reference budget.
Record the requested policy, effective budget and measured peak separately.
A run with more memory cannot establish capacity at 2 GiB.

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

## Audit verification

The [verification driver](../tests/fixtures/crawl_benchmark/verify_audit.py)
runs the production CLI against real HTTP responses from the indexed loopback
fixture. It verifies the exact URL set against the fixture, checks SQLite
integrity, and compares the directly exported JSON.GZ report with the result
read back from the saved audit. The gzip verification streams finding rows
and JSON events. The fixture and verifier keep an in-memory URL set for these
practical workload sizes.

Run each command with a fresh work directory.

```sh
cargo build --locked --release --bin sonjoo
work=$(mktemp -d)
python3 -m venv "$work/venv"
python="$work/venv/bin/python"
"$python" -m pip install ijson==3.4.0.post0
verify=tests/fixtures/crawl_benchmark/verify_audit.py
binary=target/release/sonjoo
"$python" "$verify" --binary "$binary" --pages 1000 --work "$work/audit-1000"
"$python" "$verify" --binary "$binary" --pages 10000 --work "$work/audit-10000"
"$python" "$verify" --binary "$binary" --pages 10001 --work "$work/audit-10001"
SONJOO_CHROMIUM=/usr/bin/chromium "$python" "$verify" --binary "$binary" --pages 5 \
  --mode render --work "$work/render-5"
SONJOO_CHROMIUM=/usr/bin/chromium "$python" "$verify" --binary "$binary" --pages 5 \
  --mode render --worker-budget-bytes 536870912 --work "$work/render-reduced-budget"
```

Use explicit HTTP-only configuration for the static runs. The rendered case
checks JavaScript captures, persistence and report equality. Each
`receipt.json` records the command, elapsed and CPU times, RSS, logical
workspace disk usage, throughput and verification outcome. Unnamed temporary
files and kernel file-cache charges are outside the workspace size sample.
The verifier runs separately from the measured command.

These results apply only to the sampled workloads. See the
[architectural acceptance criteria](https://github.com/sajaddp/sonjoo-seo-audit/issues/96).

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

Use the Python environment from the audit verification commands.

```sh
binary=target/release/sonjoo
check=tests/fixtures/crawl_benchmark/verify_audit_recovery.py
"$python" "$check" "$binary" --pages 128
SONJOO_CHROMIUM=/usr/bin/chromium "$python" "$check" "$binary" --pages 5 --render
```

These checks force a process kill and append an uncommitted frame tail.
They inspect committed URLs and pending work, count document requests
separately from rule probes, check the SQLite receipt and compare the
complete direct and saved JSON.GZ event streams. The rendered check
also compares all JS findings and evidence, coverage, scores and Link
Score with an uninterrupted audit of the same origin. It serves an icon
so a new browser session cannot introduce a spurious missing icon.
Independent network timings and browser resource observations can vary.

Check host failures, sitemap recovery and a transient entry-page error
with the same CLI. Use a fresh output directory for the click-depth check.

```sh
for scenario in host sitemap entry; do
  "$python" tests/fixtures/crawl_benchmark/verify_recovery_edges.py "$binary" "$scenario" || exit 1
done
python3 scripts/benchmark_link_depth_order.py "$binary" "$(mktemp -d)/depth"
```

### Independent recovery and evidence checks

On 2026-12-14 an independent AI reviewer examined the code and ran the
production CLI on `d9dc4db1ccd3b34a873b51a163fe718b970a82d2`.
CLI SHA-256
`17a816b74b6694490aa3d8306d9ca2542fca5f673c442f25b37f6223cea31617`.

| Finding | Independent observations on Linux |
| --- | --- |
| 1. Sitemap memory | Plain XML and opaque gzip with a 36 MiB comment each completed 12/12 pages at 512 MiB, both uninterrupted and after a restart at four commits. No committed document GET repeated. Coverage, evidence, scores and reliability matched. Direct and saved JSON.GZ payloads agreed within each run. |
| 2. Nested indexes | Clean and resumed runs preserved all 2,000 gaps in order with exact parent and child URLs. With six roots of 36,000 references each and both limits at 512 MiB, two trials peaked at 84,732 and 84,576 KiB RSS. Both stopped at admission with exit 2 after one root and one child GET, before committing a page or inventory or publishing a report. |
| 3. Host delay | The second and third GETs were 5,114 ms apart without interruption, 5,059 ms apart after restarting at the first 429 and 5,062 ms apart after restarting at the second. Six seconds of downtime yielded a 6,066 ms interval. All runs measured both pages. |
| 4. JSON-LD | Product and ProductGroup in direct, array, object and mixed nested graph forms each produced 98,304 ordered issues at 32 repetitions and 393,216 at 128. All eight cases at 256 stopped at JSON-LD evidence admission with exit 2. |

The nested-index stress cases demonstrate controlled refusal. Linux
`wait4` measured CLI RSS on a shared host.

## Automatic and Custom validation

An independent Linux dashboard and API check at
`d5ed702c15134270a2b66c0fc33915f687d3a8d0` verified the 2.5 GiB minimum.
The browser rejected `2.4999999999999999` GiB and equivalent exponential
forms. Flat and nested API requests returned HTTP 400. Valid limits of
2.5 and 4.125 GiB produced 2,684,354,560 and 4,429,185,024 bytes.
Automatic omitted the per-run limit.

Use Linux and the Python environment from [audit verification](#audit-verification)
with the stock loopback fixture. The verifier reads a single capture and
starts fresh CLI processes with separate homes. The two Custom settings use the byte values
produced by the dashboard. The independent dashboard checks cover the
conversion into those settings. Run from the repository root.

```sh
unset SONJOO_PROCESS_MEMORY_BYTES
cargo build --locked --bin sonjoo
binary="${CARGO_TARGET_DIR:-target}/debug/sonjoo"
fixtures=tests/fixtures/crawl_benchmark
work="$(mktemp -d)"
"$python" "$fixtures/verify_audit.py" --binary "$binary" --pages 64 \
  --mode collection --work "$work/source"
"$python" "$fixtures/verify_memory_modes.py" --binary "$binary" \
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

The reviewer independently replayed five pages under five configurations.
All 1,995 ordered findings and the provisional score of 79 matched.
Separate live Chromium 156 checks with `verify_audit.py` and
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

### Automatic on a 2 GiB Linux VM

Tested on 2026-12-14 at `20d45ab4f2ec2cee7bc13a93624f6e20b4bedb81`.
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
at zero. RSS cannot establish the reservation invariant.

## Isolated Linux measurements

See the [Rust migration measurements](benchmark-results/issue-99.md) for
the matched branch and baseline results, including the owned-report limit.

The manual **Crawl Benchmark Lab** workflow also offers a `reference`
profile. Select the branch to measure. On a single Ubuntu runner it builds
the branch point with `origin/main` and the selected commit in sequence.
When they coincide, it runs once. Each build uses its own lockfile.
The profile runs the four commands below in separate delegated services,
using the runner's sandboxed Chrome for the rendered cases. The artifact
contains commit IDs, binary and lockfile hashes, placement samples, limits,
kernel counters and verification receipts. The generated databases and
reports stay on the ephemeral runner. These single runs test capacity.
Use repeated local samples to compare performance.

Use a unified cgroup v2 hierarchy with the memory controller delegated to
an ordinary user. The [measurement wrapper](../tests/fixtures/crawl_benchmark/measure_cgroup.py)
expects a dedicated service with `Delegate=memory` and
`DelegateSubgroup=observer`. The service must allow moving processes
between its own children. Use a kernel exposing memory and swap peaks.
Build the locked release CLI and prepare the verification environment as
above. From the repository root inside that subgroup, use Bash with
`python` pointing to the absolute path of the virtual environment's
interpreter. Set the shared reservation ceiling inside the service.

```bash
work=$(mktemp -d "$HOME/sonjoo.XXXXXXXX")
mkdir "$work/tmp"
export TMPDIR="$work/tmp" SQLITE_TMPDIR="$work/tmp"
export SONJOO_CHROMIUM=/usr/bin/chromium
export SONJOO_PROCESS_MEMORY_BYTES=2147483648
unset SONJOO_CHROMIUM_NO_SANDBOX
measure_cgroup() {
  "$python" "$PWD/tests/fixtures/crawl_benchmark/measure_cgroup.py" \
    --binary "$PWD/target/release/sonjoo" --work "$work/$1" --pages "$2" "${@:3}"
}
measure_cgroup render 5 --render
measure_cgroup render-512 5 --render --worker-budget-bytes 536870912
measure_cgroup static-1000 1000
measure_cgroup static-10001 10001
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

The Linux sampler in `src/resource.rs` estimates headroom at most once
per 250 ms per sampler. For each visible finite limit (the lesser of
`memory.max` and `memory.high`), it subtracts the current charge after
discounting inactive file pages, using saturating arithmetic. It takes
the minimum across ancestors and host availability. Admission keeps a
128 MiB margin and applies the configured and process limits. Outstanding
leases drain before a lower target takes full effect. The scheduler
checks admission before dispatch. The HTTP memo reduces its SQLite cache
target under pressure while retaining the stored observations.

### Results under a 2 GiB limit

**Passed, 2026-12-14.** Built `3536434dca9a2b2625dc5f490a55c711910e9e78`
inside the Lima VZ guest with `cargo build --locked --release --bin sonjoo`.
CLI SHA-256 before and after the runs was
`7523390e874216becb0af77df073bc98200f185d915e7c244ab26cf0c9912e45`.
The guest ran Debian 13.8 arm64 with six vCPUs, 6 GiB RAM, no swap,
systemd 257.13, Rust
and Cargo 1.100.1, Chromium 156.0.8078.149 and Python 3.13.5 with ijson
3.4.0.post0 and assertions enabled. This guest used the cloud kernel
`6.12.121+deb13-cloud-arm64`, UID 501 and 28,020,875,264 free ext4 bytes.

Each fresh Sonjoo leaf reported `memory.max=2147483648`, `memory.high=max`
and `memory.swap.max=0` before execution. The service and system
slice reported `max` for all three. Peaks are kernel `memory.peak`.
Current is the highest sampled `memory.current`. RSS is the sampled audit
PID high-water mark. Disk is peak logical audit workspace size. CPU covers
the Sonjoo leaf and cycle time includes saved export and verification.

| Workload | Peak MiB | Current MiB | RSS MiB | Disk MiB | Audit s | Pages/s | CPU s | Cycle s | Findings |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| render | 29.97 | 28.11 | 36.00 | 0.27 | 2.035 | 2.46 | 0.085 | 2.576 | 85 |
| render-512 | 11.72 | 9.87 | 28.86 | 0.27 | 3.665 | 1.36 | 0.082 | 4.187 | 85 |
| static-1000 | 409.81 | 409.56 | 67.46 | 344.93 | 10.058 | 99.42 | 10.423 | 24.822 | 399,000 |
| static-10001 | 2,048 | 2,048 | 65.40 | 3,412.45 | 112.856 | 88.62 | 116.368 | 263.779 | 3,990,399 |

Only the 10,001-page audit showed pressure. Max increments appeared at
101.532–104.178 s, during audit, with none during saved export. At the
first increase, 1,948.61 MiB was file cache, 40.60 anonymous and 58.54
kernel. Inactive file, dirty and writeback were 1,942.71, 75.25 and
0 MiB respectively. The kernel recorded 9,729 max events. Direct reclaim
freed 621,012 of 621,888 scanned pages (99.86%). PSI some and full each
recorded 110,900 µs (0.042% of the cycle, overlapping). The capped peak
shows no spare capacity and gives no bound on unrestricted demand.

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

## Browser communication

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

To exercise recovery under browser pressure, serve a loopback page whose
script runs `console.warn(i + "x".repeat(1048576))` for 30 iterations.
Use `sonjoo crawl URL --render --max-pages 1` with `memory_budget_bytes`
set to 536870912 in `[crawler]`. The run exited with code 2, reported
insufficient browser evidence memory and left the URL pending with zero
committed pages. Remove the console traffic, insert a link to
`/rendered-only` through JavaScript and run `sonjoo crawl --resume ID`.
The resumed crawl committed the page once, retained the browser measurements
and recorded the new link in both `crawlRenderedLinks` and the frontier.

**Offline PDF.** Run with the normal sandbox and local file permissions.

```sh
export SONJOO_CHROMIUM=/usr/bin/chromium
"$SONJOO_CHROMIUM" --version
cargo test --locked --lib browser::tests::pdf_stream_prints_local_html_without_network_requests -- --ignored --exact --nocapture --test-threads=1
```

Check the streamed PDF header and end marker. The test also requires
that the image and script probes receive no network requests.

## Parser and native memory

The 256 MiB infrastructure allowance covers planned runtime overhead, including
SQLite connections, codec state, stacks and bindings. It is shared across the
process. Individual reservations add to it. The Lean suite in `proofs/`
checks the ledger operations. Estimation errors, allocator retention, kernel
charges and overlapping library calls require independent measurement.

HTML admission estimates tag and attribute counts, input bytes and URL
copies before parsing. Malformed markup, parser repairs, nested text and
selector results can change the actual allocation size.

SQLite connections use file-backed temporary storage, disabled database
mapping and helper threads, and enabled cache spilling. Main and temp cache
targets are 1,024 and 512 KiB per connection. Sitemap roots use 512 KiB.
Each response memo adjusts its main cache to 64, 256 or 1,024 pages of 4 KiB.
Apply the policy before creating temp tables. Changing temp storage later
can discard them. Cache targets leave statement memory, sort buffers,
large rows, JSON operations, WAL and OS file cache outside the estimate.

QuickJS search and extraction each use a 64 MiB heap limit and 1 MiB stack
limit. Reserve one slot per enabled regex path for the audit runner, up to
130 MiB together, irrespective of the number of patterns.
Rust conversions and standalone configuration validation lie outside
those reservations. Include codec state, scratch buffers, allocator
retention and kernel file cache when interpreting measured peaks.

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
