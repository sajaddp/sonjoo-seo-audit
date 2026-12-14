# Phase 0 architectural acceptance review

**Independent retest on 2026-12-14 — four findings passed.** A separate
AI reviewer with fresh context inspected the fixes read-only and ran the
production CLI on `d9dc4db1ccd3b34a873b51a163fe718b970a82d2`.
The CLI SHA-256 matched the coordinator's build
(`17a816b74b6694490aa3d8306d9ca2542fca5f673c442f25b37f6223cea31617`).

| Finding | Independent observations on the corrected revision |
| --- | --- |
| 1. Sitemap memory | Plain XML and opaque gzip with a 36 MiB comment each completed 12/12 pages at 512 MiB, both uninterrupted and after a restart at four commits. No committed document GET repeated. Coverage, evidence, scores and reliability matched. Direct and saved JSON.GZ payloads agreed within each run. |
| 2. Nested indexes | Clean and resumed runs preserved all 2,000 gaps in order with exact parent and child URLs. With six roots of 36,000 references each and both limits at 512 MiB, two trials peaked at 84,732 and 84,576 KiB RSS. Both stopped at admission with exit 2 after one root and one child GET, before committing a page or inventory or publishing a report. |
| 3. Host delay | The second and third GETs were 5,114 ms apart without interruption, 5,059 ms apart after restarting at the first 429 and 5,062 ms apart after restarting at the second. Six seconds of downtime yielded a 6,066 ms interval. All runs measured both pages. |
| 4. JSON-LD | Product and ProductGroup in direct, array, object and mixed nested graph forms each produced 98,304 ordered issues at 32 repetitions and 393,216 at 128. All eight cases at 256 stopped at JSON-LD evidence admission with exit 2. |

Linux `wait4` measured individual CLI peaks on a shared host. The large
nested-index trials verified controlled refusal. The small runs verified
complete output. With [Task 27](CRAWL_BENCHMARK.md#task-27-isolated-cgroup-validation)
passed, all required Phase 0 validation tasks are complete and ready for
the [final acceptance decision](todo.md#phase-0--large-audit-architecture).

## Evidence before the four fixes

The measurements and line numbers below refer to the earlier candidate.

| Scope | Revision |
| --- | --- |
| Baseline | `48ae4e1069a7d512d52cc0a3ceba6183da5f04e5` |
| First change, removing the fixed engine ceiling | `80ffcb64c0a380fb8e29f28584e79f0c28f6a7ff` |
| Candidate on `perf/large-audit-foundation` | `ab9d5c5a003cf5714c23821bda674a2b4d1a148e` |
| Tested debug CLI SHA-256 | `bdb55d0539ca396f8f32ff04b5eb4a9255db1ff8a265415069ffebb33abf8ac2` |

A separate AI reviewer with fresh context inspected the source read-only
and exercised the production CLI. The coordinator independently checked
the findings, ran the larger nested-index trials and verified the committed
evidence. The reviewer inspected the measurement method and ran a smaller
version of that fixture. This report distinguishes their observations from
the coordinator's measurements. Source references apply to the candidate.

### Independent reassessment of the earlier candidate

| Original reproduction | Result on the candidate |
| --- | --- |
| A. Host abandonment | Both runs measured 11 pages, left five unfetched, listed one abandoned host and reported limited coverage. Restarts at 7, 10 and 11 commits matched. A 19-page case with a successful fourth child also matched at 6, 14 and 15 commits. |
| B. Duplicate Sitemap reservation | At 512 MiB the 12-page audit with a 22 MiB XML comment completed after interruption at four commits. |
| C. Stale entry failure | After a transient HTTP 500, ordinary retry, refresh and another ordinary run succeeded. Exit codes were 2, 0, 0, 0 and cumulative entry GETs were 2, 4, 6, 8. The engine discards terminally invalid work after a successful read in `src/engine/runtime.rs:645–660`. |
| D. ProductGroup offers | Direct ProductGroup inputs with 1, 32 and 128 type occurrences preserved 3,072, 98,304 and 393,216 issues. Both Product and ProductGroup were refused at JSON-LD admission at 256 occurrences. |

For A and B the independent reviewer verified direct and saved JSON.GZ
payload equality within each run. Against uninterrupted controls, coverage,
JS findings, exact score, reliability, rule coverage, Link Score and
completion agreed. No committed document GET was repeated.

## Original failures and retest criteria

### 1. Live and restored Sitemap memory differ

Use case `sitemap` from the [recovery fixture](../tests/fixtures/crawl_benchmark/verify_recovery_edges.py).
Change only the length of the ASCII comment from 22 to 36 MiB. Keep
the 512 MiB run budget and 2 GiB process limit. Repeat with the same XML
compressed as a gzip body without a Content-Encoding header.

| 36 MiB comment | Clean run | Restart after four commits | Second restart |
| --- | --- | --- | --- |
| Plain XML | 12 pages, 114,944 KiB peak RSS | Exit 2, four committed | Exit 2, four committed |
| Gzip body | 12 pages, 119,532 KiB peak RSS | Exit 2, four committed | Exit 2, four committed |

The reviewer measured both forms. The coordinator reproduced the plain
case. A resumed run already reserved 495,190,644 bytes when it requested
44,040,192 bytes for a worker against 536,870,912 bytes. The refusal was
correct for that ledger. Neither retry progressed.

During live discovery the engine retains XML at `src/crawler.rs:2213–2225`
and measures the inventory at line 2361 after workers drain. Recovery
charges the decoded inventory at lines 1536–1539 before worker admission
at line 1792. The restored lease is now reused correctly. The remaining
problem is when the two paths first account for live allocations.

The transport can hold raw bytes and decoded text together
(`src/context_transport.rs:1377–1388,1812–1836`). A gzip body can add a
decoded buffer (`src/sitemap.rs:249–268`). The first valid XML remains
live during later parsing (lines 917–919). Sitemap fetches allow 50 MiB,
whereas the HTTP worker allowance uses the default 10 MiB document size.
This source review identifies simultaneous allocations. It does not infer
a measured peak by summing their individual limits.

**Exit criterion.** Admit transient and retained buffers before growth or
spill them to disk. At the same budget, compare clean and restarted runs
for plain and gzip input, including committed document requests, evidence,
coverage and both exports. Keep the existing size and network checks.

### 2. Repeated nested indexes allocate evidence before admission

`src/sitemap.rs:966–971,1042–1044` appends an owned gap for each occurrence
of a nested index. Each gap copies its parent URL. Indexed locations on
disk do not bound this vector. The final inventory charge comes too late.

The reviewer measured 22,000 nested-index gaps in a committed checkpoint
with two parents and 11,000 references each. The 41,316,000 parent bytes
represented a single child URL. At 1,000 references per parent, all 2,000
gaps survived export.

The coordinator set **both** the process and run limits to 536,870,912
bytes and ran two fresh CLI processes with six parents and 36,000
references per parent. The fixture, observer and verifier ran outside
Sonjoo. Linux `wait4` measured the CLI high-water mark.

| Trial | Peak RSS | Exit | Published report |
| --- | ---: | ---: | --- |
| 1 | 577,988 KiB (564.44 MiB) | 2 | None |
| 2 | 577,012 KiB (563.49 MiB) | 2 | None |

Both peaks exceeded 512 MiB before a controlled `owned report` refusal.
Neither trial reached the observer's 690 MiB RSS or 210-second stop.
The second trial logged six root GETs and one child GET. Streaming the
compressed inventory from SQLite found 216,000 gaps and 405,648,000
parent string bytes. One page was committed. The parent byte count is a
logical payload size, separate from RSS. This is a reduced-budget process
measurement. It establishes neither an isolated cgroup peak nor a violation
at the 2 GiB reference setting.

**Reproduction.** Serve one healthy fixture page. In robots.txt list
six absolute Sitemap URLs on that origin. Each path is a slash, 1,850
ASCII `a` characters, one digit from 0 to 5 and `.xml`. Each root is a
sitemap index with 36,000 identical absolute locations for `/child.xml`,
which returns an empty sitemap index. Use the standard sitemap namespace,
a five-digit loopback port and 1 ms delays. Run the saved audit as in case B
with `--max-pages 1` and the two limits above. Count the occurrences in
`sitemap_discovery.inventory` at row 1 with a gzip reader and the ijson
prefix `item.gaps.item`. Verify the child URL and sum the UTF-8 parent
lengths without collecting the rows.

**Exit criterion.** Preserve order, occurrence counts and provenance
through recovery and export. Use bounded disk storage or admit each
increment before constructing the gap. Recheck the successful small
fixture and monitor peak memory throughout the larger workload.

### 3. The first retry after restart loses the local host delay

Serve two healthy pages and return HTTP 429 with `Retry-After: 1` for the
first two HTML GETs to page two, then HTTP 200. Use the single-worker
settings of case A. Record monotonic times at the server. Interrupt after
`crawl_retries.attempts` reaches the indicated value and resume immediately
with the same origin and home.

| Time from second to third GET | Reviewer | Coordinator |
| --- | ---: | ---: |
| Uninterrupted | 5,066 ms | 5,084 ms |
| Restart after first 429 | 5,040 ms | 5,068 ms |
| Restart after second 429 | 1,005 ms | 1,061 ms |

The server's one-second Retry-After was respected. SQLite recorded two
backoffs and 5,000 ms of extra delay. The scheduler initializes empty
dispatch times at `src/crawler.rs:1687–1699`. Restoring the retry deadline
and delay from `src/crawl_frontier.rs:404–437` leaves `wait_turn` without
the timestamp it needs to apply the local minimum interval.

**Exit criterion.** Preserve the effective next eligible request time,
account for elapsed downtime and respect both server and local limits.
Check restarts before and after the waiting period expires.

### 4. An object-valued JSON-LD graph bypasses early admission

Serve one script whose JSON-LD object has context `https://schema.org`,
name `P`, image `p.png`, 1,024 empty objects in `offers` and an `@type`
array repeating ProductGroup. Test the object directly, as the sole
element of a graph array, and as the value of `@graph` in an outer
object with the same context. Repeat with Product. Run `audit URL
--config sonjoo.toml --no-save --no-render --categories schema
--fail-under 0 --format json.gz --output report.json.gz` in fresh homes
with a 512 MiB run budget, 2 GiB process limit and external links disabled.

The reviewer verified the order of 98,304 issues in the array form at
32 occurrences and early refusal at 256. At 256 occurrences of ProductGroup
in the object form, peak RSS reached 182,316 KiB before refusal at the
finding structure. Product reached 182,868 KiB. The coordinator reproduced
both late refusals. The object form produced all 393,216 issues at 128
ProductGroup occurrences.

`typed_items` in `src/rules/group2/schema.rs:112–124` descends into graph
arrays and excludes the graph key from other recursion. `items_from` in
`src/rules/group2.rs:217–227` also traverses graph objects. The two
consumers now agree on the product type names but visit different nodes.

**Exit criterion.** Match the validator's traversal for graph objects,
arrays and nesting. Admit repeated output before expansion and compare
issue counts and order for all supported shapes.

## Verification scope

| Scope | Status |
| --- | --- |
| Focused corrections | The four findings on `ab9d5c5` passed the independent retest on `d9dc4db`. The checks below describe the earlier candidate. |
| Sitemap regressions | 14 library and 14 transport tests passed. The tests cover the cases selected by the `sitemap` filter. |
| SEO fixtures | All 399 rules validated. All 2,520 cases passed with zero skips, including live browser cases. The labeled sample had 516 true positives and 434 true negatives. These metrics apply only to the fixture set. |
| Formal verification | Lean 4.19.0 with trust level zero passed all 13 axiom checks and the generated Rust byte comparison. Formatting and Clippy with warnings denied passed. |
| Automatic and Custom | [Policy evidence](CRAWL_BENCHMARK.md#automatic-and-custom-validation) covers the input boundary and identical observations across modes. [Task 26](CRAWL_BENCHMARK.md#automatic-on-a-2-gib-linux-vm) passed on `20d45ab` with 2 GiB guest RAM, explicit refusal under pressure, successful retry and 21 committed pages preserved on resume. |
| Isolated cgroup | [Task 27](CRAWL_BENCHMARK.md#task-27-isolated-cgroup-validation) passed on `3536434`. All four workloads preserved report parity without swap or OOM. The 10,001-page audit reached 2 GiB and completed with direct reclaim. |
| Scale and remaining consumers | The [release workloads](CRAWL_BENCHMARK.md#reference-checks-after-the-seven-corrections) and [earlier broader review](https://github.com/sajaddp/sonjoo-seo-audit/blob/990a81a90c4e6425bd28dc16e12895dcb647093c/docs/PHASE_0_AUDIT.md) apply to their respective commits. This focused review did not rerun the full scale matrix or audit every consumer again. The worker had about 1.1 GiB free disk. The earlier 10,001-page run used over 3 GiB. |

The [Lean model](../proofs/README.md) establishes
`fixed + sum(live leases) = used ≤ effective ≤ limit` for representable
limits covering fixed costs. The 2 GiB instance includes 256 MiB fixed.
The emitter, adapter synchronization, buffer lifetimes, allocation estimates,
SQLite, parsers, native allocations, allocator and kernel charges remain
outside the proof. A successful ledger check cannot certify RSS. The
review used four shared CPUs and a shared 16 GiB Linux cgroup without
delegation. External browser processes are outside the Sonjoo budget.

## Reproduce the review

Use `d9dc4db` for the focused retest or `ab9d5c5` to reproduce the failures. Use Linux, Rust 1.100.1, the [pinned Lean toolchain](../proofs/README.md#reproduce-verification),
Chromium 156 and Python 3 with `ijson==3.4.0.post0` and assertions enabled.
Run from the repository root. Each saved audit uses its own private home
and a loopback fixture. Reuse that home and origin across a restart.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export SONJOO_CHROMIUM=/usr/bin/chromium
./proofs/verify.sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --message-format short -- -D warnings
cargo build --locked --bin sonjoo
export SONJOO_VALIDATION_OUTPUT="$(mktemp -d)"
cargo test --locked --test rule_validation -- --include-ignored --test-threads=1
python3 scripts/verify_rule_validation.py --input "$SONJOO_VALIDATION_OUTPUT" --require-complete
export SONJOO_PROCESS_MEMORY_BYTES=2147483648
cargo test --locked --lib sitemap -- --test-threads=1
cargo test --locked --test transport_crawler -- sitemap --test-threads=1
binary="${CARGO_TARGET_DIR:-target}/debug/sonjoo"
fixture=tests/fixtures/crawl_benchmark
for scenario in host entry sitemap; do
  python3 "$fixture/verify_recovery_edges.py" "$binary" "$scenario" || exit 1
done
```

All three commands in the loop should pass. To reproduce finding 1
without changing the checked-in fixture, use a temporary copy. On `d9dc4db` both the control and
resumed run should complete. On `ab9d5c5` the two resume attempts fail.

```sh
scratch="$(mktemp -d)"
sed 's/22 \* 1024 \* 1024/36 * 1024 * 1024/' \
  "$fixture/verify_recovery_edges.py" > "$scratch/large.py"
PYTHONPATH="$PWD/$fixture" python3 "$scratch/large.py" "$binary" sitemap
```

For findings 2–4 use the fixture inputs and measurements specified above.
Use a fresh process for each observation. The 512 MiB process override
applies to the large nested-index trials. The independent retest also
used it for the small nested-index recovery and export comparison.
