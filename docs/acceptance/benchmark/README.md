# Current benchmark

The current measurements in [summary.json](summary.json) and
[measurements.json](measurements.json) come from 18 fresh CLI executions, with
three executions per tool/scenario. Native debug binary SHA-256:
`931a415d530c18e448ed921d5ebfa0ab013fd5c8c4ec69f3356b391068bd98bf`.
The reference is pinned to `f43ba12d65898cea8f043ec2d87fc413c4ca9e0c`.

| Scenario | Source median wall seconds | Rust debug median wall seconds | Source median peak tree RSS MiB | Rust debug median peak tree RSS MiB |
|---|---:|---:|---:|---:|
| Single page | 0.732 | 1.113 | 118.160 | 43.352 |
| Four-page crawl | 1.566 | 3.668 | 137.145 | 56.977 |
| Rendered page | 1.576 | 2.061 | 531.012 | 509.031 |

The native tool used less sampled RSS and took longer in all three scenarios.
These debug measurements do not support a claim that the Rust tool is faster.
Both tools returned the same score, rule-result count and exit code in every
repetition: single 89/398/0, crawl 87/1592/0, rendered 49/398/1. Correctness and
full finding/evidence parity are checked separately by the acceptance suites.

## Method

The final build and correctness checks finished before measurement. No other
compilation or CPU-intensive acceptance job ran during these measurements.
Tool order alternates. Each execution gets fresh data homes and a fresh working
directory, with the same controlled URL, default settings and
`--no-save --format json`. The crawl is capped at four pages with concurrency
three. Both rendered tools use the same Chromium 156 executable. Only rendered
source runs load the test-only executable selector.

Wall time includes process startup. psutil samples the sum of RSS for the process
and its recursive children about every 10 ms, including Chromium. Shared memory
pages are counted in each process; these figures are not proportional set size.
The sampler can miss shorter peaks. Three small local workloads and a debug build
do not establish release throughput or performance on arbitrary websites.

Raw JSON, stdout and stderr are outside git at `/tmp/current-final-benchmark`.
The committed measurement rows retain every wall/RSS sample peak, exit, score
and rule count; the summary records tool hashes, time, versions and methodology.
To reproduce, finish compilation and other acceptance work first, then run:

```sh
python3 scripts/benchmark.py --reference ../reference \
  --chromium /path/to/chromium --samples 3 \
  --output /tmp/seo-final-benchmark
```

`historical-summary.json` is explicitly historical evidence from the previous
executor and its different binary hash. It does not validate the current build;
its original raw measurements are unavailable in this workspace.
