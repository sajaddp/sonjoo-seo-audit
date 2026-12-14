# Phase 0 architectural acceptance review

**Decision on 2026-12-14 — NO-GO.** Live audits lack a durable restart
point. Some production consumers still accumulate data across pages, and
some single-page operations allocate beyond their reservations. Each of
these findings blocks [architectural acceptance](todo.md#phase-0--large-audit-architecture).
Five-million-page capacity remains a separate, untested milestone.

| Scope | Revision |
| --- | --- |
| Baseline | `48ae4e1069a7d512d52cc0a3ceba6183da5f04e5` |
| First change, removing the fixed engine ceiling | `80ffcb64c0a380fb8e29f28584e79f0c28f6a7ff` |
| Reviewed candidate on `perf/large-audit-foundation` | `2e812d98b57fe7071b4a520d2e43d7953ab9fd81` |

A separate AI reviewer with fresh context performed a read-only source
review and returned NO-GO. The coordinating agent ran the checks and
small probes below and additionally identified the domain history issue.
Source locations refer to the candidate. This review assesses the current
contract, including gaps that predate the branch. It makes no claim of
human approval or complete coverage.

## Blocking findings and exit criteria

### 1. Live audit recovery

`audit --crawl --save` uses temporary capture files and selects the spooled
mode with no journal. See `src/engine/runtime.rs:311–323,565–618`,
`src/engine/pipeline.rs:188–195` and `src/crawler.rs:1158–1202`.
A standalone crawl snapshot omits full rendered documents and assets.
Stored analysis skips live peer construction and Link Score
(`src/crawler.rs:2484–2523`, `src/engine/runtime.rs:761–762,1174–1181`).

**Reproduced.** Serve the healthy 128-page loopback fixture in a fresh
Sonjoo home. Set concurrency and per-host concurrency to one, both delays
to 10 ms and external link checks off. Run `audit URL --crawl --save
--no-render --max-pages 128 --no-discover-sitemaps --categories js
--fail-under 0 --format json.gz --output audit.json.gz`. Kill the CLI
after 40 distinct fixture page GETs and repeat with the same home and
origin. No recoverable journal remained. The successful second run
requested all 40 URLs again. GETs establish observed work only. This
probe cannot establish that any of those pages had committed.

**Require** durable captures with atomic observation and frontier commits
in the production path. Compare a fresh-process restart against an
uninterrupted rendered audit, including coverage, evidence, scores and
both exports. Repeat after cancellation, resource exhaustion and write
failure. No committed page may be lost, duplicated or fetched again.

### 2. Global findings grow with the number of pages

**Source review.** In `src/rules/group1.rs:4966–4986,5141–5215` the
incoming hreflang index feeds a map, vector and JSON array of all codes
for one target. One distinct code per referring page defeats the bound
even with a fixed sample per code. Canonical host strings are joined and
copied at lines 5413–5480. Schema and contact conflicts are collected
in `src/rules/group2/schema.rs:1476–1613` and
`src/rules/group2/eeat.rs:1283–1329`. Site results can also be retained
and cloned by `src/context.rs:584–597`. The fixed rule allowance at
`src/engine/runtime.rs:930–932` cannot bound these structures.

**Require** indexed, ordered evidence through serialization and saved
readers. Increase distinct codes, hosts and conflicting identities at a
fixed budget. Verify bounded working memory, exact counts, tie order,
samples and complete direct and saved output.

### 3. Robots policies accumulate across origins

`src/crawler.rs:1537–1573,1694,2297–2314` retains bodies and matchers for
all list origins before worker admission and passes bodies to spool
metadata. The 1,000-seed limit and default 10 MiB response limit permit
256 origins with 9 MiB each, or 2,304 MiB in bodies alone. This is a
static size calculation. No out-of-memory run was attempted.

**Measured.** Call `collect_spooled_audit` once per fresh process with
validated list seeds on distinct loopback ports, one worker, a 512 MiB
budget, no rendering or sitemap discovery, and the same tiny HTML.
Pad an allow-all robots comment to the sizes below. Read Linux
`/proc/self/status` after collection, before checking each stored body
via `page_at`.

| Origins | Bytes per policy | VmRSS in KiB |
| ---: | ---: | ---: |
| 64 | 64 | 24,516 |
| 8 | 1,048,576 | 36,740 |
| 32 | 1,048,576 | 68,836 |
| 64 | 1,048,576 | 114,820 |

**Require** disk-backed policy bodies and a byte-budgeted matcher cache.
Charge parsing and copies before allocation. Verify exact decisions and
evidence under concurrent access at both budget endpoints.

### 4. Link resolution can amplify one page

**Source review.** The HTML estimate uses the response URL length
(`src/resource.rs:92–130`, `src/context.rs:632–638`). Resolution uses
the actual base. Sonjoo collects the resolved rendered anchors before
checking URL length and deduplicating (`src/context.rs:836–854`,
`src/crawler.rs:845–899`). Raw anchors also enter a map and JSON vector
at `src/engine/runtime.rs:796–804`. A long base multiplies storage for
each short relative link. This allocation belongs to Sonjoo.

**Require** incremental resolution with admission before retention and
disk-backed ordering and deduplication. Check long and changing bases,
repeated links, invalid targets, document order and follow precedence.

### 5. JSON-LD nodes are copied for each type

`src/rules/group2.rs:162–193` and `src/rules/group2/schema.rs:110–137`
clone whole nodes per type before summary limits apply. Memory for a
large field scales with field length times type count.

**Measured.** Run fresh HTTP-only CLI audits with `--categories schema
--no-save --no-render --fail-under 0 --json`, external checks off, and
a 512 MiB budget. Use one JSON-LD object with a 512 KiB ASCII description
and an array of distinct type strings. With 1, 16 and 64 types, Linux
`wait4` reported peak RSS of 42,004, 56,716 and 106,420 KiB respectively.
All exited successfully. These process measurements and the robots
samples show growth. Neither measures the ledger or a cgroup peak.

**Require** shared or borrowed nodes with charged parsing and consumer
copies. Check nested and multi-type nodes for identical findings and
evidence at reduced memory.

### 6. Journal admission and evidence integrity

**Source review.** `src/crawl_journal.rs:311–360,476–522` decodes whole
rows before admission. The 64 MiB decoded limit for compressed rows
does not apply to text. Restore clones fields before charging HTML and
silently converts invalid present `crawlRenderedLinks` to absence
(`src/crawler.rs:770–829,1501–1516`).

**Reproduced separately.** In a copy of the 64-page snapshot set
`nativeOptions.measureCwv=true`, top-level `maxDepth=5` without a nested
depth fallback and a top-level `renderingProfile` with `readySelector`
set to `main`. Run `load_spooled_with_config` and `StoredCrawl::analyze`
for JS. Both top-level fields were absent from the returned run header.
The snapshot field selection in `src/crawl_store.rs:783–805` drops them
before `src/engine/runtime.rs:1109–1127` can restore comparison scope.

**Require** admission before decoding text and compressed rows, explicit
errors for invalid present evidence and round-trip scope equality.
Verify under pressure and interruption with hashes of committed records.

### 7. Saved domain history is truncated and materialized

**Source review.** `GET /api/domains` calls `Store::domains` in
`src/storage.rs:1124–1185`. It collects up to one million completed
summaries, groups them in memory and builds the output vector. Older
records can disappear from counts and entire domains can be omitted.
The limit applies to saved audits. No million-record run was performed.

**Require** indexed counts and latest records, bounded sparkline queries
and streamed or paged output. Include an older sparse domain and verify
complete counts and stable ordering across page boundaries.

## Candidate verification

- **Passed** formatting, Clippy with warnings denied and the serial
  all-target suite with fixture smoke enabled. The suite passed 572
  tests with zero failures and 18 initially ignored. Separate runs passed
  11 live browser tests, four browser lifecycle and discovery tests
  (including the 100-page run) and the browser rule suite. In total,
  588 Rust tests passed, zero failed and two remained unexecuted
  (offline PDF and the opt-in release benchmark).
- **Passed** all 2,520 labeled cases for 399 rule contracts, including
  144 browser cases. These cases are part of the Rust tests above.
- **Passed** the 64-page stored replay against the retained baseline
  output with external links off and 512 MiB configured. All 25,536
  finding rows, order and other fields matched after excluding only
  the root timestamp and 64 random missing-page URL suffixes.
- **Passed** a fresh five-page rendered fixture with 512 MiB configured,
  85 findings across 17 JS rules, SQLite integrity and matching direct
  and saved JSON.GZ event streams. This run took 10.70 seconds.
- **Passed** the standalone HTTP `crawl --resume` forced-stop check.
  At restart 511 pages were committed and 1,740 queued. All committed
  payload hashes matched with zero repeated completed-page GETs.
  All 10,002 pages completed. See finding 1 for the distinct audit path.
- **Passed** [Lean verification](../proofs/README.md) with 4.19.0 at
  trust level zero. All 12 axiom reports passed, with only `propext`,
  `Classical.choice` and `Quot.sound` in the union. Generated Rust
  matched byte for byte. In a scratch copy the check rejected a changed
  process reservation in `reserve_pair`, as expected.

The proof bounds fixed bytes plus live reservations by the effective
budget, capped at 2 GiB. Lower targets take effect when reservations
drain sufficiently. The generator, Rust adapter, synchronization,
coverage of allocations and lease lifetimes remain trusted. Allocator,
SQLite, Tokio, parser and OS behavior are outside the theorem. It does
not prove peak RSS, cgroup charges, recovery or report equivalence.

**CPU contention.** Both strict extraction and selector checks passed
serially. The [stress evidence](CRAWL_BENCHMARK.md#cpu-contention)
includes 11 explicit timeouts among 192 extraction attempts in the
heavier shared-CPU case. Preserve those failures and deadlines. The
review found no reason to require an adaptive CPU scheduler for this
gate. Reopen this decision if isolated failures recur or a missed
measurement produces a false finding.

**Earlier evidence only.** The [isolated rerun](CRAWL_BENCHMARK.md#isolated-pressure-rerun-2026-12-14)
tested `aee82e5`. The 10,001-page HTTP group reached the hard 2 GiB
limit with substantial file-cache reclaim and no OOM or swap. External
browser processes were separate. These data cannot establish an
unconstrained peak or validate the candidate under a dedicated cgroup.
This worker lacked cgroup delegation. The full 1,000-, 10,000- and
10,001-page audits, offline PDF, CPU stress matrix, release benchmark
and remote CI were not rerun here. Repeat the affected checks on the
corrected candidate before independent reassessment.

## Reproduce the standard checks

Use Linux, the pinned Lean toolchain and the Python environment in the
[benchmark instructions](CRAWL_BENCHMARK.md#phase-0-practical-checks).
This review used Rust 1.100.1, Chromium 156 and debug builds without
debug symbols. Choose a fresh working directory for the rendered run.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export SONJOO_CHROMIUM=/usr/bin/chromium
export RUST_TEST_THREADS=1 SONJOO_BENCH_FIXTURE_SMOKE=1
./proofs/verify.sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --message-format short -- -D warnings
cargo build --locked --bin sonjoo
cargo test --locked --all-targets --no-fail-fast -- --test-threads=1
cargo test --locked --test browser_live -- --ignored --test-threads=1
cargo test --locked --lib --test rule_validation --no-fail-fast -- \
  --ignored --skip pdf_stream_prints_local_html_without_network_requests --test-threads=1
binary="${CARGO_TARGET_DIR:-target}/debug/sonjoo"
python3 tests/fixtures/crawl_benchmark/verify_cli_recovery.py "$binary" --pages 10002 --no-render
python3 tests/fixtures/crawl_benchmark/verify_phase_zero.py --binary "$binary" \
  --pages 5 --mode render --worker-budget-bytes 536870912 --work "$(mktemp -d)/render"
```

## Implementation follow-up

The corrections in `88ca777a45f4fdf2bb7b94c2fa8bef6101edf7b7` start from
`026b1f80d447bed455ead0ac6d83f7355c77db12`. The following is implementation
evidence. The independent decision above remains in force pending a new
review of the corrected candidate.

| Finding | Change | Focused evidence |
| --- | --- | --- |
| 1. Live recovery | Sync compressed captures and commit references with observations and pending work. Rebuild indexes in a fresh process. Publish a private receipt in the same transaction as the report. | [Saved audit restart](CRAWL_BENCHMARK.md#saved-audit-recovery) with 128 HTTP pages and five rendered pages. |
| 2. Global findings | Spill ordered fragments to SQLite beyond an 8 KiB inline allowance. Preserve the full message and details through live and saved serialization. | Distinct hreflang, host, schema and contact conflicts across 16, 96 and 192 pages. Direct and saved categories and summaries agreed for 96, 576 and 1,152 rows. |
| 3. Robots | Store policy bodies by origin on disk. Reserve parsing, retained evidence and readback. Retain the entry and one secondary matcher plus in-flight references. | With 1 MiB per policy, RSS after collecting 8, 32 and 64 origins was 25,880, 25,860 and 25,684 KiB. Concurrent readback passed at 512 MiB and 2 GiB. |
| 4. Anchors | Resolve one link at a time and stage eligible links in order. Charge retained discovery data. | With a 64 KiB base and 64, 10,000 and 40,000 short anchors, one eligible link survived each time. Peak RSS was 18,396, 21,716 and 32,132 KiB. |
| 5. JSON-LD | Borrow typed nodes and reserve space for parsing and repeated output. | With the same 512 KiB description and 1, 16 and 64 types, peak RSS was 43,536, 42,828 and 43,420 KiB. A 4 MiB field and 600 types preserved order. Excessive expansion failed explicitly. |
| 6. Journal | Read TEXT and compressed records incrementally under admission. Reject malformed link evidence and restore depth and rendering scope. | The 64-page snapshot retained both fields through stored analysis. Tests cover invalid evidence, mixed storage, pressure and transaction failure. |
| 7. History | Stream domain summaries in one read transaction with indexed counts, latest rows and bounded sparklines. | A local probe counted all 1,000,001 completed records including a sparse site. A second probe streamed 20,001 distinct summaries. |

The focused size sweeps were local development probes on Linux during
implementation. They used individual processes and included any embedded
fixture server. RSS and high-water readings do not measure cgroup charges.
A very large single field can still require explicit admission by a reader.
Parser and matcher estimates, SQLite, OS behavior, recovery, serialization
and SEO semantics remain outside the [Lean proof](../proofs/README.md).

### Recovery and quality

On the corrected debug build, the HTTP restart found 42 committed pages.
The rendered restart found one. Neither re-requested any committed document.
The 51,072 HTTP findings and 85 JS findings survived complete direct and
saved export checks. The rendered control agreed on all JS findings,
evidence, coverage, scores and Link Score. An early control exposed a
session-dependent browser request for a missing favicon. The comparison
fixture now serves the icon. No finding is excluded from that comparison.

Two concurrent 32-page CLI runs with identical settings acquired separate
locks and published two complete reports with distinct receipts. Additional
32-page loopback probes exercised the following failure cases.

- SIGINT left four committed observations. Removing the frame file
  prevented publication. Restoring it allowed the crawl to continue.
- A SQLite trigger aborted receipt insertion. All 32 captures remained,
  with zero committed reports, findings or receipts. After removing the
  trigger, the same request saved successfully. Reinstating a copy of the
  published checkpoint did not duplicate its token.
- At 512 MiB a response with 530,000 line breaks failed HTML admission
  after seven commits. The URL stayed pending. Serving a smaller response
  allowed all 32 pages to finish. Changing robots policy on restart also
  blocked publication until the original policy was restored.

On identical recorded observations the 64-page baseline comparison
matched all 25,536 findings in order and the rest of the report, excluding
only the root timestamp and 64 random missing-page suffixes. The independent
measurement of peak usage in a dedicated cgroup and the five-million-page
live run remain outstanding for this revision.

### Verification on the corrected candidate

- The final serial all-target run with fixture smoke passed 578 tests.
  Separate runs passed 16 of the 18 opt-in tests, giving 594 distinct
  passes. The offline PDF test and the optional release benchmark profile
  were not run here. Remote CI and independent reassessment are pending.
- The rule validation artifact for `88ca777` passed
  `scripts/verify_rule_validation.py --require-complete` with 399 of 399
  contracts validated and 2,520 of 2,520 cases passed. The 950 labeled
  binary cases had 516 true positives and 434 true negatives. These
  measurements describe the local fixtures only.
- The standalone 10,002-page HTTP recovery check stopped with 532
  committed and 1,828 queued. All committed hashes matched after restart
  and no committed document was requested again.
- Formatting, Clippy with warnings denied and the pinned Lean 4.19.0
  verification passed. All 13 axiom reports passed, including the
  parameterized bound and its 2 GiB instance. Generated arithmetic
  matched Rust byte for byte.
- The first pressure test stopped at robots response admission before
  reaching worker admission. The [updated check](CRAWL_BENCHMARK.md#concurrent-memory-pressure)
  verifies both refusals three times each, then exercises successful
  recovery, parallel saves and concurrent downloads.
- While compiling and running other checks, two extraction tests failed
  (one reported a time limit at page 1,381). Two live browser tests also
  failed, one during setup and one on the cookie initialization assertion.
  A rendered restart attempt missed the required page count. The full
  library, all 11 live browser checks, the four browser lifecycle and
  discovery tests and the rendered comparison passed in separate runs
  with unchanged deadlines. Contention remains relevant when interpreting
  a single run. No definitive cause was established for the cookie failure.
- The release build repeated both saved-audit restart probes with 43
  committed HTTP pages and one committed rendered page. Both passed
  without duplicate document requests. The rendered control agreed.
