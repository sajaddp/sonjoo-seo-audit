# Rust migration validation for issue #99

The baseline is `f9134a4`, the branch point before the edition and dependency
updates. The candidate is `0e2ba2b`. Its production Rust sources, manifests
and proof are identical to `62f6df3`. Both versions used locked Release builds
with Rust 1.100.1. The two lockfiles deliberately differ, so the repository's
same-lockfile regression gate cannot issue a verdict on this upgrade.
The comparisons below are descriptive.

## Reservations and browser lifetime

[Lean verification](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/49748195328)
checked all 13 axiom reports with Lean 4.19.0 at trust level zero. The
generated arithmetic matched `src/resource/arithmetic.rs` byte for byte.
Review of the adapter found paired updates under the run and process
locks, with separate stack and page leases for reusable workers.
The [correspondence notes](../../proofs/README.md#production-correspondence-and-boundaries)
describe the trust boundary. The proof bounds live reservations. Allocation
estimates and kernel charges require independent measurement.

All eight resource tests, the dashboard limit test and the concurrent
memory-pressure test passed. Both binaries replayed one 64-page capture
under Automatic, a 2 GiB process limit, a 512 MiB process limit, Custom
2.5 and 4.25 GiB, and Custom 4.25 GiB constrained by a 512 MiB process
limit. All twelve saved reports had the same normalized digest after the
verifier removed volatile identifiers, timestamps and the random probe
suffix. Each had 25,536 distinct page/rule pairs, 254 links and the
expected missing title.

Chrome for Testing 143.0.7499.4 completed 100 sequential renders in one
session in 85.991 s. The test inspected the context list after every page
and found it empty each time. The browser PID disappeared on session drop.
Main browser RSS was 123,236 KiB before the first page, 185,876 KiB after
page 10 and 184,852 KiB after page 100. This short run cannot establish a
bound on long-running browser memory.

```sh
cargo test --locked --lib hundred_page_browser_contexts_and_process_are_cleaned \
  -- --ignored --nocapture --test-threads=1
```

## Matched local workloads

Linux x86-64, AMD EPYC 9V74, a four-CPU quota and 16 GiB cgroup memory
limit. Each release CLI used a fresh workspace and a 2 GiB **reservation**
ceiling. The fixture and verifier ran outside the timed CLI. The HTTP
fixture used 250 pages with all 399 rules. The rendered fixture used five
pages with the 17 JavaScript rules. Each version had a warm-up and four
measured runs per fixture. Execution order alternated between versions.
Times include crawling, analysis, persistence and gzip export.

| Metric (median) | HTTP base | HTTP candidate | Render base | Render candidate |
| --- | ---: | ---: | ---: | ---: |
| Wall time (s) | 7.505 | 5.213 | 2.771 | 2.878 |
| CPU including reaped children (s) | 6.617 | 4.628 | 1.937 | 1.927 |
| Sampled audit PID high-water RSS (MiB) | 62.02 | 65.09 | 46.58 | 47.44 |
| Sampled process tree RSS (MiB) | 54.32 | 57.59 | 1,705.45 | 1,721.30 |
| Peak logical workspace (MiB) | 70.45 | 46.71 | 0.274 | 0.274 |
| Final logical workspace (MiB) | 44.62 | 44.60 | 0.274 | 0.274 |

Tree RSS includes browser descendants and can double-count shared pages.
The 100 ms tree sampler can miss short peaks recorded by the kernel for the
audit PID. Workspace sizes exclude unnamed files and OS caches. The HTTP
wall-time ranges were 7.04–8.46 s and 5.04–6.20 s respectively. The
[follow-up](#automatic-memory-follow-up) investigates the 4.9%
increase in HTTP audit RSS. Render wall times
overlapped (2.75–3.02 s and 2.84–2.95 s). These short runs do not establish
a consistent rendering slowdown.

Every saved export matched its direct report. Across runs, page, rule and
status matched for all 99,750 HTTP rows and all 85 rendered rows. Live
HTTP scores and scoring roles varied for `perf-response-time` and
`technical-timeout`. Both treat zero milliseconds as unmeasured and
positive response times as measured. The fixed capture above controls for
those timing changes.

### Library workload boundary

The 1,000-record healthy and mixed `phases` benchmarks call
`analyze_contexts_configured`, which materializes the full JSON value.
With the process reservation ceiling fixed at 2 GiB, **both versions**
rejected the next 256 KiB owned-report reservation in each warm-up and
all three measured attempts per scenario. The runs failed admission
before finishing the report. The reserved estimate and resident memory
are different quantities.

With Automatic, the same library workloads completed and passed their
inventory and title checks. The healthy fixture reached its calibration
limit on both builds, so its throughput comparison is inconclusive.
The mixed fixture covered 996 eligible pages out of 1,000 terminal records
on both builds. Its median worker time was 38.31 s and 27.71 s. Live rule
measurement counts varied even within each build. The standard comparator
rejects these phase comparisons on both the lockfile and rule coverage.
For the separate resource-heavy collection case under the 2 GiB ceiling,
median collection throughput was 1,272 and 1,668 pages/s. The ranges
overlap. No timing gate was changed.

The production CLI streams its saved reports. A separate local run on the
same healthy 1,000-page fixture completed under the 2 GiB reservation policy
in both builds. All 399,000 page/rule statuses matched. Scores or roles
differed on 479 URLs for each of the two timing rules. SQLite integrity,
URL coverage, the seeded title defect and the saved/exported report digest
passed for each binary.

## Reproduction

Use the [audit verifier](../CRAWL_BENCHMARK.md#audit-verification) with
`SONJOO_PROCESS_MEMORY_BYTES=2147483648`, `--pages 250` or `--pages 1000`
for HTTP and `--mode render --pages 5` for the rendered sample. Use a new
work directory for every run. The local browser used the repository's CI
no-sandbox setting on loopback fixtures. The isolated reference run uses
the browser sandbox. Run the [memory policy replay](../CRAWL_BENCHMARK.md)
against the same 64-page capture for both binaries.

## Kernel-enforced reference run

[Run 49748836709](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/49748836709)
measured both locked builds on one Ubuntu 24.04 x86-64 runner with Rust
1.100.1 and Google Chrome 158.0.8127.88. Each case used a fresh cgroup
with a 2 GiB maximum and zero permitted swap. The application group
includes Sonjoo helpers and file-cache charges. Browser processes and
the observer used separate groups. Each cell shows **base → candidate**.
Wall time covers the audit. CPU and kernel peak include the saved export.

| Workload | Wall (s) | App CPU (s) | App group peak (MiB) | Peak workspace (MiB) | Findings per run |
| --- | ---: | ---: | ---: | ---: | ---: |
| 5 rendered | 10.114 → 2.451 | 0.153 → 0.119 | 27.63 → 28.45 | 0.27 → 0.27 | 85 |
| 5 rendered, 512 MiB worker budget | 4.281 → 4.249 | 0.120 → 0.113 | 13.08 → 12.67 | 0.27 → 0.27 | 85 |
| 1,000 HTTP | 17.638 → 13.505 | 18.386 → 14.580 | 410.47 → 413.10 | 344.93 → 290.64 | 399,000 |
| 10,001 HTTP | 200.454 → 157.981 | 195.115 → 155.917 | 2,048 → 2,048 | 3,412.39 → 3,411.46 | 3,990,399 |

All eight checks verified the URL set, SQLite integrity and saved/exported
results. No swap, OOM, OOM kill or process-placement violations were
recorded. Only the largest runs hit the limit. The kernel reported 4,883
and 3,197 max events. At the first observed event the candidate had
1,944.66 MiB of file cache, 42.85 MiB anonymous and 59.83 MiB kernel memory.
Final logical workspace was 1,779.28 → 1,778.97 MiB. The sampled audit
PID high-water RSS was 70.20 → 71.56 MiB. Each workload ran once per
build. These figures document capacity under pressure. Use the repeated
local measurements for timing trends.

To repeat, select the [reference profile](../CRAWL_BENCHMARK.md#isolated-linux-measurements)
on the branch. The measured artifact was `crawl-benchmark-reference`,
SHA-256 `d9af5acda98feb28099246737ff3ca554cd97c34a6218f3043a6b77fe95f038f`.

## Automatic memory follow-up

The 250-page HTTP fixture reached its peak RSS while saving. The writer
buffered up to 8 MiB of JSON before switching to gzip. It now counts bytes
as it writes the temporary findings and starts gzip immediately when
those findings alone exceed the buffer limit. Smaller reports can still
switch to gzip during serialization. Automatic and Custom budgets are
unchanged.

The HTTP and browser timers now preserve fractional milliseconds. A
positive sample below one millisecond can no longer become the zero
sentinel for unavailable evidence. The scoring thresholds are unchanged.

To repeat the local workloads above with Automatic, unset
`SONJOO_PROCESS_MEMORY_BYTES` and use a fresh workspace for every run.
Warm up each binary once per fixture, then alternate which binary runs
first. The HTTP comparison uses the previous branch tip (`092d32b`) to
isolate the latest changes. The rendered comparison uses the original
base (`f9134a4`) to revisit the earlier timing difference.

Across four measured HTTP pairs, median audit PID high-water RSS fell
from 65.01 to 57.78 MiB (11.1%). Median wall time fell from 5.754 to
5.299 seconds. Both were lower in every pair. The previous binary marked
188–350 of the 500 timing observations per run as unmeasured. The new
binary measured all 500 each time. All 99,750 page/rule statuses matched
across builds. The new scores and scoring roles were stable across runs.

Across ten measured five-page render pairs, median wall time went from
3.070 to 3.086 seconds (+0.5%). The new build was slower in seven pairs.
The ranges overlapped (2.663–3.452 and 2.856–4.044 seconds). Median CPU
time including children rose from 2.145 to 2.296 seconds (+7.0%) and
median audit PID high-water RSS from 47.23 to 48.42 MiB. These short
runs do not establish a repeatable 3.8% wall-time regression. All 85
rendered outcomes matched across runs. SQLite integrity and saved/exported
report checks passed in both workloads, including warm-ups.
