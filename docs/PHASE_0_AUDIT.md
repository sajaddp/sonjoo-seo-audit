# Phase 0 architectural acceptance review

**Decision on 2026-12-14 — NO-GO.** Restarting a saved audit can change its
coverage and completion status. Other checkpoints cannot finish or continue
to replay a terminal failure. JSON-LD validation can build large evidence
before admission. Each failure blocks [architectural acceptance](todo.md#phase-0--large-audit-architecture).
The live five-million-page workload is a separate, unverified milestone.

| Scope | Revision |
| --- | --- |
| Baseline | `48ae4e1069a7d512d52cc0a3ceba6183da5f04e5` |
| First change, removing the fixed engine ceiling | `80ffcb64c0a380fb8e29f28584e79f0c28f6a7ff` |
| Reviewed candidate on `perf/large-audit-foundation` | `498383e9e85d00af6f16059e6ca424001aeb6f42` |

A separate AI reviewer with fresh context inspected the candidate read-only
and exercised the production CLI. The coordinating agent independently
repeated the failures and ran the regression checks below. The review
commit adds evidence and a [loopback reproducer](../tests/fixtures/crawl_benchmark/verify_recovery_edges.py).
All source references and results apply to the pinned candidate.

## Corrections awaiting independent review

The following implementation checks cover the fixes after `990a81a`.
The independent verdict applies to the pinned candidate.
Repeat the [recovery checks](#reproduce-the-review) and the ProductGroup
probe on the corrected build before reconsidering acceptance.

| Finding | Correction | Observed on the corrected debug CLI |
| --- | --- | --- |
| A | Replay terminal records through the live host failure logic in commit order. Commit host pacing changes with retries and completed outcomes. | Both runs measured 11 pages with five unfetched, one abandoned host and limited coverage. Restarts immediately before and at the threshold also matched, including a success between failure streaks. |
| B | Keep the decoded inventory lease while remeasuring its current contents. Charge only growth beyond the admitted size. | All 12 pages and the report completed at 512 MiB after interruption at four commits. |
| C | Retire the locked work item on terminal entry validation failure. Keep the checkpoint on interrupted collection and read errors. | Exit codes 2, 0, 0, 0 with cumulative entry GETs 2, 4, 6, 8. |
| D | Share the Product and ProductGroup type list between admission and validation. | At 512 MiB, 1, 32 and 128 ProductGroup occurrences preserved 3,072, 98,304 and 393,216 issues respectively. Both types were refused at JSON-LD evidence admission for 256 occurrences. |

For A and B the interrupted and uninterrupted runs agreed on coverage,
JS findings, exact score, reliability and Link Score. No committed document
was fetched again. Both direct and saved JSON.GZ payloads matched within
each run. The separate 128-page HTTP and five-page rendered restart checks
also passed. The library, transport, Group 2, JSON-LD and memory pressure
suites passed 491 distinct tests. Five opt-in library tests were skipped.
Formatting, Clippy and the pinned Lean checks passed.

The probe in D measured a Sonjoo peak RSS of 53,756 KiB for 256
ProductGroup occurrences. The live sitemap buffer and nested-index gap
risk identified in B still needs independent review. These measurements
do not establish a process memory guarantee.

## Blocking findings and exit criteria

### A. A restart resets the host failure limit

Serve a 200 entry linking to 15 same-origin pages returning HTTP 500.
Use one worker, a single host slot and a 60 ms delay. Kill the saved
audit after seven commits and repeat the command against the same origin.

| Report field | Uninterrupted | Restarted |
| --- | ---: | ---: |
| Measured pages | 11 | 16 |
| Pages not fetched | 5 | 0 |
| Abandoned hosts | 1 | 0 |
| `scoreReliability.crawlScopeLimited` | true | false |
| `completionState` | completed-with-gaps | completed |

The scheduler starts with empty host state in `src/crawler.rs:1665–1672`.
`src/crawl_frontier.rs:370–404` restores pending retries. Completed failures
that counted towards `HOST_FAILURE_LIMIT` at `src/crawler.rs:2093–2098`
no longer count. This leads to five extra requests to a failing host and
changes what users are told about coverage.

**Exit criterion.** Restore the host failure streak, abandonment, retry
pacing and rate-limit summaries consistently with the committed frontier.
Verify identical decisions and coverage on both sides of the threshold,
including success after failures and a pending retry.

### B. A restored sitemap is charged twice

A 12-page fixture advertises one valid URL in an XML sitemap with a 22 MiB
ASCII comment. A clean audit completed at 512 MiB. After a kill at four
commits, all 12 pages committed but two successive resumes exited 2 with
`owned report needs 138151082 additional bytes`. Neither published a report.

`src/crawl_journal.rs:306–329` charges the decoded inventory through
`saved_sitemap_charge` in `src/crawler.rs:1506–1511`. Lines 2336–2338
measure the same inventory into a new reservation while the old one is
still live. Raising the configured budget changes the request key in
`src/crawl_journal.rs:79–85` and cannot resume that checkpoint.

**Exit criterion.** Transfer the live inventory charge, admitting any actual
growth before allocation. Verify publication at the same budget with the
same discovery evidence and no repeated committed requests. Also account
for live XML buffers and accumulated nested-index gaps before final
serialization (`src/sitemap.rs:335–369,966–971`). The reviewer served two long
sitemap URLs pointing repeatedly to one child index. At 2,000 references
the report included 2,000 repeated gaps with a peak of 114,364 KiB.
At 4,000 the run refused admission. This is a risk identified by inspection
and limited probing. No budget overrun was established.

### C. A terminal entry error outlives a successful refresh

On a two-page site, return HTTP 500 for the entry during the first audit,
then serve healthy responses throughout. Repeat normally, run with
`--refresh`, then repeat normally once more. CLI exit codes were 2, 2, 0,
2. Cumulative entry GET counts were 2, 2, 4, 4. Both normal retries reused
the original error without contacting the recovered site.

The engine validates the entry after writing the capture
(`src/engine/runtime.rs:649–656`). A refresh starts separate work.
Receipt cleanup only recognizes a published token
(`src/crawl_journal.rs:79–108,145–159`).

**Exit criterion.** Distinguish a terminally invalid capture from an
interrupted job. Enable a fresh audit after recovery without discarding
valid pending work, breaking a concurrent owner's lock or republishing
a receipt. Confirm that a successful refresh leaves no stale error
selected on the next ordinary run.

### D. ProductGroup offer evidence escapes early admission

`src/rules/group2/schema.rs:154` charges offer expansion for `Product`.
The validator at lines 965–990 also accepts `ProductGroup` and builds three
issue strings for each empty offer and each occurrence of the type.

Serve one HTML document with a JSON-LD object containing `@context` set
to `https://schema.org`, `name` set to `P`, `image` set to `p.png`, an
`offers` array of 1,024 empty objects and an `@type` array repeating the
given type. Use a fresh process for each `audit URL --config sonjoo.toml --no-save --no-render
--categories schema --fail-under 0 --format json.gz --output report.json.gz`
with `crawler.memory_budget_bytes = 536870912` and external links disabled in that file.
Count `details.issues` for `schema-product`. Linux `wait4` recorded the
following Sonjoo process high-water marks.

| Type | Occurrences | Result | Peak RSS (KiB) |
| --- | ---: | --- | ---: |
| ProductGroup | 1 | 3,072 issues | 42,560 |
| ProductGroup | 32 | 98,304 issues | 61,088 |
| ProductGroup | 128 | 393,216 issues | 122,052 |
| ProductGroup | 256 | Refused while charging the finding structure | 182,300 |
| Product | 256 | Refused before JSON-LD evidence expansion | 39,348 |

The late refusal leaves the intermediate strings outside the offer
reservation. These observations establish a gap in accounting. No process
was driven to OOM or observed exceeding 512 MiB in this probe.

**Exit criterion.** Use the same type selection for admission and validation.
Account for simultaneous strings and serialized values with checked arithmetic.
Retain all issues in order when admitted and refuse unsafe expansion early.

## Implementation follow-up

The independent reviewer reassessed all seven areas changed in `88ca777`.
The table distinguishes source inspection from tests on the candidate.
A focused pass applies only to the paths and inputs exercised.

| Original area | Disposition | Evidence and limits |
| --- | --- | --- |
| 1. Saved live recovery | Open | Durable frames, pending work and report receipts survived healthy interruption. Findings A–C block recovery acceptance. |
| 2. Global findings | Supported | The reviewer verified all 63 incoming hreflang conflicts in order on 64 pages and identical direct and saved report digests. The coordinator checked exact values and ordering for six rules covering hreflang, canonical hosts, schema and contacts on 192 pages. All 1,152 rows matched across both exports. |
| 3. Robots | Supported | Two runs across eight origins with 1 MiB policies measured eight eligible seeds each and sent zero blocked requests. A changed policy prevented publication on restart. Restoring it allowed completion. |
| 4. Anchors | Source review only | Iterative resolution, ordered staging and admission before retention in `src/context.rs:841–863`, `src/crawler.rs:863–957` and `src/peers.rs:269–288`. The reviewer did not repeat the long-base stress probe. |
| 5. JSON-LD | Open | Peak RSS for a 512 KiB description at 1, 16 and 64 types was 42,868, 43,048 and 42,308 KiB. Finding D exposes a separate expansion path. |
| 6. Journal admission and scope | Supported for the original cases | Charged incremental decoding, a four-page snapshot retaining depth 5 and ready selector `main`, and rejection of malformed rendered links. Sitemap admission remains open under B. |
| 7. Domain history | Supported | Indexed grouping and streaming inspected. The dashboard returned counts covering 2,000 records on one domain, one older sparse record and two local audits. The reviewer did not repeat the million-record sweep. |

## Acceptance gates

| Gate in [issue 96](https://github.com/sajaddp/sonjoo-seo-audit/issues/96) | Verdict | Basis |
| --- | --- | --- |
| Page budget and unified pipeline | Partial | Verified first commit, default 50 and a saved 64-page audit retaining `maxPages=5000000`. The standalone 10,002-page recovery check crossed the former ceiling. A complete bound across every consumer remains open. |
| Formal verification | Pass within ledger scope | Both reviewers ran the pinned proof and detected a changed process reservation in a scratch copy. |
| Adaptive memory and bounded state | Fail | Findings B and D. Live XML and repeated sitemap gaps also need admission review. |
| Automatic and Custom policy | Partial | The dashboard rejected 2.499 GiB and completed runs requesting 2.5 and 4.25 GiB under a shared 2 GiB ceiling. See [policy validation](CRAWL_BENCHMARK.md#automatic-and-custom-validation) for larger effective budgets and identical-input comparisons. Automatic on a low-memory host and dedicated cgroup measurements remain open. |
| Correctness | Fail | Finding A changes coverage and score reliability. Successful normal-case comparisons cannot establish restart parity. |
| Durability | Fail | Findings A–C. Successful recovery and failure-injection cases are listed below. |
| Practical validation | Partial | Checked prior receipts and reran focused workloads. Final release-scale results and isolated measurements on the corrected revision are outstanding. |
| Independent acceptance | NO-GO | Reassess the corrected commit independently after reproducing the four failures, confirming their fixes and completing the missing validation. |

### Formal scope

Lean 4.19.0 ran with trust level zero. All 13 expected axiom reports passed.
`ledger_limits` uses no axioms, `initial_valid` uses only `propext`, and
the others use `propext`, `Classical.choice` and `Quot.sound`. No `sorryAx`
was reported. The generated Rust matched byte for byte. Substituting zero
for the shared increment in `reserve_pair` failed the comparison.

For a representable ledger limit covering fixed costs, `execution_bound`
preserves `fixed + sum(live leases) = used ≤ effective ≤ limit`.
`target_effective_iff_drained` governs reductions. The reference instance
uses 256 MiB fixed and 2 GiB maximum. The [Lean suite](../proofs/README.md)
connects generated reservation, release and effective-budget arithmetic to
production. The emitter, Rust ownership and synchronization, capacity
estimates, parsers, SQLite, Tokio, allocator, kernel and file cache are
outside this proof. It establishes no unconditional RSS or cgroup limit.

### Recovery and scale evidence

- The candidate's debug CLI completed a 1,000-page HTTP audit at the
  2 GiB reference setting. SQLite passed `quick_check`. All 399,000 findings
  and the full direct and saved JSON.GZ event streams matched. The payload
  event digest was `4ec98280b9dd9767f347b175628dc8f0b9bfb8bda04e631d83aa2d0b060b8853`.
  The audit took 433.89 s wall and 376.72 s CPU (2.30 pages/s). The sampled
  Sonjoo PID high-water mark was 88.84 MiB and sampled workspace peak was
  345.22 MiB, excluding unnamed files. The verifier ran separately. Some
  tests overlapped this debug run, so timings cannot establish a regression.
- At the reference process budget, a forced stop during a 10,002-page
  HTTP crawl left 500 committed pages and 1,756 queued. Committed hashes
  matched on restart with zero repeated committed document GETs.
- A saved 128-page HTTP audit restarted after 43 commits. Both exports
  matched, with 51,072 findings and zero repeated committed document GETs.
- A five-page rendered audit restarted after one commit with no repeated
  committed document GETs. Direct and saved output matched. The uninterrupted
  control agreed on 85 JS findings, evidence, coverage, scores and Link Score.
- A separate SIGINT left five committed observations. Missing frames
  prevented publication. A receipt-insertion failure rolled back the
  publication. Restoring storage enabled a successful retry. Reintroducing
  an already published checkpoint did not duplicate its receipt.
- A 512 MiB run refused a dense HTML page after seven commits. The pending
  page could be retried after serving a smaller response. Two concurrent
  identical requests used distinct locks and published separate receipts.
- Verified the [earlier release receipts](CRAWL_BENCHMARK.md#reference-checks-after-the-seven-corrections)
  for 1,000 and 10,001 HTTP pages and five rendered pages at `88ca777`.
  These yielded 399,000, 3,990,399 and 85 findings. The larger run needed
  3,579,704,502 bytes of workspace. The current review had under 1.5 GiB
  free and did not repeat the release matrix. Standalone crawl recovery
  does not exercise a complete saved audit at that scale.
- The Linux worker had four shared CPUs and a shared 16 GiB cgroup without
  delegation. External browser processes are outside the Sonjoo budget.
  Sonjoo's browser protocol buffers and captures remain in scope. Prior
  isolated results apply to their recorded revisions only.

### Regression checks

The serial all-target run with fixture smoke passed 580 distinct tests,
counting the pressure test's child invocation once. The additional browser
runs passed 11 live integration tests, four browser lifecycle and discovery
tests including 100-page cleanup, and the browser rule-validation test.
This gives 596 distinct Rust tests passed. The opt-in offline PDF test and
release benchmark profile were not run in this review.

Formatting, Clippy with warnings denied, Markdown link checks and
`git diff --check` passed. The first attempt to add browser validation to
an existing artifact directory was rejected by the integrity guard. A full
rerun in a fresh directory passed `--require-complete` on `498383e` with
399 of 399 rules and 2,520 of 2,520 cases. The 950 labeled binary fixtures
gave 516 true positives and 434 true negatives. These counts describe the
fixtures only.

## Reproduce the review

Use Linux with Rust 1.100.1, the [pinned Lean toolchain](../proofs/README.md#reproduce-verification),
Chromium 156 and Python 3 with `ijson==3.4.0.post0`. Run from the review
commit to include the new fixture. The production code is unchanged from
the candidate. Each edge case uses a private Sonjoo home and a loopback
origin. Do not use Python's assertion-disabling optimization flags.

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
cargo test --locked --lib browser::tests -- --ignored --skip pdf_stream --test-threads=1
export SONJOO_VALIDATION_OUTPUT="$(mktemp -d)"
cargo test --locked --test rule_validation -- --include-ignored --test-threads=1
python3 scripts/verify_rule_validation.py --input "$SONJOO_VALIDATION_OUTPUT" --require-complete
export SONJOO_PROCESS_MEMORY_BYTES=2147483648
binary="${CARGO_TARGET_DIR:-target}/debug/sonjoo"
fixture=tests/fixtures/crawl_benchmark
python3 "$fixture/verify_cli_recovery.py" "$binary" --pages 10002 --no-render
python3 "$fixture/verify_audit_recovery.py" "$binary" --pages 128
python3 "$fixture/verify_audit_recovery.py" "$binary" --pages 5 --render
python3 "$fixture/verify_phase_zero.py" --binary "$binary" --pages 1000 --work "$(mktemp -d)/audit"
```

Run these checks individually in the same shell. Each requires correct
recovery and returns nonzero on the reviewed candidate. Compare the observed
fields or error with A–C before attributing any failure to these defects.

```sh
python3 "$fixture/verify_recovery_edges.py" "$binary" host
python3 "$fixture/verify_recovery_edges.py" "$binary" sitemap
python3 "$fixture/verify_recovery_edges.py" "$binary" entry
```
