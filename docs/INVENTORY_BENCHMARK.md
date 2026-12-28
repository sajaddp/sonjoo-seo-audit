# Audit Studio interactions on 50,000 saved URLs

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

## Reference results

[Raw timings](inventory-benchmark.csv) from one saved crawl on shared Linux
x86-64 (AMD EPYC 9V74, 4 CPU quota, 16 GiB cgroup, Automatic memory,
Rust 1.100.1, Chromium 156.0.8078.79, Playwright 1.57.0). Each column
shows the median in milliseconds across ten runs after warm-up. The
baseline was rerun on this dataset with `6cbf721`. The next columns
show cumulative changes for sorting (`76b214c`), filters (`835e5af`) and
search (`4f8f1fb`). The first four CSV columns contain the final run in the script's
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
