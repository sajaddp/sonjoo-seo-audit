# Rendered audit performance for issue #152

Measured on 2026-12-26 before changing the engine. A 1,000-page local site
took **610.49 s** with JavaScript enabled, all 402 rules selected, SQLite
persistence and compressed JSON export. The browser was present for 575.53 s
(94.3%). Start with the scheduling of rendered pages. Even eliminating the
entire 34.85 s after the last browser sample would save only 5.7% here.

See the [final comparison against main](#final-comparison-against-main)
for timing, memory trade-offs and evidence checks on the reviewed build.

## Baseline

[Per-run measurements](evidence/issue-152.csv) include the sensitivity test.
Each column below is the median of individual trials, except the time range.
The single 1,000-page run gives a scale reference, not a variance estimate.

| Pages | Runs | Wall s (min–max) | Pages/s | CPU s | Browser window s | Time after browser s | Rule rows |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 5 | 2.40 (2.11–3.33) | 0.42 | 1.90 | 2.07 | 0.30 | 402 |
| 10 | 3 | 9.51 (8.62–9.77) | 1.05 | 7.66 | 8.65 | 0.59 | 4,020 |
| 100 | 3 | 64.05 (62.87–74.08) | 1.56 | 49.64 | 60.48 | 3.53 | 40,200 |
| 1,000 | 1 | 610.49 | 1.64 | 478.13 | 575.53 | 34.85 | 402,000 |

| Pages | CLI peak MiB | Browser tree peak MiB | Combined peak MiB | SQLite MiB | JSON.gz MiB | HTTP requests |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 46.8 | 722.6 | 747.9 | 0.53 | 0.045 | 23 |
| 10 | 62.6 | 895.7 | 933.1 | 3.15 | 0.153 | 114 |
| 100 | 73.2 | 913.6 | 948.2 | 18.26 | 1.163 | 1,014 |
| 1,000 | 84.0 | 910.3 | 950.4 | 181.80 | 11.307 | 10,014 |

The 1,000-page command consumed about 0.78 CPU cores on average, including
waited descendants. The CLI itself consumed about 58 CPU seconds. Browser
workers dominate sampled RSS. Neither sustained CPU saturation nor physical
disk contention is established by this run.

## Verification

All 15 timed trials returned the expected set of paths, complete browser
measurements and 402 stored results per page. SQLite quick checks passed.
Every crawl detected the intentionally missing title on `/category/00001`.
Using [the repository verifier](../../tests/fixtures/crawl_benchmark/verify_audit.py)
with ijson 3.6.0, we compared each direct export against the `result` of
`sonjoo report AUDIT_ID --format json.gz` in the same home. Ordered findings
and full JSON event digests matched within each trial. The CSV digest is
the latter SHA-256. Dynamic ports and timings vary between runs.

Page coverage and rule measurements differ. At 1,000 pages, 7,001 of 402,000
results were marked unmeasured (6,000 could not be verified, 1,000 disabled,
one unspecified). The audit completed with zero failed pages. The separate
crawl diagnostic reported `coverage-gap` because [the stop condition](https://github.com/sajaddp/sonjoo-seo-audit/blob/758bc0fcee06036f88bee02e8724e458ac1d96e8/src/crawler.rs#L2986)
counts an incomplete sitemap even when discovery was disabled.

## What slowed the crawl

[The scheduler](https://github.com/sajaddp/sonjoo-seo-audit/blob/758bc0fcee06036f88bee02e8724e458ac1d96e8/src/crawler.rs#L2011) limits active pages per host.
It [renders each page](https://github.com/sajaddp/sonjoo-seo-audit/blob/758bc0fcee06036f88bee02e8724e458ac1d96e8/src/crawler.rs#L2218) before
[releasing its slot](https://github.com/sajaddp/sonjoo-seo-audit/blob/758bc0fcee06036f88bee02e8724e458ac1d96e8/src/crawler.rs#L2293). On one local host with
three workers, we varied only that cap. Both groups kept the same delays.

| Host cap | Wall s, three trials | Median pages/s | Median tree peak MiB | Requests per trial |
| ---: | --- | ---: | ---: | ---: |
| 2 | 64.05, 62.87, 74.08 | 1.56 | 948.2 | 1,014 |
| 3 | 49.39, 49.92, 52.21 | 2.00 | 1,136.5 | 1,014 |

Median time fell 22.1%, throughput rose 28.3% and peak tree RSS rose
19.9%. All six runs had the same score (97), 701 unmeasured rule results
and identical status counts by URL path and rule. Timing evidence varies.
These were sequential groups on a shared machine, so repeat with interleaved
trials before changing policy. Extra concurrency also increases host load.

A separate 10-page run traced local Chrome DevTools Protocol messages using
`strace -ff -b execve -ttt -T -xx -s 768 -e trace=sendto,recvfrom` on the
synthetic fixture. Intervals use outgoing command timestamps and the end
of the receive call for the load event. These medians include protocol and
tracer overhead. Workers overlap, so the intervals cannot be added to wall time.

| Observed interval | Median ms | Samples |
| --- | ---: | ---: |
| Browser context creation request to navigation | 180 | 10 |
| Navigation request to observed load event | 118 | 9 |
| Load event to DOM snapshot request | 525 | 9 |
| Accessibility script evaluation request to next evaluation | 239 | 10 |
| Context creation request to disposal request, overall | 1,132 | 10 |

One load event was unavailable in the bounded trace. The
[default settling loop](https://github.com/sajaddp/sonjoo-seo-audit/blob/758bc0fcee06036f88bee02e8724e458ac1d96e8/src/browser.rs#L2036) waits for 500 ms of
network quiet, polling for up to about one second. Shortening that delay
could miss late JavaScript content. The [accessibility check](https://github.com/sajaddp/sonjoo-seo-audit/blob/758bc0fcee06036f88bee02e8724e458ac1d96e8/src/browser.rs#L2188)
also contributes evidence. Keep both checks.

Of 10,014 fixture requests at 1,000 pages, 5,010 occurred after the last
browser sample. About 14 s remained at the first sample after all requests.
A separate 10-page request log showed HEAD, regular GET, Markdown content
negotiation, .md alternatives and missing-page probes. Repeated paths can
serve different checks. Local timings cannot establish their cost on the web.

## Step 2 comparison

The new scheduler allows one additional page per healthy host once a
successful page reaches the settling phase of its last viewport. Initial
HTML fetches and subsequent browser traffic use the same HTTP permits
during overlap. Global worker and memory admission still apply. The
scheduler rechecks pacing after obtaining a permit. A per-host cap of one,
backoff or host pressure disables extra admission. The browser still waits
for network quiet and runs the same checks.

Both versions were built locally with Rust 1.100.1 and
`cargo build --release --locked --bin sonjoo` from the baseline commit,
before and after the scheduler change. The [paired measurements](evidence/issue-152-step-2.csv)
use the [baseline protocol](#method-and-reproduction) with a per-host
request cap of **two** on both sides. Timings below replace the published
binary as the comparison reference to keep builds comparable. Runs at
1, 10 and 100 pages alternated pair order. Each 1,000-page run was timed
once, separately. Values are medians, with RSS in MiB.

| Pages | Runs per build | Before s | After s | Time saved | Before peak tree | After peak tree |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 5 | 1.85 | 1.78 | Control | 751 | 749 |
| 10 | 3 | 8.03 | 7.69 | 4.2% | 944 | 1,129 |
| 100 | 3 | 61.77 | 53.41 | 13.5% | 945 | 1,137 |
| 1,000 | 1 | 606.97 | 499.67 | 17.7% | 952 | 1,149 |

The single-page command bypasses crawl scheduling. Treat differences there
as run-to-run noise. Overlapping browser contexts trades extra memory for
time. Sampled tree RSS can double-count shared pages. These local runs
cannot predict a speedup for live sites or prove memory safety under load.

A separate 12-page fixture removed static navigation. Each page waited
300 ms, requested a stylesheet via `fetch`, then inserted links. Document
and asset handlers delayed responses by 75 ms. Both builds rendered all 12
pages and completed all 12 delayed requests. The server observed at most
two simultaneous requests in both runs. Elapsed time fell from 17.26 s
to 13.78 s in this single comparison.

At 1,000 pages the observed browser window fell from 569.92 to 465.21 s.
Throughput rose 21.5% and CPU time fell from 475.27 to 444.04 s.
The peak summed RSS increased 20.7%, mostly in Chromium.

All 26 reports passed the path, browser coverage, SQLite and re-export
checks described above. For each workload the score, HTTP request count,
unmeasured result count and status of each rule on each path matched.
The CSV records the SHA-256 of sorted (path, rule ID, status) triples.
Timestamps and timing evidence vary, so cross-build equality applies
only to those checks.

## Step 3 · Browser setup and polling

The top-level target is already configured before navigation. Only child
sessions need the additional setup before resuming. Two separate ten-page
CDP traces showed a reduction from 20 to 10 commands each for
`Fetch.enable`, `Network.enable`, `Network.setBlockedURLs` and
`Target.setAutoAttach`, and from 10 to zero debugger resumes on this
fixture without child targets. Each page still gets its own context, all
normal probes, the 500 ms quiet interval and the one-second settling cap.
Each socket read during a wait is now limited by the time left. Static
probe scripts are concatenated at compile time.

[Release trials](evidence/issue-152-step-3.csv) used the step 2 settings.
The first three ten-page pairs varied enough to warrant two more.
All five pairs are included. Step 2 references used the archived step 2
release binary before the unrelated change to printing. Traced runs are
excluded. In steps 3–5, `browser` and `tail` are the sampled browser
window and time from the last browser observation to CLI exit in seconds.
`ref` marks a reference trial for the indicated step.

| Pages | Trials per build | Step 2 median s | Step 3 median s | Peak tree MiB, before / after |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 5 | 8.05 | 8.60 | 1,131 / 1,122 |
| 100 | 1 | 52.71 | 55.04 | 1,153 / 1,159 |

Command counts improved but elapsed time increased by 6.8% and 4.4% in
these samples. There is no demonstrated end-to-end speedup from this step.
The 10-page ranges overlap (7.15–8.84 s and 7.35–9.55 s). The two builds
agreed on per-path rule status, score, unmeasured count and HTTP request
count. The delayed fixture completed 12 of 12 fetches with at most two
requests in flight. All 18 browser unit and 13 live integration tests passed.

## Step 4 · Missing-page requests

A random URL at the origin root checks the site's 404 response. The crawl
now shares the finding and its actual test URL across pages on that origin.
The per-run cache holds findings only, with a 64-entry admission ceiling.
Private responses, responses with `Vary`, network profiles, redirects, soft 404s, transport
failures and non-404 statuses cannot populate it. Page-specific checks
and requests with different methods or Accept headers remain separate.

[Release trials](evidence/issue-152-step-4.csv) include three interleaved
10-page pairs, one delayed JavaScript pair and a separate pair with a
100 ms server delay on the random missing path alone (labels ending in
`probe`). The 100-page reference comes from step 3.

| Pages | Scenario | Step 3 s | Step 4 s | Requests before / after |
| ---: | --- | ---: | ---: | ---: |
| 10 | Standard, median | 7.79 | 7.46 | 114 / 105 |
| 12 | Delayed JS | 13.70 | 13.42 | 146 / 135 |
| 10 | Delayed 404 | 8.74 | 7.46 | 114 / 105 |
| 100 | Standard | 55.04 | 50.69 | 1,014 / 915 |

The delayed server counted ten random requests before and one after.
The standard 100-page browser window varied by almost six seconds, so
the wall-time difference cannot be attributed to fewer probes alone.
All 11 trials retained the same path and rule statuses as step 2, passed
SQLite checks and matched their saved exports. All 28 group 1 tests passed,
including a local server test for private, rate-limited, redirected and
soft 404 responses and isolation across origins.

## Step 5 · Compressed JSON

For new CLI audits and spooled dashboard downloads, the gzip writer
now uses the existing compact JSON path and includes the public report
summary. This avoids parsing each ordinary finding into a second JSON
tree just to indent it. Indexed evidence still expands in observation
order. Plain JSON, stored archives and atomic publication are unchanged.

[Release trials](evidence/issue-152-step-5.csv) include three interleaved
10-page pairs and one 100-page pair. A Linux inotify watcher timed creation
of the temporary output file through rename to `audit.json.gz`. This
interval includes compression and file sync. It excludes the earlier
database transaction and can vary with scheduling. Each build used its
own crawl, so timestamps, ports and timing data can differ.

| Pages | Step 4 wall s | Step 5 wall s | Export ms, before / after | Gzip bytes, before / after |
| ---: | ---: | ---: | ---: | ---: |
| 10 (median) | 7.17 | 7.56 | 21.52 / 10.66 | 160,304 / 110,365 |
| 100 | 50.22 | 48.54 | 493.02 / 73.21 | 1,218,976 / 759,384 |

The files shrank by 31% and 38% respectively. The end-to-end results were
mixed. The browser alone took about two seconds less in the 100-page
run. The export interval is a small fraction of total wall time.
The 16 library tests and two CLI and transaction tests passed, including
a comparison of decompressed and plain JSON with indexed evidence.
Clippy passed for the library and CLI with warnings denied.

### Step 5 at 1,000 pages

One full run per build used the same rendered fixture and 402 selected
rules. For the final large run the work directory was on tmpfs due to
limited disk space, so persistence timings are not a controlled disk
comparison. Do not interpret small timing differences as a speedup.

| Metric | Before scheduling | Step 2 | Step 5 |
| --- | ---: | ---: | ---: |
| Wall seconds | 606.97 | 499.67 | 502.31 |
| Browser window seconds | 569.92 | 465.21 | 474.30 |
| Seconds after browser | 36.94 | 34.35 | 27.88 |
| Requests | 10,014 | 10,014 | 9,015 |
| Compressed JSON MiB | 11.29 | 11.31 | 6.74 |
| CLI peak MiB | 85.82 | 91.33 | 89.16 |
| Combined sampled peak MiB | 951.89 | 1,148.69 | 1,142.00 |

The step 5 run took 17.2% less time than the initial local build, with
20.0% higher peak tree RSS. It took 0.5% longer than step 2. Chromium
was present for 94.4% of the step 5 run. All 1,000 pages rendered and the
402,000 rule statuses by path matched the original build, including
7,001 unmeasured results. The score remained 97. All nine step 5 trials
passed SQLite integrity and direct versus saved JSON digest checks.

## Step 6 · Adaptive settling

The normal desktop capture can take its snapshot after 200 ms of network
quiet if the page has finished loading, the DOM has been stable for 150 ms,
fonts are loaded, both FCP and LCP are observed, and there are no pending
network requests. Script execution, interactive embeds, animations and
other signs of dynamic content rule out this shortcut. This checks the
debugger's script events as well as the current DOM because a script can
remove itself after scheduling more work. A separate three-page CDP trace
of stable pages observed 208–230 ms from load to snapshot.

Scripted and mobile pages keep a 500 ms window. For default captures,
recent mutations and outstanding requests can extend the wait up to
the existing one-second settling cap. The DOM observer retains only a
timestamp. Configured waits and capture deadlines still take precedence.
A site can schedule work beyond any bounded wait. Use a ready selector
when the site has a specific indicator for completion.

[Release trials](evidence/issue-152-step-6.csv) use the same rendered
fixture. In the stable variant we removed the executable script elements,
keeping JSON-LD, static links, images and CSS. Chromium, JavaScript and
all 402 checks stayed enabled. The delayed case uses the step 2 fixture.
Medians are shown for repeated trials.

| Pages | Scenario | Pairs | Step 5 s | Step 6 s | Requests per run |
| ---: | --- | ---: | ---: | ---: | ---: |
| 10 | Stable | 3 | 8.86 | 7.75 | 95 |
| 10 | Scripted | 3 | 8.19 | 7.40 | 105 |
| 12 | Delayed JS | 1 | 17.05 | 15.41 | 135 |
| 100 | Scripted | 1 | 59.82 | 53.06 | 915 |

All 16 runs passed the SQLite, browser coverage and re-export checks.
Paired rule statuses by path, scores and unmeasured counts matched. All
12 late requests completed on each build with at most two simultaneous
requests. All 18 browser unit and 14 live tests passed, including two
delayed DOM changes without a network request. Only stable pages qualify
for the shorter wait. The difference on scripted pages illustrates the
variability of this shared host and does not establish a speedup there.

## Step 7 render concurrency

The configured worker count remains a ceiling. Rendered crawls use the
available CPU count, allowing up to two jobs on a single CPU to overlap
I/O waits. Network-only workers keep their existing limits. Every worker
still goes through the same local and process memory admission checks.
When overlap is enabled and the ordinary slots are busy, dispatch also
checks for one spare worker allowance after admitting the next render.
This leaves room for growing captures. It does not cap Chromium RSS.

A first pass applied the spare allowance to ordinary slots too. With a
640 MiB Sonjoo budget, this serialized a two-slot crawl and raised the
10-page time from 7.92 to 12.67 seconds. The final policy limits this
extra check to work beyond the ordinary slots. The table below uses
the corrected build.

After a healthy response, each settling page can free a slot for another
navigation, up to one overlap per host slot. A serial host, backoff or
latency pressure prevents overlap. Initial requests and late browser
requests share HTTP permits and pacing. The default three-worker,
two-request configuration has room for just one overlap.

[Release trials](evidence/issue-152-step-7.csv) compared step 6 with
step 7 on the same local rendered workload. Set `crawler.concurrency` to
6 for the wide runs. The single-CPU, delayed and memory cases also use
6. Keep the per-host limit at 2 except for the serial run (1). Use
`taskset -c 0` for the single-CPU run and `memory_budget_bytes = 671088640`
for the memory case. Times and sampled peaks use medians for repeated
trials. The peak includes the whole browser process tree.

Both 1,000-page runs used tmpfs, as in step 5. Only compare timings
within a pair. The step 5 large run used a different concurrency limit.

| Pages | Scenario | Pairs | Step 6 s | Step 7 s | Time change | Step 6 MiB | Step 7 MiB |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 640 MiB | 3 | 10.48 | 10.57 | +0.9% | 956 | 942 |
| 10 | Serial host | 1 | 13.21 | 13.13 | -0.6% | 760 | 762 |
| 10 | One CPU | 1 | 21.13 | 20.99 | -0.6% | 1,138 | 956 |
| 10 | Wide | 3 | 8.64 | 9.60 | +11.2% | 1,131 | 1,287 |
| 12 | Delayed JS | 1 | 14.59 | 13.20 | -9.6% | 1,119 | 1,281 |
| 100 | Default | 1 | 58.15 | 57.95 | -0.3% | 1,157 | 1,139 |
| 100 | Wide | 1 | 58.49 | 57.29 | -2.1% | 1,139 | 1,307 |
| 1,000 | Wide | 1 | 578.42 | 572.21 | -1.1% | 1,157 | 1,329 |

The wide setting cost about 172 MiB more peak tree RSS at 1,000 pages.
The browser window grew from 538.97 to 542.24 seconds while processing
after the browser fell from 39.34 to 29.85 seconds. This single run does
not establish faster rendering. Ten-page wide runs were slower and the
default pair was close. Keep the defaults. Extra overlap may help when
waiting on slow resources, and the CPU cap saved about 182 MiB on one CPU.

All 24 runs passed coverage, SQLite and re-export checks. Scores, request
counts, unmeasured counts and every rule status by path matched within
each pair. Both large runs matched the 402,000 statuses from step 5, with
a score of 97 and 7,001 unmeasured results. Both delayed runs completed
all 12 late requests with at most two simultaneous handlers.

The fixture's `max_active` counts handlers through cleanup after writing
the response. A separate assertion expecting at most two handlers failed
on the 1,000-page step 7 trial (three). That run did not time individual
responses, so the exact overlap is unknown. A diagnostic 100-page rerun
counted from entry to `Handler.response` until just before `respond` sent
the headers, delaying work by 25 ms and cleanup after sending by 20 ms.
Across 915 requests, at most two awaited a response even with four
handlers active. The diagnostic run passed the report checks and is
excluded from the timing comparison.

## Step 8 · Browser coverage and accessibility

Stop JavaScript and CSS usage tracking after page interaction and before
injecting axe. This keeps the accessibility engine out of the page's
coverage sample. Later activity during the accessibility scan falls
outside that sample. Axe still runs the same rules and keeps selectors
and node counts. It no longer generates unused HTML snippets.

In two separate ten-page CDP traces the median WebSocket payload for
`Profiler.takePreciseCoverage` fell from 416,244 to 17,494 bytes. The
median interval until the next command fell from 50.71 to 5.69 ms.
The axe evaluation to next command interval rose from 299.91 to 382.99 ms.
These intervals include tracer and scheduling overhead. They do not
establish a faster axe run. [Untraced release trials](evidence/issue-152-step-8.csv)
used the default 3/2 limits, alternating build order at ten pages.

| Pages | Pairs | Step 7 s | Step 8 s | Time change | Peak tree MiB before / after | Requests before / after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3 | 7.53 | 7.21 | -4.2% | 1,133 / 1,113 | 105 / 105 |
| 100 | 1 | 64.75 | 55.67 | -14.0% | 1,149 / 1,128 | 915 / 915 |

All eight timed runs and two trace runs passed SQLite, browser coverage
and re-export checks. All paired statuses by rule and path, scores and
unmeasured counts matched. The 100-page pair ran once on a shared host.
The live test also checks the missing-alt target and both JS and CSS evidence.

## Step 9 · Direct canonical responses

A self-canonical URL already has a measured destination when the
original GET returned a single 200 hop for the exact URL. Use that
observation for the redirect check. Keep the separate probe for
redirects, missing evidence, network profiles, private or varying
responses and distinct URLs (including path case and trailing slash).
Markdown negotiation, browser requests and HEAD observations are
separate evidence and still run.

[Release trials](evidence/issue-152-step-9.csv) use the default limits.
Each page in this fixture has a direct self-canonical.

| Pages | Pairs | Step 8 s | Step 9 s | Time change | Peak tree MiB before / after | Requests before / after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3 | 7.64 | 8.56 | +12.1% | 1,120 / 1,118 | 105 / 95 |
| 100 | 1 | 58.53 | 58.38 | -0.3% | 1,124 / 1,123 | 915 / 815 |

In [three further pairs](evidence/issue-152-step-9-latency.csv), the
local handler waited 75 ms before every response. Median time at ten
pages fell from 13.57 to 13.04 s, with 105 vs 95 requests. The repeatable
benefit is fewer requests. Wall times varied, including a slower median
without injected latency. All 14 runs preserved per-path rule statuses,
scores and unmeasured counts within each workload. Browser coverage,
SQLite integrity and re-export checks passed.

## Step 10 · Page analysis and link indexing

Record page identity, normalized internal link targets and nofollow flags
in the temporary SQLite link index during rule evaluation. Keep the first
sitemap observation with a known completion state in the same pass.
Resolve link targets and compute scores after the index is complete.
This preserves forward references, repeated links and last-observation
semantics for duplicate page URLs. Temporary storage now scales with
internal links as well as pages. No new workers or durable tables are needed.

Two separate ten-page traces (`strace -ff -b execve -y -e trace=lseek`)
showed 290 vs 248 absolute seeks in the capture journal (`.frames`).
Of these, 64 vs 43 targeted evidence records. Each page has a body at
its append offset followed by an evidence record. The change saves two
decodes per page and one for the first sitemap observation in this fixture.
These counts describe file access, not physical disk I/O.

[Untraced release trials](evidence/issue-152-step-10.csv) used the same
rendered fixture and default limits as step 9. Both sizes use three pairs.

| Pages | Pairs | Step 9 s | Step 10 s | Time change | Peak tree MiB before / after | Requests before / after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3 | 8.45 | 8.66 | +2.4% | 1,115 / 1,115 | 95 / 95 |
| 100 | 3 | 61.79 | 58.05 | -6.0% | 1,122 / 1,127 | 815 / 815 |

The browser window varied by more than the overall change at 100 pages.
Time after the last browser sample actually rose from 3.98 to 4.12 s.
In [three additional 100-page pairs](evidence/issue-152-step-10-http.csv)
with `--no-render` and both crawl delays set to zero on loopback,
median time fell from 3.83 to 3.53 s (7.9%) with 414 requests per run.
Neither comparison establishes a general speedup. An earlier prototype
that still reopened pages for outgoing links was discarded after its
100-page rendered median rose from 61.05 to 65.18 s.

All 20 final runs passed SQLite integrity and re-export checks. Within
each workload, per-path rule statuses, score and unmeasured counts
matched. Rendered trials also matched on link scores, ranking summaries
and sitemap coverage after replacing the fixture's ephemeral origin.

## Step 13 · Independent content checks

For captured English and Persian samples of at least 16 KiB, readability
and keyword density can run together. Only the immutable text and language
flags go to a single scoped worker. The caller keeps the DOM, site state
and result order. A second CPU and a stack reservation from the existing
audit budget are required. Inline execution covers small inputs and
unavailable resources. No worker outlives the pair of checks.

[Content timings](evidence/issue-152-step-13-content.csv) measure the full
27-result content category on a captured context. For each size, the
optimized harness loads one loopback page with `collect_spooled_audit`,
reads it with `page_at(0)` and calls `group2::run_filtered` for `content`.
One warm-up and five batches of ten calls per process, in old/new/new/old
order. The table gives median milliseconds per call over ten batches.
Inputs use a single main paragraph repeating the following strings 20,
200 or 800 times, with a trailing space and matching HTML language.

- en — The web crawler discovers every linked page. A clear heading helps visitors find useful information.
- fa — عنوان صفحه به خواننده کمک می‌کند. پیوندهای داخلی مسیر دسترسی به مطلب را نشان می‌دهند.

| Language | HTML bytes | Step 10 ms | Step 13 ms | Time change |
| --- | ---: | ---: | ---: | ---: |
| en | 2,091 | 0.214 | 0.226 | +5.6% |
| en | 20,271 | 1.383 | 1.226 | -11.3% |
| en | 80,871 | 5.573 | 3.970 | -28.8% |
| fa | 3,211 | 1.066 | 1.012 | -5.1% |
| fa | 31,471 | 7.173 | 7.153 | -0.3% |
| fa | 125,671 | 21.386 | 21.047 | -1.6% |

All 27 outputs matched in order across builds. The largest English sample
benefited most. The Persian differences were small relative to run-to-run
variation. Short samples execute inline on both builds.

For steps 13–15 the end-to-end workload is the rendered ten-page fixture
with `site.layout["bodyBytes"] = 24576` before serving it, so the content
worker can run. The release CLI uses the same 3/2 limits, saving, compressed
JSON export and verification as above. Each comparison uses three pairs in
old/new, new/old, old/new order. Compare only within a pair of builds.

[Rendered trials](evidence/issue-152-step-13.csv)

| Pages | Pairs | Step 10 s | Step 13 s | Time change | Peak tree MiB before / after | Requests before / after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3 | 6.36 | 6.58 | +3.4% | 1,145 / 1,151 | 95 / 95 |

The full audit median rose 3.4% while the median after the last browser
sample fell from 0.545 to 0.515 s. These short runs do not establish an
overall speedup. All six matched on per-path statuses, score, unmeasured
count and requests, with successful SQLite and re-export checks.

## Step 14 · Borrow text and move finding messages

Trim assembled text in its original buffer. Borrow DOM IDs and unchanged
keyword keys. Retain Unicode normalization for non-ASCII English words
and Persian spelling variants. Move owned messages directly into findings
while preserving the original field order.

[Allocation counts](evidence/issue-152-step-14-alloc.csv) use the same
content inputs as step 13 and an in-memory `Context::from_html` to isolate
the checks from worker startup. A counting wrapper around Rust's system
allocator records allocations, zeroed allocations and reallocations at the
new requested size. Counts are process-wide during a single category call,
after four warm-ups. Three samples per build. Bytes are cumulative requests,
not peak memory. The instrumented harness is excluded from time measurements.

| Language | Repetitions | Allocations before / after | Requested bytes before / after |
| --- | ---: | ---: | ---: |
| en | 20 | 1,808 / 1,189 | 114,516 / 92,802 |
| en | 200 | 9,549 / 4,070 | 268,798 / 163,128 |
| en | 800 | 35,349 / 13,670 | 782,400 / 397,129 |
| fa | 20 | 2,128 / 1,391 | 136,849 / 109,506 |
| fa | 200 | 7,276 / 2,997 | 361,246 / 211,701 |
| fa | 800 | 18,676 / 5,397 | 1,051,249 / 523,102 |

[Content timings](evidence/issue-152-step-14-content.csv) follow the step 13 protocol.

| Language | HTML bytes | Step 13 ms | Step 14 ms | Time change |
| --- | ---: | ---: | ---: | ---: |
| en | 2,091 | 0.307 | 0.234 | -23.9% |
| en | 20,271 | 1.573 | 1.130 | -28.2% |
| en | 80,871 | 4.900 | 4.351 | -11.2% |
| fa | 3,211 | 1.137 | 1.110 | -2.4% |
| fa | 31,471 | 6.940 | 8.012 | +15.4% |
| fa | 125,671 | 19.882 | 19.078 | -4.0% |

[Rendered trials](evidence/issue-152-step-14.csv)

| Pages | Pairs | Step 13 s | Step 14 s | Time change | Peak tree MiB before / after | Requests before / after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3 | 7.54 | 7.17 | -5.0% | 1,151 / 1,155 | 95 / 95 |

An initial variant had higher medians on both workloads. The final version
also tests for an empty body without normalizing the whole response,
reuses the existing JavaScript whitespace predicate, writes findings
directly into the result vector and avoids an extra lowercase ASCII copy.

[Three HTTP-only pairs](evidence/issue-152-step-14-http.csv) used the
stock 100-page fixture, no rendering and zero crawl delays. Median wall
time fell from 2.484 to 2.304 s. All 12 audits matched on per-path rule
statuses, score and unmeasured count within each workload. SQLite and
re-export checks passed. All 27 content results matched on the six
samples. Allocations dropped throughout, but the medium Persian input
took 15.4% longer. The rendered change was mostly in the browser window,
and peak tree RSS did not decrease.

## Step 15 · SQLite persistence

Keep the existing transaction and prepared insert. The comparison query
looks for distinct failed rules, so index only failures by audit, rule and
category. Page and rule filters retain their own indexes. On first open,
an existing database builds the new index before dropping the old status
index. This one-time scan is outside the fresh-database timings. Freed
pages can be reused without shrinking an existing file.

Discarded a 16-row insert experiment. In two nine-pair trials the median
save time increased from 547 to 606 ms and from 523 to 550 ms.

[Save timings](evidence/issue-152-step-15-storage.csv) use the stock
100-page loopback fixture without rendering, external links, sitemap
discovery or crawl delays. Each optimized build collected one spooled
audit before timing. After one warm-up each, alternate the order of
the builds for nine pairs, using a fresh initialized database per save.
Time only `Store::save_spooled_with`, including commit. Run SQLite quick
and foreign key checks outside timing. Compare sorted URL, category,
rule, status, score, weight, reason, advisory and scoring role across saves.

| Metric | Step 14 | Step 15 | Change |
| --- | ---: | ---: | ---: |
| Median save time | 515.8 ms | 474.7 ms | -8.0% |
| Used SQLite bytes | 18,546,688 | 17,928,192 | -3.3% |
| Indexed outcomes in the replaced index | 40,200 | 1,102 | -97.3% |

All 40,200 findings remained stored. Only four of nine pairs saved
faster, so the timing improvement is uncertain. The size reduction
was consistent across all pairs and depends on the share of failures.

[Rendered trials](evidence/issue-152-step-15.csv)

| Pages | Pairs | Step 14 s | Step 15 s | Time change | Peak tree MiB before / after | Requests before / after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3 | 7.33 | 7.32 | -0.1% | 1,156 / 1,149 | 95 / 95 |

[Three HTTP-only pairs](evidence/issue-152-step-15-http.csv) follow the
step 14 protocol. Median wall time rose from 2.371 to 2.453 s (+3.5%).
Rendered wall time was essentially flat. These measurements do not
establish an end-to-end speedup. All 12 runs passed storage and re-export
checks. Within each workload, per-path rule statuses, overall score,
unmeasured count and request totals matched.

## Follow-up 1 · Test the per-page worker

[Five pairs of 48-page audits](evidence/issue-152-review-1.csv) compare
build 15 (0a39be3) with build 16 (inline checks). Use the step 13 article
fixture with 24,576 bytes of padding requested per page. The median paired
change in wall time was −5.3% (four faster pairs), CPU time −5.2%, and
sampled peak RSS +7.1%. Keep the simpler inline path for whole audits.

[Isolated content checks](evidence/issue-152-review-1-content.csv) show the
tradeoff. Inline checks took 19.0% and 27.9% longer on English samples
of 200 and 800 repetitions and 8.4% and 18.9% longer on Persian ones.
All 27 content results matched. Each sample is the median of five batches
of ten calls after a warm-up, as in step 13. Process CPU includes setup.

All follow-ups use optimized Linux builds on the same host, without
browser rendering. Alternate the order of the two builds in successive
pairs. Report median percentage change within pairs, separately from
the per-build medians. CLI trials use a fresh database, local HTTP,
zero crawl delays, 3/2 concurrency, all 402 rules, persistence and gzip
JSON export. Check SQLite, re-export against direct output, page coverage,
rule statuses by path, score, requests and unmeasured counts outside timing.
Each export digest identifies one run, including its variable metadata.

## Follow-up 2 · Persian content

The language detector split three constant lists for every word, and
keyword analysis split the stop-word list for each candidate. Index
these fixed dictionaries once, preserving marker positions and spelling.
This isolates repeated work without attributing the earlier noisy result
to Arabic character folding.

[Six pairs per input](evidence/issue-152-review-2-content.csv), using the
follow-up 1 protocol, compare build 16 with build 17.

| Repetitions | Before ms | After ms | Paired time change | Faster pairs |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 0.840 | 0.644 | −23.0% | 5/6 |
| 200 | 5.132 | 4.298 | −15.9% | 6/6 |
| 800 | 17.411 | 15.770 | −10.0% | 6/6 |

Against [step 13 on the medium input](evidence/issue-152-review-2-baseline.csv),
all eight pairs were faster (−13.6% paired, 4.960 vs 4.207 ms per call).
Process CPU time rose 5.6% in that comparison. All 27 outputs matched.

## Follow-up 3 · SQLite with history

[Ten alternating pairs](evidence/issue-152-review-3.csv) compare release
builds 14 and 15, which differ only in the index. Use one fresh database
per build and the same 100-page HTTP workload as step 15. Save the captured
spool once to seed history, then append ten times to that same database.

| Operation | Full status index (ms) | Failure index (ms) | Paired change | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| Save with history | 597.325 | 461.071 | −22.5% | 8/10 |
| Filtered SQL read | 1.032 | 0.020 | −98.2% | 10/10 |
| Changed-rule count SQL | 13.477 | 0.467 | −96.5% | 10/10 |

For reads use the release SQLite library and production cache settings.
Time a prepared 20-row evidence query filtered by audit, rule and status
for the most frequent rule per status (pass, warning, failure, unmeasured).
Read the details column. Average 40 queries after a warm-up round. Time
12 calls to the SQL in `changed_issue_count` between the first two audits,
excluding focus categories. These are warm SQL timings, excluding dashboard
rendering, JSON decoding and network overhead. Returned counts matched.

Opening the old database with 442,200 rows via `Store::at` took 70.9 ms,
then 0.75 ms on reopen (one trial). SQLite integrity and foreign key checks
passed. Sorted per-audit finding identities, statuses and scoring fields
matched across databases and after migration. Keep the partial index.

## Follow-up 4 · Direct comparison against the pre-worker release build

Compare the saved release executable from 2a77776 (build 10) with f3c5e25
(build 17, identical production code to f9b7caf). Use the stock local
`rendered` site layout with rendering disabled, unchanged body size and
the follow-up 1 CLI protocol. No browser process was started.

| Pages | Pairs | Wall s before / after | Paired time change | Faster pairs | Peak MiB before / after | Database change |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [100](evidence/issue-152-review-4-100.csv) | 5 | 1.717 / 1.724 | +2.4% | 1/5 | 60.86 / 59.20 | −3.4% |
| [1,000](evidence/issue-152-review-4-1000.csv) | 3 | 16.899 / 17.004 | +1.6% | 1/3 | 69.49 / 67.61 | −3.7% |

All 16 runs passed coverage, stored data and report round-trip checks.
Both sizes used less peak memory and disk in every pair. Neither workload
demonstrated faster whole audits. Wall and RSS columns give independent
medians. Percentage changes are medians of the paired differences.

## Follow-up 5 · Retained optimizations and final check

The per-page worker and the slower multi-row insert experiment are both
absent. Keep the failure index for comparisons and the fixed dictionaries
for language checks. [Allocation measurements](evidence/issue-152-review-5-alloc.csv)
repeat step 14's counting protocol against build 13. The final build still
uses 13,670 vs 35,349 allocations on long English content and 5,397 vs
18,676 on long Persian content.

Remove the reservation for discarded outer whitespace. [Six alternating
rounds](evidence/issue-152-review-5-trim.csv) of 200 calls each compare
the normalization functions from builds 10, 17 and 19. All outputs match.
The English and Persian inputs repeat the step 13 sentences 200 times.
The padded input surrounds `title` with 32,768 spaces and 32,768 tabs.
The multiline input repeats `\n  text  \n  with\tspace` 1,000 times.

| Input | Build 10 µs | Build 17 µs | Final µs | Retained capacity, bytes (17 → final) |
| --- | ---: | ---: | ---: | ---: |
| English | 144.55 | 30.80 | 36.82 | 20,200 → 20,199 |
| Persian | 168.85 | 37.61 | 41.46 | 31,400 → 31,399 |
| 64 KiB of spaces | 302.23 | 77.22 | 52.39 | 65,536 → 0 |
| Padded title | 302.25 | 74.71 | 60.60 | 65,541 → 5 |
| Multiline | 165.43 | 33.28 | 37.47 | 22,000 → 21,997 |

The extra trim costs time on ordinary prose compared with build 17.
It prevents retaining large padding buffers and remains faster than
build 10 on all five inputs.

Repeat the follow-up 4 protocol with the original build 10 and final
build 19. Both rounds are reported because small time differences on a
shared host can reverse between rounds.

| Pages | Pairs | Wall s before / after | Paired time change | Faster pairs | Peak MiB before / after | Database change |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [100](evidence/issue-152-review-5-100.csv) | 5 | 1.761 / 1.688 | −3.6% | 4/5 | 61.58 / 58.70 | −3.5% |
| [1,000](evidence/issue-152-review-5-1000.csv) | 3 | 17.422 / 16.720 | −6.0% | 2/3 | 70.39 / 67.25 | −3.7% |

All 16 final audits passed the same coverage, storage and export checks.
Memory and database reductions repeated in every pair. The final round
favored the new build on time, but the preceding round favored the old
build. Do not extrapolate these timing differences to a guaranteed
speedup or to browser-rendered audits.

## Step 16 · SIMD evaluation

Keep the portable build. On an AMD EPYC 9V74, compare Rust 1.100.1
`rustc -O` with `-C target-cpu=x86-64-v3` on the step 13 sentences
repeated 200 times. Each cell is the median of seven rounds of 450
calls using `black_box`, in microseconds per call.

| Input | UTF-16 length, default / v3 | Whitespace normalization, default / v3 |
| --- | ---: | ---: |
| English | 8.65 / 4.23 | 38.29 / 38.82 |
| Persian | 17.42 / 6.74 | 41.97 / 42.67 |

The CPU target changes several features together. These timings cannot
isolate SIMD or establish a whole-audit benefit. Counting UTF-8 leading
bytes plus supplementary characters was slower than `encode_utf16().count()`
on the default target for both inputs. Neither change justifies raising
the minimum CPU requirement or maintaining a second implementation.

## Step 17 · Reuse external link workers at the memory target

An existing worker can reuse its reservation when the run or process
has exactly zero bytes left. Previously, one worker exited after its
first URL in every exact-fit trial. Check both targets before taking
the next URL. If either target drops below live reservations, workers
still yield. New workers still require a fresh reservation.

Time `external::prepare` on one offline page with 210 unique external
links, concurrency seven and a status cache returning HTTP 200 after
2 ms per lookup. Alternate build order for seven pairs using Linux
debug builds without debug symbols. All 56 runs returned all 210
statuses with no skipped links. Times are medians in milliseconds.

| Available CPUs | Run / process budget in MiB | Before | After | Faster pairs |
| ---: | --- | ---: | ---: | ---: |
| 4 | 550 / automatic | 94.38 | 87.00 | 7/7 |
| 4 | 8192 / 550 | 93.26 | 83.62 | 7/7 |
| 4 | 551 / automatic | 83.40 | 84.27 | 2/7 |
| 1 | 550 / automatic | 133.04 | 133.21 | 2/7 |

The 550 MiB fixture fits seven 42 MiB workers plus the 256 MiB base.
With one CPU, the existing worker limit is four. Neither control showed
a speedup. These test budgets leave automatic defaults unchanged.
The benchmark covers worker scheduling only. Storage writes still
apply backpressure through the bounded crawl channel. No physical
disk bottleneck was established to justify a separate controller.

## Step 18 · Memory reservation contention

Refresh the run and process targets and perform admission in one critical
section. A successful acquire, grow and release cycle now takes each
lock three times instead of five. Lock order remains run then process.
Worker batches still sample their run target at dispatch.

[Nine alternating pairs](evidence/issue-152-step-18.csv) compare the
reservation code at `162d75c` with this change. A standalone Rust 1.100.1
harness compiled the budget implementation with `-O` on Linux x86-64.
Each thread acquired 4 KiB, grew the lease by 8 KiB and dropped it.
After 2,000 warm-up cycles per thread, time 50,000 cycles per thread
from a shared barrier through join. Divide elapsed time by total cycles.
The shared run used the minimum supported budget. Independent readers
used automatic budgets and shared the process ledger.

| Threads and run budgets | Median ns/cycle before | After | Faster pairs |
| --- | ---: | ---: | ---: |
| One | 155.66 | 81.28 | 9/9 |
| Four sharing one run | 322.48 | 173.86 | 9/9 |
| Four independent runs | 329.13 | 191.87 | 8/9 |

These are throughput measurements of bookkeeping alone. They do not
predict the duration of a crawl or include allocation of page bodies.

## Step 19 · Adaptive memory and recovery

The automatic policy still follows available memory. On the 16 GiB Linux
runner, two automatic readers shared the process ledger. In 100 cycles a
reader reserved 3 GiB, the other could not exceed the remaining process
allowance by a byte, and dropping the lease restored the original capacity.
This exercised accounting without allocating a 3 GiB buffer.

In a separate harness, replace only the Linux available-memory reading.
Hold each input for 270 ms to cross the 250 ms sample interval. Repeat
the following sequence four times with both readers.

| Available MiB | Process target MiB | Observed behavior |
| ---: | ---: | --- |
| 8,192 | 7,168 | A 3 GiB reservation succeeds |
| 1,024 | 896 | Growth and new work stop until the reservation drains |
| 400 | 0 | New work remains blocked even after releasing a worker |
| 8,192 | 7,168 | Both readers regain the original headroom |

The separate `memory_pressure` integration test passed with its existing
test-only process limit. It verified journal recovery without refetching
the entry page, concurrent saves and report reads. The limit applies only
to the child process used to reproduce that test.

For actual resident memory, run the debug CLI on the healthy loopback
fixture once per row. Use eight workers, five per host, zero delays,
no rendering, external checks or sitemap discovery, and enable only
`core-title-present` and `core-h1-present`. Save to a fresh database and
export JSON.gz. Linux `ru_maxrss` covers the CLI child only.

| Pages | Run budget | Peak RSS MiB | Findings matched |
| ---: | --- | ---: | ---: |
| 10 | Automatic | 54.90 | 20 |
| 100 | Automatic | 56.82 | 200 |
| 1,000 | Automatic | 71.30 | 2,000 |
| 1,000 | 640 MiB fixture | 71.30 | 2,000 |

All four runs matched the fixture's missing title and expected H1 results.
SQLite and the export agreed on URL, rule, status, score, weight, scoring
role, message and details for every finding. SQLite quick and foreign key
checks passed. The measurements cover these two rules only and do not
establish a memory bound for full audits.

## Final comparison against main

On 2026-12-27 the reviewed branch finished the 1,000-page crawl **42.54 s
sooner**. Throughput rose from 2.54 to 2.85 pages/s. More overlapping
renders raised the sampled process group peak by 177 MiB even as the
CLI peak fell by 19 MiB. Keep automatic admission and per-host limits.
The application's memory target does not bound Chromium's resident memory.

[Measurements for all 12 runs](evidence/issue-152-final.csv) use
`758bc0f` (main, base) and `d5f4749` (branch). The table shows medians
per build, with main first in each pair. The single large pair cannot
establish variance or predict results for other websites.

| Pages | Pairs | Wall s | Time saved | CPU s | Requests | CLI peak MiB | Group peak MiB |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3 | 5.46 → 5.11 | 6.4% | 3.82 → 3.70 | 114 → 95 | 61 → 58 | 1,111 → 1,234 |
| 100 | 2 | 41.44 → 36.70 | 11.4% | 33.67 → 30.82 | 1,014 → 815 | 80 → 64 | 1,147 → 1,313 |
| 1,000 | 1 | 393.53 → 350.99 | 10.8% | 330.25 → 308.18 | 10,014 → 8,015 | 92 → 73 | 1,151 → 1,329 |

Build both revisions with Rust 1.100.1 and `cargo build --release --locked --bin sonjoo`.
Use the baseline instructions below with four workers, three per host and
both delays set to zero on loopback. Keep the same origin per size, fresh
work directories, JavaScript enabled, all 402 rules and automatic memory.
Run sequentially, alternating which build starts each pair, starting with
the branch at 100 pages and main at the other sizes. These settings isolate
throughput from deliberate pacing. Compare only within this table.

Use [observed_process](../../tests/fixtures/crawl_benchmark/runner.py)
to time the CLI through save and export. CPU includes waited children.
Sample Linux CLI VmHWM and process group RSS every 200 ms. Group RSS can
count shared pages more than once and miss detached processes or short
peaks. At 1,000 pages the final SQLite file shrank from 181.84 to 175.59 MiB
and the compressed export from 11.31 to 6.75 MiB.

### Evidence checks

- Every expected URL rendered and had browser measurements. All runs
  detected the missing title on `/category/00001`. SQLite quick checks
  and foreign key checks passed.
- Across 494,460 paired rows matched by page URL and rule ID, status,
  score, weight, reason, advisory flag and scoring role agreed. Exact
  overall scores, per-URL link scores and unmeasured counts agreed in
  every pair. Unmeasured counts were 73, 701 and 7,001 respectively.
- Live timings, random missing-page probe URLs and ordered samples of
  referring pages can vary between runs. Every sampled referrer was an
  actual source in the generated graph. The review also excluded varying
  404 responses from reuse and separated crawl permits from external
  link probe limits.
- For each run, the [verifier](../../tests/fixtures/crawl_benchmark/verify_audit.py)
  compared every finding and the complete JSON event stream with the
  saved audit's re-export. Both digests matched within all 12 runs.
  Cross-run digests include runtime observations and can differ.

## Method and reproduction

The [v1.7.2 Linux x64 CLI](https://github.com/sajaddp/sonjoo-seo-audit/releases/tag/v1.7.2)
matches the publisher's archive checksum. The extracted executable's SHA-256 was
`033346ab2c8c0c7a618275773957fe3bb9f96ac4e8697bbbc8967f3317fb237c`.
Source and fixtures were at `758bc0fcee06036f88bee02e8724e458ac1d96e8`.
The shared Debian 13 host used Linux 6.18.64 x86_64, AMD EPYC 9V74, a four-CPU
quota, a 16 GiB cgroup and overlay storage. Memory policy was Automatic.
Chromium 156.0.8078.79 rendered desktop pages. This isolated runner needed
sandboxing disabled for the synthetic loopback fixture only. Keep the sandbox
enabled on a normal host.

Use Python 3.12 from the repository root. Start the repository's rendered
fixture (seed 719777) in a separate terminal, replacing 100 with the page count.

```bash
python3 tests/fixtures/crawl_benchmark/generator.py serve rendered 100
```

Set `CLI` to the absolute path of the extracted executable and `URL` to the
printed loopback origin with a trailing slash. Use a fresh directory, database and browser per run.
This uses all default rules. The stock verifier's render mode filters to
the JavaScript category, so its timings are not directly comparable.

```bash
n=100
work=$(mktemp -d)
(
    cd "$work" || exit 1
    export SONJOO_HOME="$work/home" SONJOO_CHROMIUM=/usr/bin/chromium
    export NO_PROXY=127.0.0.1,localhost BROWSER=none
    cat > sonjoo.toml <<'TOML'
[crawler]
concurrency=3
per_host_concurrency=2
delay_ms=100
per_host_delay_ms=200
[external_links]
enabled=false
TOML
    set --
    if [ "$n" -gt 1 ]; then
        set -- --crawl --max-pages "$n" --no-discover-sitemaps
    fi
    time "$CLI" audit "$URL" --render --save --format json.gz \
        --output audit.json.gz --config sonjoo.toml --fail-under 0 "$@"
)
```

Change only `per_host_concurrency` to 3 for the local sensitivity test.
The one-page case is a single audit. Larger cases include static navigation and
links added by JavaScript. The test excludes external links and sitemap discovery to keep
the workload local and repeatable. It does not model WAN latency, heavy SPAs,
mobile captures or sustained pressure on the memory limit.

## Reading the evidence

- Wall time spans CLI launch through exit, including browser startup, SQLite save
  and gzip export. It excludes server setup and subsequent verification.
  Trials ran sequentially. Warm-ups and tracing are excluded.
- CPU seconds are user plus system time reported by Linux `RUSAGE_CHILDREN`
  from a fresh parent per trial. This includes waited descendants and can miss
  detached processes. The CLI-only counter is the last live sample.
- psutil 7.2.2 sampled the CLI and its descendants at approximately 25 ms
  intervals below 100 pages and 100 ms otherwise. The browser window runs
  from the first to last observed descendant. It includes fetching, pacing,
  waiting and overlapping work. It is not exclusive rendering time.
- Tree RSS is the maximum simultaneous sum of sampled RSS. Shared browser pages
  can count more than once, and sampling can miss spikes. CLI I/O counters
  reflect the last Linux process sample, including reaped children where
  accounted. They do not measure storage latency or physical throughput.
  File sizes are the final SQLite file and compressed direct export.
