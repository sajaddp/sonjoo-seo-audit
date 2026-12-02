# Crawl benchmark fixtures

[`scenarios.json`](scenarios.json) defines the fixture version, seed, graph
shapes, workload profiles, and resource budgets. The fixture serves local
HTTP traffic. See the [crawl benchmark guide](../../../docs/CRAWL_BENCHMARK.md)
for the measurement protocol, run commands, and reference results.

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

The second command prints an ephemeral `127.0.0.1` origin when ready.
Stop a standalone fixture with Ctrl+C. The runner polls `/__ready` and
reads bounded request counters from `/__stats`. The server counts known
paths by method and puts unknown paths in a shared bucket.

The runner removes each temporary worker workspace after recording its
measurements and validating its outputs. The run directory retains diagnostics
and raw measurements.
