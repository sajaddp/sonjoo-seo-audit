# Audit Studio interactions on 50,000 saved URLs

These measurements use the saved report from the [Sonjoo 1.9.0 HTTP
benchmark](METHODOLOGY.md#http-benchmark-on-linux). All 402 rules were selected.
The timings cover navigation and page exploration after the report was saved.

## Results

[Raw timings](inventory-benchmark.csv) include a warm-up and ten measured
rounds for each action. Each column shows the median in milliseconds,
excluding the warm-up. The API duration is part of the interaction time.

| Interaction | Elapsed (ms) | API (ms) |
| --- | ---: | ---: |
| Open summary | 465.1 | 150.9 |
| Open Pages | 244.0 | 64.5 |
| Next page, default URL order | 152.0 | 63.5 |
| Jump to row 25,000 | 184.3 | 80.2 |
| Jump to row 50,000 | 205.2 | 108.3 |
| Inspect the last URL | 238.1 | 127.3 |
| Search for `/article/49999` | 386.3 | 118.1 |
| Clear search | 151.9 | 60.3 |
| Filter by `/article/` (12,500 URLs) | 136.4 | 80.1 |
| Next filtered page | 174.4 | 82.2 |
| Filter by missing title (one URL) | 130.9 | 78.8 |
| Clear filters | 148.0 | 66.6 |
| Sort by title, ascending | 140.0 | 58.4 |
| Sort by title, descending | 150.5 | 64.2 |
| Next page, descending titles | 162.0 | 71.6 |

Search includes the 220 ms delay after typing. Clearing the search skips
that delay. New reports include a local index for supported sorts and
filters. Opening an older report may require a one-time index rebuild.
These timings describe one fixture on a shared Linux host.

## Reproduce the measurements

Run the 50,000-page audit in the [HTTP benchmark](METHODOLOGY.md#http-benchmark-on-linux)
and keep its workspace. Use the same binary and set `work` to the benchmark
parent directory. The isolated history must contain exactly one saved audit.

```sh
SONJOO_HOME="${work:?Set work to the benchmark directory}/audit-50000-1/home" \
  target/release/sonjoo serve --port 19466 --no-open
```

With the dashboard running, use Node 24 and Chromium in a second terminal.
The reference run used Chromium 156.0.8078.79 and Playwright 1.57.0.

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
