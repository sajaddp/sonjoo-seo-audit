# Sonjoo benchmark results

Measured on 2026-12-03 UTC at source commit `7a7a4daf154a37ef5aae7b9f5c1b6f448ce9a81e` using locked release builds and scoring model 10.

## Crawl and audit

The unmodified stock driver used fixture version 1 and seed 719777 on loopback. Each case had one warm-up and five scheduled measured repetitions. Values are median (minimum–maximum) across valid measured samples.

| Workload | Valid / scheduled | Stock verdict | Wall (s) | CPU (s) | HTML pages/s | Peak RSS (MiB) | Peak workspace (MiB) |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| Saved CLI audit and JSON export, 1,000 healthy records | 5 / 5 | Passed | 25.38 (23.80–30.38) | 22.70 (21.59–27.09) | 39.40 (32.92–42.02) | 90.15 (89.49–90.42) | 349.47 (349.40–349.51) |
| Crawl collection, 10,000 mixed records | 5 / 5 | Passed | 5.52 (4.84–5.98) | 5.78 (5.30–6.37) | 1,811.65 (1,672.36–2,066.22) | 393.93 (393.17–394.03) | 2.71 (2.71–2.71) |

HTML throughput divides eligible pages by each sample’s production elapsed time. The 1,000-record audit saved SQLite and exported complete JSON with all configured rules. The 10,000-record workload exercises collection and validates the expected mixed inventory at the production crawl ceiling.

## Saved audit exports

Each export received a fresh copy of the same native SQLite audit with 1,000 pages and 398,000 rule results. Each path ran five measured trials after one warm-up. The client verified HTTP status, headers, and body length for every Dashboard download.

| Workload | Wall (s) | CPU (s) | Peak RSS (MiB) | Peak workspace (MiB) | Output (MiB) | Output (MiB/s) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Saved CLI JSON | 2.61 (2.26–2.96) | 2.61 (2.25–2.95) | 32.47 (32.34–32.71) | 535.77 (424.48–551.09) | 193.51 | 74.04 (65.30–85.68) |
| Saved CLI JSON.GZ | 2.24 (1.86–2.85) | 2.24 (1.85–2.80) | 32.69 (32.24–33.02) | 175.96 (175.96–176.40) | 8.74 | 3.89 (3.06–4.71) |
| Dashboard JSON download | 2.26 (2.17–2.80) | 2.17 (2.11–2.71) | 37.61 (37.36–37.91) | 360.74 (360.74–360.74) | 193.51 | 85.76 (69.17–89.07) |
| Dashboard JSON.GZ download | 2.15 (2.03–2.41) | 2.15 (2.03–2.36) | 38.46 (38.25–38.68) | 175.83 (174.99–175.83) | 8.74 | 4.07 (3.63–4.30) |
| Dashboard Client PDF download | 2.61 (2.49–3.24) | 3.16 (3.03–3.85) | 1,044.72 (983.14–1,046.31) | 172.16 (170.74–174.75) | 0.28 | 0.11 (0.09–0.11) |

Complete representative JSON documents matched across CLI and Dashboard, including the decompressed gzip exports. PDF bytes matched across measured repeats after masking Chromium creation and modification timestamps. The archive retains export process, child, workspace, WAL and cleanup samples.

## Environment and measurement

Debian GNU/Linux 13.7 (trixie), Linux 6.18.64, x86-64 AMD EPYC 9V74 80-Core Processor. Five logical CPUs (0–4) were visible under a four-CPU quota. The system exposed 18,440,076 KiB total RAM and 17,163,964 KiB available at capture. The shared cgroup limit was 16 GiB. The system had no configured swap, and cgroup swap policy was `max`. The overlayfs workspace had 39.34 GiB available before the run.

Rust and Cargo 1.100.1, LLVM 23.1.5, Chrome for Testing 143.0.7499.4 and Playwright 1.57.0. Browser startup and local rendering were verified. The archive records exact executable SHA-256 values, filesystem capacity and remaining process limits.

Stock elapsed time excludes fixture startup and independent validation. Dashboard wall time covers HTTP request and body delivery. Dashboard CPU time also includes startup and teardown. Peak RSS combines sampled process-tree RSS and the worker exit high-water mark. Sampling can miss brief peaks and count shared pages more than once. Stock workspace figures use logical file sizes. The saved export workspace uses sampled allocated blocks, including the fixture database copy. Shared cgroup counters provide host context only.

Browser page-rendering throughput, Branded PDF with PNG logos, other unlisted exports, and million-record workloads were outside this measurement. The process trees ran without an enforced 5 GiB workload cap.

## Reproduction and raw data

The raw evidence is retained outside the repository. Its archive has SHA-256 `1f9d25b90dbf1c0eee18e763c8d80148d612a116f3dd366dcc1d99dcf2f63fd9` and includes sample observations, calibration, ranges, median absolute deviations and validation receipts. `sha256sum --check SHA256SUMS` verifies its contents after extraction. [Workload and sampler details](../CRAWL_BENCHMARK.md)

Run the stock profiles from a clean checkout of the measured source. These profiles include the reported cases and other stock workloads.

```sh
SONJOO_BENCH_PROFILE=baseline cargo test --release --locked --test crawl_benchmark -- --ignored --nocapture --test-threads=1
SONJOO_BENCH_PROFILE=scale cargo test --release --locked --test crawl_benchmark -- --ignored --nocapture --test-threads=1
```

To recreate the saved report fixture, start `python3 tests/fixtures/crawl_benchmark/generator.py serve healthy 1000` and use its printed loopback origin. Run the following in Bash from the measured checkout with Chromium available. Generate the saved result before timing any exports.

```sh
export SONJOO_HOME=$(mktemp -d)
read -r ORIGIN  # Paste the fixture's printed origin.
sonjoo=target/release/sonjoo
cat > "$SONJOO_HOME/fixture.toml" <<'TOML'
[crawler]
max_pages = 1000
concurrency = 10
per_host_concurrency = 5
delay_ms = 0
per_host_delay_ms = 0
[external_links]
enabled = false
TOML
"$sonjoo" audit "$ORIGIN/" --crawl --save --format json --output "$SONJOO_HOME/audit.json" --config "$SONJOO_HOME/fixture.toml" --fail-under 0
export AUDIT_ID=$("$sonjoo" report --list --format json | jq -er '.[0].auditId')
"$sonjoo" report "$AUDIT_ID" --format json > saved.json
"$sonjoo" report "$AUDIT_ID" --format json.gz > saved.json.gz
"$sonjoo" serve --no-open --port 7360 &
server_pid=$!
trap 'kill "$server_pid" 2>/dev/null || true' EXIT
TOKEN=
for attempt in {1..100}; do
  TOKEN=$(jq -er .token "$SONJOO_HOME/serve.json" 2>/dev/null) && break
  sleep 0.05
done
test -n "$TOKEN"
for format in json json.gz pdf; do
  curl -fsS -H "X-Sonjoo-Token: $TOKEN" \
    "http://127.0.0.1:7360/api/audits/$AUDIT_ID/export?format=$format" \
    --output "download.$format"
done
```

Use a fresh server and a copy of the same database for each timed Dashboard request. The `pdf` GET reproduces Client PDF.
