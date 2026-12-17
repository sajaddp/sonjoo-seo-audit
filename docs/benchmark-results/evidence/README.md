# Review the recorded runs

From the repository root at the evidence revision, run
`sha256sum --strict --check docs/benchmark-results/evidence/SHA256SUMS`.
The manifest includes the fixture, scenario definitions, runners, this
procedure, release checksums and receipts. For an independent check, get
the manifest digest from the [published executable report](../current.md).

## Published Linux x64 CLI

Use Linux with Python 3.12 and ijson 3.4.0.post0. Leave Python assertions enabled.
Use a fresh private workspace. This run used tmpfs under /dev/shm.

```bash
set -eu
unset PYTHONOPTIMIZE SONJOO_PROCESS_MEMORY_BYTES
work=$(mktemp -d /dev/shm/sonjoo.XXXXXX)
asset=sonjoo-v1.6.0-x86_64-unknown-linux-gnu.tar.gz
base=https://github.com/sajaddp/sonjoo-seo-audit/releases/download/v1.6.0
evidence=$PWD/docs/benchmark-results/evidence
bin=$(mktemp -d)
(
    cd "$bin"
    curl -fsSLO "$base/$asset"
    curl -fsSLO "$base/SHA256SUMS"
    cmp SHA256SUMS "$evidence/release-SHA256SUMS"
    grep -F "  $asset" SHA256SUMS | sha256sum --strict -c -
    tar xzf "$asset" sonjoo
    echo '03b752a5bb11eb4a88072f8a854aaf5ba09ddb41e44c273ab3007988e397907e  sonjoo' | sha256sum -c -
    ./sonjoo --version
)
python3 -B tests/fixtures/crawl_benchmark/verify_audit.py \
    --binary "$bin/sonjoo" --pages 1000 --work "$work/audit"
(cd "$work/audit" && sha256sum audit.json.gz saved.json.gz home/audits.db)
```

The runner writes the exact configuration, starts a fresh loopback server and
times the CLI. It then verifies coverage against the generator, SQLite quick
check, saved row counts, the seeded missing title and matching ordered finding
and JSON event hashes for direct versus saved reports. Compare the invariants
within each trial. The local port, paths, timestamps, IDs, timings and file
digests can vary. The archived receipt replaces the executable and config paths
with names and the port with PORT. It adds file hashes in place of large files.

## PDF development experiment

These are separate source builds. Build each indicated revision in a clean
checkout with `cargo build --locked --release --bin sonjoo` using Rust 1.100.1.
Keep the binaries separately. Run the evidence revision's PDF driver as in
[Saved PDF export](../../CRAWL_BENCHMARK.md#saved-pdf-export) using the same
work directory, with psutil 7.2.2, Poppler 25.03.0 and Chrome for Testing
143.0.7499.4. Use only a trusted local fixture. The isolated test environment
used SONJOO_CHROMIUM_NO_SANDBOX=1. Keep the sandbox enabled where available.

| Receipt | Source revision | Median initial / peak KiB, Client | Median initial / peak KiB, Branded |
| --- | --- | ---: | ---: |
| [Before](pdf-before.jsonl) | 5a1db6af3c717b2fd8dd03d4676408245ed5268a | 14,660 / 27,356 | 14,744 / 27,476 |
| [After](pdf-after.jsonl) | 7b23436eccb77b62b33d5105af621c05fb4f5b50 | 12,556 / 25,320 | 12,628 / 25,376 |

All twelve exports produced nine nonempty pages. Client files were 343,574
bytes and Branded files were 347,974 bytes. Each trial observed one external
browser root and zero other helpers. No child was still running after download.
The observer took 25–28 samples per run. Tree scans add latency to the sleep
interval. The server peak comes from the kernel's VmHWM. The first sighting
of Chromium is an approximate phase boundary.

Initial RSS differed by about 2 MiB. The peak difference is similar, so these
runs cannot establish a rendering memory improvement. The code releases the
report and branding before browser launch, requests 48 KiB instead of 256 KiB
per stream read and decodes directly into the buffered writer. This removes
the full decoded chunk allocation. The receipts do not measure allocator
traffic or establish a hard limit.
