# Sonjoo crawl benchmark

Sonjoo's benchmark suite measures the production crawler, rule analysis,
reporting, and journal recovery against deterministic websites served on
loopback. See the [Linux HTTP benchmark](METHODOLOGY.md#http-benchmark-on-linux)
for verified crawl and audit times, memory usage and raw measurements.

The engine accepts explicit positive page budgets. Set
`SONJOO_BENCH_SCALE_PAGES` to override the `scale` profile's default of
10,000 pages across all three workloads. The mixed fixture needs at least
eight pages. The verification scripts take `--pages` directly. Larger
counts retain the same time, disk and memory safeguards by default. The fixture and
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

## Audit Studio interactions on 50,000 saved URLs

Use an isolated workspace and the release binary. The healthy fixture and
core checks reproduce the dashboard workload without timing crawl or export.
Start the fixture in one terminal and use its printed origin in another.

```sh
python3 tests/fixtures/crawl_benchmark/generator.py serve healthy 50000
```

```sh
cargo build --locked --release --bin sonjoo
work=$(mktemp -d)
export SONJOO_HOME="$work/home"
cat > "$work/sonjoo.toml" <<'EOF'
[crawler]
concurrency = 20
per_host_concurrency = 5
delay_ms = 0
per_host_delay_ms = 0
[external_links]
enabled = false
EOF
target/release/sonjoo audit "${ORIGIN:?Set ORIGIN to the fixture origin}/" \
  --max-pages 50000 --crawl --no-render --save --no-discover-sitemaps \
  --config "$work/sonjoo.toml" --categories core --fail-under 0 \
  --format json.gz -o "$work/report.json.gz"
target/release/sonjoo serve --port 19466 --no-open
```

Once the audit is saved, stop the fixture. With the dashboard running,
use Node 24 and a local Chromium installation in a third terminal.

```sh
npm ci --prefix tests/browser
BASE_URL=http://127.0.0.1:19466 CHROMIUM_PATH="$(command -v chromium)" \
  node tests/browser/inventory-benchmark.mjs > inventory.csv
```

The script checks the expected URL windows and counts at 100 rows per page.
It records one warm-up and ten sequential rounds in a 1440 × 900 viewport.
`elapsedMs` starts at navigation for the summary and at the triggering input
for interactions. It includes the search delay and allows two animation
frames after the expected DOM change. This approximates visible readiness.
`apiMs` is the corresponding browser resource duration, including transfer.
Exclude the warm-up when comparing medians. Keep the same build profile,
machine and fixture across comparisons. Stop the dashboard and remove the
temporary workspace when finished.

### Reference results

[Raw timings](inventory-benchmark.csv) from one saved crawl on shared Linux
x86-64 (AMD EPYC 9V74, 4 CPU quota, 16 GiB cgroup, Automatic memory,
Rust 1.100.1, Chromium 156.0.8078.79, Playwright 1.57.0). Each column
shows the median in milliseconds across ten runs after warm-up. The
baseline was rerun on this dataset with `6cbf721`. The next columns
show cumulative changes for sorting (`76b214c`), filters (`835e5af`) and
search. The first four CSV columns contain the final run in the script's
output format. The remaining columns contain the three earlier runs.

| Interaction | Baseline | After sorting | After filters | Final | Final API |
| --- | ---: | ---: | ---: | ---: | ---: |
| Open summary | 265.0 | 327.5 | 295.2 | 277.0 | 95.8 |
| Open Pages | 197.2 | 185.4 | 179.5 | 181.4 | 50.9 |
| Next page, default URL order | 115.9 | 122.9 | 115.3 | 111.7 | 48.9 |
| Jump to row 25,000 | 152.8 | 153.0 | 140.3 | 145.3 | 70.3 |
| Jump to row 50,000 | 174.2 | 171.4 | 161.8 | 160.8 | 90.0 |
| Inspect the last URL | 194.4 | 184.2 | 193.6 | 185.8 | 104.2 |
| Search for `/article/49999` | 950.4 | 924.8 | 943.5 | 367.4 | 101.2 |
| Clear search | 330.8 | 334.9 | 327.2 | 112.7 | 49.2 |
| Filter by `/article/` (12,500 URLs) | 761.2 | 714.0 | 109.8 | 110.5 | 65.2 |
| Next filtered page | 718.9 | 725.1 | 134.8 | 127.6 | 66.4 |
| Filter by missing title (one URL) | 701.8 | 709.4 | 121.1 | 117.8 | 73.0 |
| Clear filters | 118.1 | 113.2 | 112.0 | 112.8 | 49.5 |
| Sort by title, ascending | 1,539.0 | 127.6 | 120.9 | 112.5 | 53.0 |
| Sort by title, descending | 1,419.8 | 114.8 | 113.2 | 111.7 | 55.8 |
| Next page, descending titles | 1,444.7 | 125.0 | 111.5 | 118.5 | 53.3 |

The saved index stores sort keys and filter values alongside the report.
Only the requested window needs full row decoding for supported queries.
Search matches literal substrings in each field using Unicode lowercasing.
Typing includes a 220 ms delay. Clearing the search skips that delay.
Regex, extraction, discovery source and HTTP status class filters still
use the original evidence scan.

The index added 30.2 MiB to this database. The first summary load on
the previous format took 9.21 s while rebuilding the dashboard projection
once (the sorting run's warm-up). New audits build the keys when saved.
These figures describe one local fixture and are not CI thresholds.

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

The verifier normally stops the CLI at 10,000 MiB of workspace files or
1,500 seconds. The [50,000-page audit](METHODOLOGY.md#http-benchmark-on-linux) used
`--disk-mib 20480 --timeout-seconds 3600` for that run only.
The 8,192 MiB process RSS safeguard and Sonjoo's Automatic memory management
remained in effect. Verification needs additional time and disk space to
export the saved report.

These results apply only to the sampled workloads.

### Near-duplicate comparison

The crawl groups identical shingle sets, then streams earlier matches from the
32 MinHash bands across all directories. One machine word per distinct cohort
marks pairs already seen for the current page. Signatures, shingles and accepted
matches use the existing temporary SQLite store. The index is dropped with the
crawl, including on cancellation. Cancellation is checked between pages and
every 1,024 bucket hits.

Dense buckets can still take quadratic time. The audit stops before exceeding
1.25 billion unique candidate comparisons or storing more than five million
matching cohort pairs (stored in both directions). When a budget stops the
scan, the result is unmeasured. `evaluatedPairs` counts finished comparisons
and `unevaluatedPairsAtLeast` is a lower bound because enumeration stops early.
If storage fills, the final comparison counts as evaluated and
`unretainedMatches` records its unsaved result. Completed runs above five
million candidates include the exact comparison
count in the finding. The verification receipt summarizes these counts once
per crawl rather than summing the same count across all pages. The 50,000-page
HTTP audit requires a measured result on every page and more than five million
completed comparisons for verification. The original 1.8.0 run did not meet
this additional requirement.

On Linux, commit `46e0432937811b32080eac4875ae1136db1bf5d1` ran the
50,000-page HTTP audit above with Automatic memory, no rendering, a 20,480 MiB
workspace guard and a 3,600 s timeout. The saved SQLite results contained
50,000 measured pages, zero unmeasured pages and `complete: true` throughout.
The rule evaluated **63,346,320** distinct candidate pairs across the crawl,
above the previous five-million limit.

| CLI wall time | Peak process RSS | Peak workspace | HTTP requests |
| ---: | ---: | ---: | ---: |
| 1,414.55 s | 90.0 MiB | 17,066.7 MiB | 200,013 |

This is a coverage check on a shared runner with concurrent build and test
work. The timing includes saving and exporting the audit, excludes independent
verification and should not be used to infer a speedup over the 1.8.0 run.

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

## Automatic and Custom validation

Use Linux and the Python environment from [audit verification](#audit-verification)
with the stock loopback fixture. The verifier reads a single capture and
starts fresh CLI processes with separate homes. The two Custom settings use the byte values
produced by the dashboard. Run from the repository root.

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

To test an oversized reservation with a saved-page reader, load an HTML comment containing
`floor((process_limit - 256 MiB - 0.5 MiB) / 520)` repeated `<` characters
through `crawl_store::load_value`. Keep it live while starting two stored
five-page analyses with title and H1 checks, one Automatic and one at
2.5 GiB. Test shared limits of 512 MiB, 2 GiB and 4 GiB. Drop the reader and
compare both audits with the baseline. The parser estimate deliberately
charges possible markup inside comments.

## Isolated Linux measurements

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
set to 536870912 in `[crawler]`. Check for exit code 2, an insufficient
browser evidence memory error and a pending URL with zero committed pages.
Remove the console traffic, insert a link to
`/rendered-only` through JavaScript and run `sonjoo crawl --resume ID`.
Verify that the resumed crawl commits the page once, retains the browser
measurements and records the new link in both `crawlRenderedLinks` and the frontier.

**Offline PDF.** Run with the normal sandbox and local file permissions.

```sh
export SONJOO_CHROMIUM=/usr/bin/chromium
"$SONJOO_CHROMIUM" --version
cargo test --locked --lib browser::tests::pdf_stream_prints_local_html_without_network_requests -- --ignored --exact --nocapture --test-threads=1
```

Check the streamed PDF header and end marker. The test also requires
that the image and script probes receive no network requests.

### Saved PDF export

Use Linux with Python 3.11 or later, psutil, Poppler's pdftotext and a local
Chromium executable. Set SONJOO_CHROMIUM to the actual browser binary.
Build both revisions with the same release profile. Run the PDF driver with
the baseline first and give both runs the same new work directory.

```sh
work=$(mktemp -d)
driver=tests/fixtures/crawl_benchmark/pdf.py
python3 -B "$driver" /path/to/baseline/sonjoo "$work/seed" > "$work/before.jsonl"
python3 -B "$driver" /path/to/candidate/sonjoo "$work/seed" > "$work/after.jsonl"
cargo test --locked --lib browser::tests::pdf_ -- --ignored --test-threads=1
```

The driver saves one 1,000-page healthy fixture and copies its database for
each fresh Dashboard process. It alternates Client and Branded exports three
times each. The server high-water mark covers startup, reading saved evidence,
preparing private HTML, rendering requests, stream decoding, temporary files
and sending the response. The driver also samples simultaneous resident
memory of Sonjoo and helpers with a 5 ms sleep between samples. It skips the
external browser executable and its entire subtree. Sampling can miss peaks.
The driver, download destination and subsequent PDF text checks are outside
the server process tree. These RSS measurements exclude filesystem cache
outside resident mappings and cannot establish a memory limit.

The driver checks pagination, nonempty text, correct cover branding and
renderer exit. The Rust tests cover network isolation, cancellation during
output and a broken writer. Discard the temporary workspace after review.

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
