# Sonjoo Crawl Benchmark Lab — Large-Scale Crawl Benchmark Specification

Status: Proposed (P1; local performance and scalability)
Scope: Crawl collection, rule analysis, persistence, reporting and recovery
Related: [Independent Rule Validation](RULE_VALIDATION.md), [Roadmap](todo.md)

## 1. Objective

Build a reproducible, repository-local benchmark suite that measures the
capacity, correctness, resource consumption and stability of Sonjoo on
large websites. Establish evidence-based performance baselines and detect
regressions across releases.

Use deterministic synthetic websites served locally. The benchmark must
exercise Sonjoo's actual production crawler and audit pipeline, not a mock
crawler or an alternative implementation. No live websites, external SEO
tools, third-party APIs, credentials, cloud services or new production
dependencies are required. Reuse the existing Rust, Python and optional
Chromium test infrastructure.

Keep heavyweight benchmarks out of normal development test runs. Do not
claim superiority over other crawlers or performance on arbitrary public
websites based solely on these local workloads.

## 2. Current architecture and known limits

Inspect the current main branch before implementation. The initial baseline
contains the following relevant components:

- `src/crawler.rs`: discovery, frontier, robots handling, retries, concurrency,
  cancellation, crawl records and resume snapshots.
- `src/engine.rs` and `src/engine/runtime.rs`: validated audit options,
  production page collection and analysis. Use
  `collect_pages_configured`, `analyze_contexts_configured` and
  `audit_configured` as appropriate.
- `src/crawl_store.rs` and `src/storage.rs`: crawl snapshots and audit
  persistence. Existing snapshots are not proof of durable large-scale
  frontier recovery.
- `src/main.rs`, `src/config.rs`, `src/server.rs`: CLI, configuration and
  dashboard/API contracts.
- `tests/network_support/mod.rs`, `tests/fixtures/sites.py`,
  `tests/fixtures/browser_sites.py`, `tests/browser_live.rs`,
  `tests/transport_crawler.rs`: existing local test infrastructure.
- `.github/workflows/checks.yml`: existing mandatory checks.

At specification time, engine and configuration validation cap a crawl at
10,000 pages, the dashboard API caps it at 1,000, list mode caps seed URLs
at 1,000, and CLI page-limit arguments use `u16`. The engine also limits
concurrency to 20. These are real constraints, not benchmark failures.

Do not bypass these limits by calling lower-level functions and then claim
the corresponding workload is supported by the product. Verify limits at
the relevant entry points and report unsupported tiers as `blocked`,
with the exact constraint. Keep any optional internal diagnostic result
clearly separate from supported production measurements.

Before attempting supported 50,000- or 100,000-page runs, deliberately review
page-limit types and validation, memory growth, persistent frontier design,
storage/reporting bounds, CLI/API/UI contracts and safety. The existing
disk-backed resumable-crawl roadmap item is a prerequisite for claiming
durable large-scale recovery. Do not implement unrelated architectural
changes as part of benchmark scaffolding or merely raise numeric limits.

## 3. Deliverables and repository layout

```text
tests/
  crawl_benchmark.rs
  fixtures/
    crawl_benchmark/
      README.md
      generator.py
      scenarios.json
scripts/
  compare_crawl_benchmarks.py
docs/
  CRAWL_BENCHMARK.md
target/
  crawl-benchmark/
    <run-id>/
      results.json
      summary.md
      diagnostics/
```

Use this layout unless existing test conventions justify consolidation.
The Python generator and comparison utility must use the standard library
unless a clearly justified test-only dependency is approved. Share existing
fixture helpers where practical. Do not add fixture assets to the production
binary. Do not commit generated sites, large reports or raw benchmark logs.
Keep compact, versioned reference baselines under test fixtures only when
their methodology and machine profile are documented.

## 4. Deterministic website generator

Implement a loopback-only HTTP fixture server that serves pages on demand
from a versioned scenario and seed. The same seed, scenario version and
parameters must reproduce the same graph, content, expected statuses and
fault locations. Do not pre-generate 100,000 HTML files or hold a second
copy of the entire site in fixture-server memory.

Use stable URL IDs and generate realistic site sections (home, category,
listing/pagination, article and product pages). Configure:

- Number of eligible pages, graph depth, fan-out, internal links per page,
  cross-links, duplicate discovery paths and cycles.
- Response body sizes and content variability, representative metadata,
  assets and structured data.
- Robots rules, sitemap discovery, redirects, query variations, canonical
  targets and deliberately excluded or orphaned pages.
- Deterministic HTTP 404/410, temporary 429/503, Retry-After, slow responses
  and malformed resources in explicitly named fault scenarios.
- Optional local JavaScript rendering, mobile variants and asset requests.

For each scenario, provide an independently derived oracle of expected
eligible/discovered URLs, terminal outcomes, link sources, canonical targets
and applicable seeded defects. Derive it from the generator's scenario
definition, not from Sonjoo's results. Keep the generator's oracle separate
from the crawler's discovery logic. Assert small known graphs by hand to
validate the generator and oracle themselves.

Bind to an ephemeral loopback port with an explicit readiness handshake,
bounded requests, deterministic cleanup and local assets only. Support the
necessary concurrency without unbounded thread creation or request logging.
Collect aggregate request counts and enough per-URL request history to
verify deduplication and recovery; bound storage overhead.

## 5. Workload matrix

### 5.1 HTML crawl tiers

| Eligible HTML pages | Tier | Intended use |
| ---: | --- | --- |
| 100 | Smoke | Fast correctness and harness sanity check |
| 1,000 | Baseline | First meaningful throughput/resource baseline |
| 10,000 | Scale | Current engine/CLI upper-bound validation |
| 50,000 | Stress | Expanded capacity after product support is implemented |
| 100,000 | Capacity | Explicit opt-in architecture stress test after support |

Page counts refer to unique eligible HTML pages; separately report redirect,
error, resource, excluded and sitemap request counts. The fixture definition
must make the requested number of eligible pages reachable through the
configured discovery mode and give sufficient crawl budget for any additional
terminal URL records. Validate the production budget semantics; do not
silently treat a page-limit stop as a complete crawl.

The 50,000 and 100,000 tiers must be defined by the harness even when blocked
by current product limits. Do not count them as successful or available
until the normal production path completes them. The dashboard's existing
limit is independently reported; a CLI result does not establish dashboard
support.

### 5.2 Scenario profiles

| Profile | Required behavior |
| --- | --- |
| Healthy graph | All eligible pages reachable; no unexpected failures |
| Discovery complexity | Deep/wide graphs, cycles, repeated links, sitemap-only discoveries, URL filtering and known orphan candidates |
| Mixed failures | Predictable status codes, redirects, throttling, retries, blocked URLs and timeouts |
| Resource-heavy | Larger HTML, link density, images, CSS and JavaScript; bounded memory and reporting behavior |
| Recovery | Stop at a defined checkpoint and resume without losing completed work |
| Rendered | Local JS-created content/links, actual Chromium collection and measurable render outcomes |

Avoid an exhaustive cross-product of every scenario, size, concurrency and
mode. Require a healthy and a mixed/discovery workload at the 1,000- and
10,000-page tiers; add larger and recovery workloads deliberately.
Version the scenario definitions and document exact parameters.

### 5.3 Separate measurement modes

- **Collection:** actual production HTTP crawl and context construction;
  include robots, sitemap and network work performed by that path.
- **Analysis:** rule execution and site-wide aggregation on a collected
  crawl; measure any additional network requests and report generation.
- **End-to-end audit:** actual production audit, including collection,
  analysis, persistence and selected export(s). A collection-only result
  is not an audit-performance claim.
- **Rendered crawl/audit:** real Chromium, with rendering enabled and
  failures reported. Start with 100 and 1,000 eligible pages; larger
  rendered tiers are opt-in after a safe baseline is established.
- **Recovery:** checkpoint, stop, reopen, resume and final correctness check.

For full audit mode, use all default built-in rules where applicable.
Explicitly label any reduced-rule profile and report its enabled categories,
rule IDs/count and measured/unmeasured outcomes. Never compare a full audit
to a reduced-rule run as if the work were equivalent.

## 6. Measurement protocol

Build with `--release --locked`. Compile once, outside the timed region.
Run each measured configuration in a fresh Sonjoo child process with an
isolated temporary working directory and `SONJOO_HOME`. Start the fixture
server and verify readiness before timing; stop and clean up all processes
on success, failure or timeout. Measure the fixture server separately from
Sonjoo. Include Chromium descendants in the rendered resource accounting.

Where phase-level timing requires in-process instrumentation, use the
existing production engine entry points in an isolated benchmark worker and
identify the entry path in the report. Do not time test setup, fixture
generation, compilation or result comparison as crawl performance.
Separately record collection, analysis/aggregation, storage/export and
end-to-end elapsed times; do not derive end-to-end figures by adding
unrelated measurements or double-count overlapping work.

Use two clearly labeled crawl policy profiles:

- **Local throughput:** zero artificial crawl delay where the production
  configuration permits it, fixture-only scope, explicit bounded
  concurrency/per-host limits and robots enforcement.
- **Production-default policy:** effective normal configuration, including
  politeness delays, concurrency caps and retry behavior.

Only use zero delays for the isolated fixture. Never change production
defaults, bypass robots/SSRF protections or remove safeguards to improve a
benchmark number. Ensure all HTTP and browser traffic stays inside the
fixture environment. Explicitly disable unrelated remote integrations and
record any local rule probes performed.

Sweep supported concurrency values (e.g. 1, 3, 10, 20) on the 1,000-page
baseline; report effective per-host concurrency and delay. Choose and pin
a representative configuration for each larger tier. Use a warm-up run
followed by at least three measured runs for a published baseline; smoke
runs may use one measurement. Report median, minimum, maximum and
individual runs. Report per-request p95 latency only when sufficient
observations exist; do not call the p95 of three run times a reliable
tail-latency estimate.

Separate fresh-cache runs from explicitly warm-cache runs. Control Sonjoo
storage/cache state, browser lifecycle, seed, fixture version, configuration,
machine and workload. Do not describe a fresh application cache as a
guaranteed cold OS cache. Record CPU, logical cores, RAM, OS/architecture,
Rust/toolchain, build profile, Sonjoo commit, Chromium version, fixture
version, effective config, scenario seed and runner resource limits.

Calibrate fixture-server capacity with the same response mix and target
concurrency, record its CPU/latency/throughput and identify saturation.
Treat a generator-limited result as inconclusive for crawler throughput,
rather than as a measured Sonjoo capacity limit. Do not subtract fixture
latency from real elapsed time.

Use explicit wall-clock, memory and disk budgets for every tier. Define
budgets in the scenario/runner configuration before executing it; abort
safely on breach and report the exact reason and partial coverage. Do not
automatically attempt large tiers on an undersized machine.

## 7. Metrics and correctness gates

For each run report:

| Metric | Definition |
| --- | --- |
| Unique pages/sec | Successfully collected unique eligible HTML pages divided by measured collection wall time |
| Requests/sec | HTTP requests divided by the corresponding measured interval; includes retries/resources when relevant |
| Elapsed time | Collection, analysis, persistence/export and total wall time, with explicit measurement scope |
| Peak memory | Peak RSS of the Sonjoo process tree under a documented sampling/accounting method; report units and sampling interval |
| CPU | User/system CPU time and average utilization with a documented core normalization |
| Storage | Peak/final isolated workspace size and persisted snapshot/report size |
| Discovery coverage | Expected eligible URL set recovered divided by independently expected eligible URL set |
| Errors and retries | Expected and unexpected terminal failures, retry counts, render failures, missing records, and timeout reasons |
| Recovery | Checkpoint cost, resume time, retained completed records, duplicate completed-page fetches and final coverage |

Use a platform-appropriate, tested resource sampler. On Linux, process
accounting may use `/proc` and available OS timing facilities; clearly
document the actual collection method. For other platforms, provide a
verified equivalent or report unsupported metrics as unavailable. Do not
pretend that parent RSS is total browser memory, summing per-process peaks
is a simultaneous process-tree peak, or sampled RSS is an exact peak.
Record fixture/benchmark-driver resources separately. Required baseline
metrics must be available on the reference benchmark platform.

Compare the actual URL and terminal-outcome sets with the fixture oracle.
Assert exact coverage for complete supported scenarios, no unexpected
missing or duplicate final records, correct exclusion/robots decisions,
expected redirects/errors and correct broken-link sources. Distinguish
logical terminal page records from legitimate repeated network requests
(HEAD/GET, redirects, retries, render asset loads and rule probes).
Record request duplication by method, purpose and URL where needed.

Verify representative known technical findings and their evidence during
end-to-end runs. Reuse the independent rule-validation contracts rather than
reimplementing all 398 rule tests here. Check that persisted crawl records
and exported results remain readable and reflect the same completed scope.

An exit code of zero is not sufficient. A run may be:

- `passed`: all required correctness assertions, completion criteria and
  resource budgets pass; required measurements are present.
- `failed`: a known correctness mismatch, crash, timeout, exceeded budget,
  unexpected partial result or required measurement failure.
- `blocked`: a known product limit, missing required capability or
  unsupported platform prevents execution.
- `inconclusive`: a fixture bottleneck, noisy environment or invalid
  measurement prevents a reliable performance comparison.

Report all outcomes, including incomplete or failed attempts. Never present
only successful runs or silently exclude slow runs from a baseline.

## 8. Recovery and persistence benchmark

At the current supported scale, exercise the existing graceful snapshot and
resume mechanism through supported production paths. Start a deterministic
crawl, stop after a defined number of completed URLs (or a documented
deadline), persist its state, terminate the process, and reopen/resume in
a fresh process with the same scope and effective settings.

Use a stable fixture origin across both phases. Verify that completed
records and pending frontier entries survive, final URL/status/link
inventory matches an uninterrupted control run, and completed page
collection is not unnecessarily repeated. Allow explicitly documented
in-flight retry/recovery behavior and independent rule/asset probes.
Validate that incomplete runs are not reported as fully crawled.

When the existing disk-backed-frontier roadmap item is implemented, add
durability scenarios above 1,000 URLs, including controlled interruption
during persistence, restart after abnormal process termination and recovery
from a partially written checkpoint. Define the durable commit boundary;
only require retention of work that has actually been committed. Verify
that in-flight work can be retried without duplicate final records or
corruption. Keep graceful recovery distinct from crash recovery in reports.

If any recovery mode is currently unsupported, mark it blocked, link the
roadmap dependency and measure it after implementation. Never fake
persistence by retaining the prior in-memory process state.

## 9. Developer commands and artifacts

The following are required interfaces after implementation, not existing
commands. Use an ignored Rust integration-test target and an explicit
benchmark profile selected by a test-only environment variable.

```sh
# Fast fixture and benchmark-harness correctness smoke
cargo test --locked --test crawl_benchmark

# Release-mode 1,000-page baseline (HTML)
SONJOO_BENCH_PROFILE=baseline \
  cargo test --release --locked --test crawl_benchmark -- \
  --ignored --nocapture --test-threads=1

# Supported 10,000-page scale tier
SONJOO_BENCH_PROFILE=scale \
  cargo test --release --locked --test crawl_benchmark -- \
  --ignored --nocapture --test-threads=1

# Rendered workload
SONJOO_CHROMIUM=/path/to/chromium SONJOO_BENCH_PROFILE=rendered \
  cargo test --release --locked --test crawl_benchmark -- \
  --ignored --nocapture --test-threads=1

# Explicit large-tier opt-in, after capacity support and preflight checks
SONJOO_BENCH_PROFILE=stress \
  cargo test --release --locked --test crawl_benchmark -- \
  --ignored --nocapture --test-threads=1
SONJOO_BENCH_PROFILE=capacity \
  cargo test --release --locked --test crawl_benchmark -- \
  --ignored --nocapture --test-threads=1

# Compare matching versioned benchmark runs
python3 scripts/compare_crawl_benchmarks.py \
  --baseline path/to/baseline/results.json \
  --candidate path/to/candidate/results.json
```

Define the profile-to-scenario mapping explicitly. The ignored target must
require a named valid profile (or use a documented safe baseline); never
launch every stress tier implicitly. Add a dedicated recovery profile.
Allow an optional `SONJOO_BENCH_OUTPUT` directory, defaulting to a unique
run directory under `target/crawl-benchmark/`.

Write versioned machine-readable JSON plus a concise Markdown summary.
Include the full measurement context, per-run raw metrics, correctness
checks, repeated-run statistics, status, missing capability or failure
reason, and relative diagnostics paths. Write results even when a measured
run fails; use atomic publication and no private audit data.

## 10. Baselines and regression policy

Establish the first measured baseline on a documented reference machine.
Do not invent a universal pages/sec or RAM target before measurement.
Once the baseline exists, approve per-profile performance/resource budgets
and regression tolerances. Store the baseline's commit, fixture version,
configuration and environment fingerprint with its metrics.

The comparison utility must refuse or flag incomparable runs (different
scenario, seed, size, mode, policy, build, environment or selected rules).
Show absolute and relative changes in median throughput, elapsed time,
peak memory, CPU, storage and correctness. Keep baseline and candidate runs
independent; do not overwrite historical results or automatically accept
regressions.

For comparable controlled environments, fail the performance gate when
an approved threshold is exceeded consistently under the defined repeated-run
protocol. Correctness regressions must always fail. Investigate noisy or
fixture-limited measurements before declaring a performance regression.
Changing a budget or baseline requires an explicit documented rationale;
do not weaken tests to make a build pass.

## 11. CI and release integration

Keep existing format, Clippy, unit, integration and Chromium checks.
Run only lightweight generator/oracle and small-crawl smoke cases as part
of the normal mandatory Rust test workflow. Keep heavyweight benchmark
tests explicitly ignored by default.

Provide a separate opt-in GitHub Actions benchmark workflow with selectable
profiles, bounded timeouts, isolated storage and uploaded JSON/Markdown
artifacts even on failure. Start with baseline/scale on a suitable runner.
Gate large tiers behind explicit capability and resource preflight checks.
Use a stable dedicated runner for enforceable performance comparisons;
shared hosted runners can provide informative measurements, not an
unqualified wall-time regression gate. Do not add paid services or require
third-party credentials.

A release performance summary must disclose the largest successfully
completed tested crawl in each mode and identify untested, blocked or
inconclusive tiers. Do not equate the largest tested crawl with a proven
absolute limit, or advertise 100,000-page support before that production
path is validated.

## 12. Implementation milestones and acceptance

1. **Inventory and fixture pilot:** verify current limits; implement the
   deterministic generator, independent oracle and small smoke suite.
   Deliberately inject a wrong expectation to verify that the harness
   fails, and verify safe cleanup on failure.
2. **Measurement harness:** run the production pipeline in isolated
   release-mode workers; implement phase timing, process-tree resource
   measurement, preflight limits and versioned result artifacts. Establish
   the 1,000-page baseline.
3. **Supported-scale validation:** execute 1,000- and 10,000-page HTML
   healthy/mixed workloads, full audits and rendered baselines. Investigate
   bottlenecks and correctness issues; fix confirmed defects in scoped
   changes with regression tests. Document any failed or blocked workload.
4. **Recovery and expanded capacity:** benchmark existing supported recovery;
   complete and validate durable recovery in conjunction with the existing
   frontier roadmap item. Only after production support and preflight,
   execute 50,000- and 100,000-page tiers. Preserve failed attempts and
   report limitations rather than bypassing safety or capacity checks.
5. **Regression infrastructure:** implement comparable-run analysis, approve
   budgets from actual measurements, add the optional benchmark workflow
   and document repeatable commands. Independently review the oracle,
   resource accounting, run completeness and conclusions.

The P1 benchmark-infrastructure milestone is complete only when the
harness, oracle, smoke suite, result schema, comparison tooling and CI
integration are implemented; required supported-scale and rendered
baselines have successful reproducible measurements; and existing checks
remain green. All remaining blocked capacity or recovery work must stay
visible as open roadmap items with exact reasons. Never mark those
capabilities complete on the strength of the benchmark infrastructure
alone. Document measured results and limitations before updating the
roadmap checkbox or publishing performance claims.
