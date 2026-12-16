# Adaptive audit reservations

`AdaptiveMemory.lean` defines the production reservation arithmetic and the
invariant on a budget ledger’s live leases. For a ledger with a fixed
byte limit `B` satisfying `fixed ≤ B < 2^64`, every modeled execution obeys

```text
fixed + sum(live leases) = used ≤ effective ≤ B
effective = max(used, target)
```

The target can change during an execution. A lower target immediately
restricts new admissions while existing owners retain their reservations.

## Memory policy and the 2 GiB reference

Lean verifies the parameterized ledger and its 2 GiB reference instance.
The [memory policy](../docs/todo.md#memory-policy) defaults to Automatic,
which can use additional available RAM. The Audit page accepts a Custom
maximum starting at 2.5 GiB. This input minimum is independent of the theorem.

Set `SONJOO_PROCESS_MEMORY_BYTES=2147483648` to reproduce the reference
ceiling for all operations in one process. The generated arithmetic accepts
a boundary argument, and the same proof covers different run and process
limits. Selecting those limits from system measurements, validating user
input and accounting for real allocations require separate review. The
proof does not certify a process peak or workload capacity.

## Reproduce verification

Install [Elan](https://lean-lang.org/install/) and run from a clean checkout.
`proofs/lean-toolchain` selects Lean 4.19.0.

```sh
./proofs/verify.sh
cargo test --locked --lib resource::
```

The verifier checks the installed Lean version against the pin, runs Lean with trust level zero, treats warnings as errors, checks
all principal theorem axiom reports, and regenerates the production arithmetic
in a temporary directory. It compares the result byte-for-byte with
`src/resource/arithmetic.rs`. To update generated code after changing the model,
run the following from the repository root.

```sh
(cd proofs && lean --trust=0 --run AdaptiveMemory.lean ../src/resource/arithmetic.rs)
./proofs/verify.sh
```

## Theorems

- `ledger_limits` checks the infrastructure allowance fits the ceiling and
  the reference ceiling equals 2³¹ bytes. Both constants are generated from Lean.
  This checks the configured numbers, not actual infrastructure consumption.
- `reserve_exact` grants a reservation exactly when `used + bytes ≤ target`.
  The Rust guard checks the difference first. `accepted_addition_fits` proves
  that the successful sum fits in a `u64` for any representable target.
- `reserve_pair_exact` returns both updated totals exactly when the same
  increment fits both the local and shared targets. A failure returns
  no totals to publish. The generated Rust function uses the checked
  `reserve` operation for each total.
- `release_exact` subtracts bytes only if the result covers fixed costs.
  `admitted_release_exists` proves that releasing any one owned entry subtracts
  exactly that entry, leaving the sum of the remaining entries and fixed costs.
- `release_pair_exact` returns both decremented totals exactly when both
  fixed allowances survive the release. `paired_release_exists` proves
  the resulting totals equal the fixed costs plus the respective remaining
  leases when the same charge is owned in both valid ledgers.
- `initial_valid`, `step_preserves`, and `execution_bound` establish that the
  sum of live reservations and fixed bytes always equals `used`, and that
  `used ≤ effective ≤ B` for any finite sequence of admissions, rejections,
  releases, increases to a live lease, transfers, or target changes. The
  model has no page-count parameter. A transfer preserves the multiset of
  live lease sizes. Growth replaces exactly one owned entry by that entry
  plus the admitted increment. Trimming a lease releases only the excess
  after remeasurement, preserving the charge for the retained bytes.
  Sitemap discovery uses this transition when temporary decoder buffers
  are gone and the XML string remains live.
- `reference_execution_bound` specializes `execution_bound` to the generated
  256 MiB infrastructure allowance and 2 GiB ceiling for any starting target.
- `target_effective_iff_drained` proves that a pending lower target becomes the
  effective budget when outstanding reservations and fixed costs fit within it.

Of the thirteen reported theorems, `ledger_limits` uses no axioms and
`initial_valid` uses only `propext`. The other eleven report Lean's `propext`,
`Classical.choice` and `Quot.sound`. Verification rejects `sorryAx` and
unexpected axiom reports.

## Production correspondence and boundaries

Charon and Aeneas translate Rust through an intermediate representation.
The hax project also provides a Lean backend. Aeneas
documents current limits for concurrent and unsafe Rust. Those limits cover the
mutex, scoped threads, and channel handoff in the scheduler. The reservation
kernel needs only integer comparisons and arithmetic, so its Lean expressions
generate Rust directly. This keeps verification on the repository's existing
Lean pin and adds no Rust runtime dependency. [Aeneas limits](https://github.com/AeneasVerif/aeneas#targeted-subset-and-current-limitations) · [hax Lean backend](https://github.com/cryspen/hax#backends)

The Lean evaluator and Rust generator consume the same expressions and guard
specifications. Production calls the generated `reserve_pair`, `release_pair`
and `effective` functions in `src/resource.rs`. For both paired operations,
`Guarded.pair` evaluates the local guard followed by the process guard.
The trusted emitter translates this sequence to two Rust calls with
early return on failure. The Rust adapter locks the run ledger before
the process ledger, computes both results before writing either one,
and releases both outstanding charges on drop. Growing an existing reservation
checks the new lease size before committing the increment. The invariant
applies separately to each ledger. Agreement across mutexes, pairing of
releases, and correspondence between a live buffer and its lease depend on
Rust code review and tests. The model treats ownership moves as a change
in ordering of live entries. The adapter, generator backend, Rust compiler,
synchronization and unwind behavior remain trusted.

The crawler sizes its channel for a start and a terminal event per worker,
using the smallest of configured concurrency, budgeted worker capacity and
four I/O workers per available CPU. A reusable worker keeps its own 2 MiB
stack lease from thread creation through exit, including idle time. The
coordinator reserves the remaining page allowance before dispatch. A new
worker needs both leases. If stack admission fails, dropping the pending
page lease releases its charge. When no jobs are active and admission
fails, the coordinator can retire extra idle workers and retry.
On normal completion the worker moves the non-cloneable page lease into
the terminal event. The coordinator holds it through synchronous processing.
On unwind the worker drops its local state and signals failure so the
coordinator can stop without committing the interrupted observation.
The receiver drops before scoped threads join on early exit. This behavior
is tested with cancellation and an injected panic in the renderer.

```sh
cargo test --locked --lib crawler::journal_render_tests
```

The crawl outcome, page spool, inventory metadata and HTML staging structs
declare their retained leases after the buffers they cover. Rust drops
fields in declaration order. Recheck that order when changing the structs.

Without an explicit `crawler.memory_budget_bytes`, Automatic uses the
platform's addressable byte range as the local ceiling. An explicit byte
budget must fit `usize` and be at least 512 MiB. The same validation applies
to the optional process ceiling read once from `SONJOO_PROCESS_MEMORY_BYTES`.
Each run includes the 256 MiB infrastructure allowance. The shared ledger
counts it once across all runs and readers.

On demand, at most once per 250 ms, the process samples available memory.
Linux takes the smaller of host `MemAvailable` and visible cgroup v2
headroom under `memory.high` and `memory.max`, treating inactive file pages
as reclaimable. macOS estimates free and inactive pages. Windows reports
available physical memory. The sampler leaves the larger of 128 MiB and
one eighth of the estimate unused. The fallback target is 512 MiB.
If the resulting target falls below 512 MiB, new admissions stop. Each run
also respects its own ceiling. The address range, headroom estimate,
cache targets and concurrency policy are outside the proof.

Worker admission charges a
transport and stack allowance, plus an allowance for Sonjoo's protocol buffers
and captured responses when rendering is enabled. During a reduction, live work can
finish and the ledger stops granting requests that would exceed the new target.
If the scheduler has pending work and cannot admit even one worker, it returns
`resource-exhausted`. A journal-backed crawl retains its committed work.

In the built-in renderer, `CaptureMemory` charges decoded protocol messages
against the worker's ledger before JSON parsing. Its page allowance accumulates
across desktop and mobile captures. It follows the result through the worker
channel and the page context until evidence is spooled or dropped. Sequential
PDF chunks, script sources and stylesheet texts reuse a high-water reservation.
Interleaved messages get a separate charge before retention. Failure stops
admission even if an optional probe handles its own errors. Standalone printing,
probing and rendering reserve a worker against the shared process limit.
The JSON cost estimator, WebSocket implementation, event lifetimes and caller
ownership of returned values are outside the arithmetic proof.

The same arithmetic applies to collection, external checks, capture and peer
decoding, per-page rule and scoring work, Link Score, Explorer staging,
finding readers and writers, HTML staging, persistence and JSON export.
Capture leases move into restored contexts. When a parsed peer outlives
its text, the lease moves into the returned document or context. Snapshot
metadata stays charged to the page spool. Probe trees use temporary leases.
The audit reserves heap and stack allowances for each concurrently usable
QuickJS regex runtime. Finding readers hold a lease based on
the largest encoded row in their category. An explicit request to expand a
large indexed URL list gets a separate reservation. The streaming JSON
writer visits those URLs directly. Owned JSON, retained group samples and
record readers estimate the cost of encoded bytes and structural tokens
outside quoted strings. HTML admission estimates node growth, attribute
slots and URL resolution costs. The [parser and native memory review](../docs/CRAWL_BENCHMARK.md#parser-and-native-memory)
describes the measurements and unverified allocations. Neither estimate
is a formal allocation bound. The generated
operations do not establish that an estimate covers every allocation or that
a caller releases a delivered value before requesting another.

The ledger measures reserved bytes. Allocator capacity, process RSS and
cgroup charges such as file cache require independent measurement.
The proof does not bound Tokio, SQLite, parser or allocator overhead,
browser messages retained outside a worker, or the data retained during
collection, global rule evaluation, scoring and reporting. The
[isolated measurements](../docs/CRAWL_BENCHMARK.md#isolated-linux-measurements)
cover Sonjoo and its helpers, including browser communication. External
browser processes and their children run outside the measured group.

## Capture metadata accounting

The investigation for [#101](https://github.com/sajaddp/sonjoo-seo-audit/issues/101)
confirmed a gap in the ledger. `PageSpool::entry` decoded an owned metadata
row before `read` reserved space for the body and evidence. Those sizes
did not account for variable-length sitemap data, robots text or redirects.
This finding alone does not establish that the process exceeded a RAM limit.

In [the page spool](../src/engine/pipeline.rs), `index_page` records a
`JsonCost` estimate alongside each row in the temporary SQLite index.
`entry` reserves that amount before selecting the BLOB. A read grows the
same lease and transfers it to the restored context. The
[crawler](../src/crawler.rs) holds the lease through checkpoint and
observation writes. Replay tracks the last successfully indexed end offset
so it can validate and truncate the file without decoding the last row again.

Run the regression tests with
`cargo test --locked --lib engine::pipeline::tests -- --test-threads=1`.
With insufficient budget, a deliberately malformed row produces
`resource-exhausted` before decoding. Releasing the pressure exposes the
JSON error. The tests also check that dropping a restored context or
rejecting lease growth returns the reservation, and that replay rejects
inconsistent offsets and missing evidence.
