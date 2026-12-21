# Sonjoo v1.6.0 performance benchmark

**Historical project measurement.** Evidence verified December 16, 2026. See [evidence by release](../METHODOLOGY.md#evidence-by-release) for newer validation and independent evaluations.

The [Linux x64 portable release](https://github.com/sajaddp/sonjoo-seo-audit/releases/tag/v1.6.0)
completed one HTTP-only audit of a deterministic 1,000-page site on loopback.
The timed command includes SQLite persistence and compressed JSON export.
It excludes fixture startup, browser rendering and independent verification.

| Observation | Result |
| --- | ---: |
| Wall time | 26.031 s |
| Throughput | 38.42 pages/s |
| User and system CPU time | 24.003 s |
| CLI high-water RSS | 68.92 MiB |
| Sampled process-tree peak RSS | 61.44 MiB |
| Sampled workspace peak | 285.92 MiB |
| Measured pages / requested pages | 1,000 / 1,000 |
| Findings / distinct rules | 399,000 / 399 |

The [verified receipt](evidence/audit.json) records the exact counts, sizes and
hashes. The verifier checked the expected URL set, completion, seeded missing
title, SQLite quick check and row count. The saved and direct reports matched
on ordered finding and JSON event digests. The release archive matched the
[publisher's SHA-256 list](evidence/release-SHA256SUMS). The extracted binary
reported `sonjoo 1.6.0`.

The healthy fixture used seed 719777, concurrency 20, at most five requests per
host, zero pacing delays, no sitemap discovery and no external link checks.
The host ran Linux 6.18.64 x86_64 on AMD EPYC 9V74 with a four-CPU quota, a
shared 16 GiB cgroup and tmpfs storage. Memory policy was Automatic. A single
trial cannot estimate variability, physical disk performance or capacity on
live sites. Sampled tree RSS can miss a peak recorded by the kernel.

**Enforced 8 GiB evaluation remains unverified.** The workspace lacked a
delegated memory controller. A container requested with 8 GiB and no swap
reported 17,179,869,184 bytes in memory.max and max in memory.swap.max.
The runner's sampled RSS watchdog cannot enforce a kernel memory limit.

## Reproduction and evidence

[Commands and tool versions](evidence/README.md) · [Pinned evidence](https://github.com/sajaddp/sonjoo-seo-audit/tree/055d4643b7d391f47be6d5aef68a521de9152a02/docs/benchmark-results/evidence) · [Benchmark guide](../CRAWL_BENCHMARK.md)

The public Git repository retains the exact harness, fixture, sanitized receipts,
release checksums and manifest. To retrieve and verify the snapshot from an
empty directory with Bash, curl and GNU coreutils, run the following.

```bash
set -eu
rev=055d4643b7d391f47be6d5aef68a521de9152a02
base=https://raw.githubusercontent.com/sajaddp/sonjoo-seo-audit/$rev
manifest=docs/benchmark-results/evidence/SHA256SUMS
curl -q -fsSL --create-dirs -o "$manifest" "$base/$manifest"
echo "7fccdb1c6142c0cc7d33aa4eeeacb4ed310b422a313e5898c7ea55281fccb7c5  $manifest" | sha256sum --strict -c -
while read -r hash path; do
    curl -q -fsSL --create-dirs -o "$path" "$base/$path"
done < "$manifest"
sha256sum --strict -c "$manifest"
```

All eleven files and the manifest were retrieved from GitHub without supplying
credentials and verified on 2026-12-16. Git objects have no workflow artifact
expiry. Access depends on GitHub availability, public repository visibility,
retention of the revision and the release assets. No permanent hosting guarantee
is available. Archive the verified files independently for long-term use.

The [v1.3.0 report](https://github.com/sajaddp/sonjoo-seo-audit/blob/e29f326fda99799af2814f91fc2f8e75f738d34a/docs/benchmark-results/current.md#reproduction-and-evidence)
identifies a workspace-only evidence bundle. Its original bytes were unavailable
for independent retrieval. These are fresh v1.6.0 measurements. The separate
[PDF experiment](evidence/README.md#pdf-development-experiment) compares two
development builds and has its own receipts.
