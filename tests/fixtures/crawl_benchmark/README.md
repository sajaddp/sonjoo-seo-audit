# Crawl Benchmark Lab fixtures

`scenarios.json` versions every profile, the seed, graph shape and resource
budgets. See [Crawl Benchmark Lab](../../../docs/CRAWL_BENCHMARK.md) for the
measurement protocol and developer commands. No network endpoint beyond the
local fixture is required.

The fixture uses stable IDs such as `/category/00001` and `/listing/00002`.
Its underlying tree has parent/child links. Seed-derived cross-links add
cycles and duplicate discoveries without changing the reachable reference
set. HTML, local metadata and assets are generated on demand. The mixed
profile reserves terminal records for 404, 410, a timed-out request and a
redirect alias. Two other records exercise one 429 and one 503 before
returning 200. The eligible HTML count excludes the redirect alias.
Robots and the URL filter suppress separate linked URLs. A sitemap-only URL
is present in sitemap evidence, and an orphan has no incoming links. The
renderer adds marked DOM content and extra links in Chromium. The original
HTML anchors give both modes the same terminal scope.

To inspect the fixture without launching Sonjoo:

```sh
python3 tests/fixtures/crawl_benchmark/generator.py oracle mixed 100
python3 tests/fixtures/crawl_benchmark/generator.py serve healthy 100
```

The second command prints an ephemeral `127.0.0.1` origin when ready. The
runner polls `/__ready` and uses a bounded counter snapshot from `/__stats`.
The server stores totals by known path and method. Unknown paths share a
single bucket. It keeps neither request bodies nor an unbounded event log.
Stop a standalone fixture with Ctrl+C.

The baseline profiles target single-origin crawling. Configured concurrency
sweeps 1, 3, 10 and 20, while the effective per-host concurrency remains within
the production range of 1 to 5. The 10,000-page local scale workload pins
configured concurrency at 20 and per-host concurrency at 5. The smaller
production-default workload keeps its actual 100 ms/200 ms delays and
per-host concurrency of 2. External link probes are disabled. Local rule
probes and asset traffic are counted separately from terminal records.

Normal Rust tests check a small Rust-only crawl and the page-budget limits.
CI uses `SONJOO_BENCH_FIXTURE_SMOKE=1` to also verify the healthy and mixed
workloads, fixture oracle and cleanup. This fixture smoke and the opt-in
benchmark profiles use Python 3 and its standard library.
`SONJOO_BENCH_OUTPUT` must refer to an empty directory. With no override
the ignored runs publish under `target/crawl-benchmark/`. The output contains
diagnostics and raw sample measurements. Generated HTML and audit exports
stay in the local run directories.

For a single forced-stop check through the public CLI, run from the repository
root:

```sh
cargo build --locked --release
python3 tests/fixtures/crawl_benchmark/verify_cli_recovery.py target/release/sonjoo
```

The check stops Sonjoo as soon as at least 500 URLs are committed in SQLite,
starts a new process with the same crawl ID, and compares the final journal
and saved snapshot with the 10,000-URL fixture inventory. The fixture counts
GETs for every URL committed before the stop. Requests in flight at the stop
can be retried if their results had yet to commit.
