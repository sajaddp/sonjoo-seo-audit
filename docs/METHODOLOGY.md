# Audit & Validation Methodology

Sonjoo is a local website auditor. It collects HTTP, document, crawl, and optional Chromium evidence, evaluates rule-specific conditions, and calculates audit health from applicable measurements. A rule lab checks the production engine against documented fixture expectations. Separate performance workloads measure the resources used to produce an audit.

| Dimension | What it describes | Evidence needed |
| --- | --- | --- |
| Audit Health Score | Technical condition of a website within the measured scope, under Sonjoo’s scoring policy | Applicable observations, criteria, weights, and score reliability |
| Detection Accuracy | Agreement of Sonjoo’s findings with ground truth in a defined evaluation population | Independent labels, matching rules, outcomes, and measurement coverage |
| Resource Efficiency | Time and resources consumed to produce a verified audit | Equivalent workloads, effective settings, environment, and measured resource use |

Each dimension supports its own conclusion. A high website score gives no estimate of detector accuracy or resource use. A fast run gives no evidence that its findings are correct. Correct findings on a test population give no assurance about the health of a different website or the cost of auditing it.

## Scope and definitions

| Term | Definition |
| --- | --- |
| Technical website audit | An assessment of observable conditions in a defined set of URLs, responses, documents, and browser captures. |
| Audit rule | A specific check with a defined condition, applicability, prerequisites, and outcome. |
| Scoring criterion | A weighted condition in the health model. Several rules may supply evidence for the same criterion. |
| Observation | A recorded fact from a measurement, such as a response status, a resolved link target, or a text sample. |
| Finding | A rule result that interprets observations under its contract and reports a status and available evidence. |
| Verified defect | A condition established by relevant observations and the rule’s decision policy, within the measured scope. A heuristic warning can instead indicate a condition to investigate. |
| Ground truth | A reference label established independently of the detector output for a specified unit, condition, and scope. In the rule lab, the known fixture inputs and an independently defined expectation supply that reference. |
| Applicable or non-applicable | An applicable check has a relevant target and condition in scope. A non-applicable check has evidence that the condition is outside its scope. Uncertain applicability is a separate state. |
| Measured or unmeasured | A measured condition has sufficient evidence for the stated outcome. An unmeasured condition lacks a required observation or prerequisite. |
| Diagnostic or advisory | A diagnostic result records an observation outside numerical scoring. An advisory provides context or a prompt for investigation. Evidence-only results carry no numerical weight. |

Findings describe the audited responses or captures at collection time. An HTTP response can establish delivery behavior on the observed request. Search-engine index membership, canonical selection, and user experience across devices and networks require other evidence. [Reports and coverage](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/)

## Standards and scientific foundations

Rule contracts cite a source section and state what the source supports. Normative requirements define protocols or conformance within their stated scope. Official recommendations describe preferred practices. Reproducible behavior can support an observation without establishing a requirement. Sonjoo records local heuristics and their thresholds as product policy. Experimental techniques need explicit scope and validation before supporting a general conclusion. The [rule evidence matrix](SCORING_RULE_EVIDENCE.md) and [fixture contracts](../tests/fixtures/rule_validation/README.md) identify these distinctions for individual rules.

| Source | Examples of its role |
| --- | --- |
| Search engine documentation | Google documents technical eligibility and how it processes JavaScript. These sources guide interpretation of locally observed signals. [Google Search technical requirements](https://developers.google.com/search/docs/essentials/technical) · [JavaScript SEO basics](https://developers.google.com/search/docs/crawling-indexing/javascript/javascript-seo-basics) |
| Internet standards | HTTP status and header semantics, the robots exclusion protocol, and security.txt field and retrieval requirements. [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) · [RFC 9309](https://www.rfc-editor.org/rfc/rfc9309) · [RFC 9116](https://www.rfc-editor.org/rfc/rfc9116) |
| HTML and the web platform | Document elements, attributes, and iframe behavior. [HTML Living Standard](https://html.spec.whatwg.org/) |
| Accessibility standards | WCAG success criteria can motivate scoped markup and browser checks. Automated checks cover a subset of requirements. [WCAG 2.2](https://www.w3.org/TR/WCAG22/) |
| Structured data specifications | Vocabulary and representation define what can be read from markup. Search features have separate eligibility criteria. [Schema.org](https://schema.org/docs/schemas.html) · [JSON-LD 1.1](https://www.w3.org/TR/json-ld11/) · [Google structured data policies](https://developers.google.com/search/docs/appearance/structured-data/sd-policies) |

## Evidence collection and provenance

Start with the exact rule ID and affected URL. In a saved or retained report, open the finding’s per-URL evidence. The rule-page response exposes `pageUrl`, `status`, `message`, and `details`, plus `scoringRole` and `reason` where recorded. Grouped findings summarize multiple observations and can show only representative examples. [Rule evidence API](https://sajaddehshiri.ir/sonjoo-seo-audit/api/reference/)

The supporting fields depend on the rule and the collection path. Evidence can include the source and target URL, redirects, HTTP status, relevant response headers, an observed value, a markup location or selector, a text excerpt, or a bounded response body. Browser observations can identify the rendered document or frame and associated network evidence. A row’s `pageUrl` identifies the audited page. A different URL in `details` can identify the resource it references. Full raw responses and source locations are available only where captured by the applicable check. The rule contract lists the prerequisites and evidence expected for that check. [Evidence matrix](SCORING_RULE_EVIDENCE.md)

For example, a broken internal-link finding can be investigated by tracing its source page and target, then comparing the recorded target response and redirect evidence. A declared canonical or robots directive establishes the observed declaration. Its effect on crawler access or index eligibility depends on the applicable policy and supporting measurements. [Reproducible sample crawl](examples/README.md)

## Rule validation methodology

The [production registry](../assets/audit/checks.tsv) supplies rule IDs, categories, and flags to the audit engine and validation inventory. Each rule has a behavioral contract with evidence sources, prerequisites, test modes, and applicability. Deterministic fixtures define healthy and defective inputs, relevant threshold boundaries, non-applicable conditions, and unavailable evidence. The contract explains exemptions. Expectations can assert outcomes, uncertainty reasons, structured evidence, report fields, and request counts. Controlled mutations test whether changing one relevant property changes the expected result. [Rule validation guide](RULE_VALIDATION.md)

Expected outcomes derive from the fixture’s known properties, an applicable standard, or a stated local policy. The documented procedure calls for a separate reviewer to assess these expectations independently of the detector output. A content digest binds the recorded review to the contract, cases, and referenced assets. The digest verifies which inputs the record covers. Establishing who reviewed them requires separate evidence. An external evaluation needs its own labeled population and verification procedure. Passing a fixture demonstrates the expected behavior on that input. [Fixture contract and review format](../tests/fixtures/rule_validation/README.md)

The Rust rule runner uses production interpretation in context, HTTP, crawl, and Chromium modes. The separate verifier reconciles the outputs with the registry and reviewed cases. A complete run requires the applicable cases, modes, and intent outcomes, including browser execution for rules that require it. A regression can surface as an incorrect status, missing evidence, unexpected request, or an incomplete validation record. [Validation runner](../tests/rule_validation.rs) · [Artifact verifier](../scripts/verify_rule_validation.py)

## Evidence by release

The latest [stable download](https://github.com/sajaddp/sonjoo-seo-audit/releases/latest) and the most recently evaluated build can differ. Match `sonjoo --version` to the tested build below before citing a result.

| Tested build and date | Source and scope | Settings and evidence |
| --- | --- | --- |
| [v1.6.3](https://github.com/sajaddp/sonjoo-seo-audit/releases/tag/v1.6.3) · December 20, 2026 | Project validation of 400 rules in 2,535 fixture cases. No independent detection grade or performance measurement is documented for this release. | [CI run](https://github.com/sajaddp/sonjoo-seo-audit/actions/runs/50674482457/job/156365882618) on Ubuntu 24.04 with Chromium and locked dependencies. Check out `v1.6.3` and repeat the [full validation](#reproducibility-and-regression-prevention) with the [tagged fixtures](https://github.com/sajaddp/sonjoo-seo-audit/tree/v1.6.3/tests/fixtures/rule_validation). |
| v1.5.0 · December 6, 2026 | Independent CrawlCheck evaluation. 42.5 of 73 points on planted faults, with a clean comparison site. The study credited partial matches and recorded four wrong answers. | Hosted Linux, build `9db68fb1`, headless Chrome and direct access. The graded first run used `sonjoo audit <URL> --crawl --max-pages 200 --no-save --fail-under 0 --format json`. [Method](https://crawlcheck.io/research/best-ai-audit-tool#method) and [grade, raw file names and second command](https://crawlcheck.io/research/best-ai-audit-tool-round-2/evidence/grades/sonjoo.json) |

The independent grade covers only the tested sites and build. A miss in that study needs a new measurement on a newer release before it can be called fixed or still present. Passing project fixtures alone cannot establish that.

## Detection accuracy

Define one evaluation unit before counting. A unit might be a rule condition on an eligible URL, a condition on an origin, or a unique broken source-to-target link. Record the version, configuration, target population, known positives and negatives, and what qualifies as a match. Derive ground truth without using the detector output as the reference label.

| Outcome | Meaning |
| --- | --- |
| True positive (TP) | A reported positive matches a ground-truth positive. |
| True negative (TN) | An applicable, adequately measured ground-truth negative is correctly classified as negative. |
| False positive (FP) | A positive is reported for a ground-truth negative. A finding with no valid positive match can also count as an FP under a predeclared one-to-one matching protocol. |
| False negative (FN) | A ground-truth positive lacks a qualifying detection under the evaluation protocol. |

- **Precision** = TP / (TP + FP).
- **Recall** = TP / (TP + FN).
- **F1** = 2 × Precision × Recall / (Precision + Recall).

Precision is undefined with no predicted positives, and recall is undefined with no ground-truth positives. F1 in the form above is undefined if either input is undefined or their sum is zero. State any alternative convention explicitly. Without labeled negatives, TN cannot be estimated. Without a defensible positive denominator, a list of discovered defects cannot establish recall. [Classification metrics and F1](https://developers.google.com/machine-learning/crash-course/classification/accuracy-precision-recall)

For a broader evaluation, publish a matching rubric and distinguish complete matches, partial matches, incorrect findings, missed positives, and unmeasured units. Match a detection to a ground-truth unit at most once, keep duplicate counts visible, and predeclare whether extra duplicates are counted as errors. A partial-credit grade can describe how much evidence a finding supplies. Report it separately from binary recall unless the rubric defines and labels a distinct weighted measure. Report measurement coverage alongside accuracy. If the protocol counts an unmeasured known defect as an FN, retain its unmeasured label in the accounting. Representative sampling, review independent of the tool, and reporting disagreements make extrapolation more defensible. This is a recommended evaluation protocol for future datasets.

The current rule-lab verifier calculates precision and recall for the eligible, reviewed binary healthy/defect fixtures with declared adverse statuses. It excludes advisory and expected-unmeasured cases from that binary sample, counts a known defect without an adverse result as an FN, and reports unmeasured healthy cases separately from TN. Fixture pass rate also checks evidence and other assertions. Fixture metrics describe the labeled sample and do not estimate universal accuracy. [Binary metric implementation](../scripts/verify_rule_validation.py)

## Coverage and measurement uncertainty

**Crawl coverage** describes the recorded URL population. Keep discovered, attempted, measured, and uncollected URLs distinct. URL lists, accepted discovery sources, page and depth limits, time budgets, robots policies, and scope filters determine what is attempted. A completed bounded crawl can leave additional discovered URLs unmeasured. An intentionally excluded URL represents a different condition from a blocked request or a fetch failure.

**Rule coverage** describes which rules were selected, their applicability, and the measurements collected. An applicable rule can remain unmeasured if a prerequisite is missing. A static audit can complete its intended scope without browser results. A requested render that times out or cannot be collected leaves browser-dependent evidence unresolved. Read the status, reason, and scope before interpreting the result. Absence of evidence leaves a condition unresolved. Evidence of absence requires an applicable check with sufficient measurement. Unmeasured conditions cannot count as verified passes. [Coverage and reasons](https://sajaddehshiri.ir/sonjoo-seo-audit/guides/reports-and-coverage/)

## Scoring methodology

Model 11 is the active audit-health policy in this source. It assigns weighted criteria to applicable measured observations. Its importance scale reflects Sonjoo’s stated audit priorities for eligible observations. A rule result can supply a narrower scoring observation than its displayed severity indicates. Related rules share a criterion and use the lowest supported value once per document or observed origin. The model averages across measured observations, applies weighted averages across criteria and categories, and applies verified indexing or delivery ceilings where relevant. Evidence-only findings, including the security.txt disclosure check, provide no scoring points. [Complete model specification](SCORING.md) · [Scoring implementation](../src/engine/scoring.rs)

A measured score describes the recorded scope. A provisional score has relevant unresolved evidence. Reports can show a conservative lower endpoint, and a wide interval can suppress the point headline. With no valid scoring observations, an overall score is unavailable. Bounds represent outcomes consistent with the recorded evidence and applicability. They are distinct from statistical confidence intervals. Saved scores keep their recorded model and evidence. Numeric comparisons require the same scoring model and a comparable measured scope. Use the model ID recorded in the report. [Scoring applicability and reliability](SCORING.md)

## Raw and rendered content analysis

The initial HTML is the HTTP response document. The rendered document is a separate Chromium DOM observation. For comparable documents, Sonjoo samples primary text using consistent extraction, normalizes whitespace, and compares its order and block counts. It reports additions, removals, and reordering as observations. Equal samples establish what text was present at capture time. Readiness remains unresolved unless Chromium observes the configured readiness condition. Text samples alone cannot establish the server’s generation strategy. JavaScript-dependent content can be a valid delivery design.

Observed fetch or XHR responses can provide context for asynchronous changes. Their presence does not establish a causal link to a particular text block. Readable frame excerpts carry a source URL when available and are labeled as rendered-only. They lack a comparable original response. Inaccessible frames, bounded samples, and incomplete captures constrain conclusions. The report separates intentional blocks from failures. Resource blocking can leave the causes of script errors and rendered DOM changes unresolved, so these observations can remain visible without contributing to the score. Modified profiles withhold comparable lab metrics. [Rendering guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/accessibility-performance-rendering/) · [Browser capture](../src/browser.rs)

## Multilingual reliability

Language-independent checks use the applicable protocol or document structure. Examples include HTTP status, resolved URLs, and the presence of a required element. Text checks use Unicode-aware processing where implemented, including Unicode word or grapheme boundaries and canonical normalization for selected comparisons. Those boundaries alone do not provide dictionary segmentation for every writing system.

Language-dependent checks declare their prerequisites. Flesch Reading Ease, for example, requires a suitable English sample and matching document-language evidence. Unknown or mixed-language text can leave that check unmeasured. Some scripts require language-specific segmentation for reliable word counts. A language declaration is an observed signal about the document. Sonjoo does not establish comprehensive linguistic or editorial quality across languages. [Text and document evidence helpers](../src/context.rs) · [Rule-specific evidence](SCORING_RULE_EVIDENCE.md)

## Performance and resource efficiency

The stock benchmark runs deterministic loopback workloads and verifies the expected result population. It separates collection, analysis, persistence, export, and recovery where the workload supports phase measurements. Compare the same phases under equivalent settings. Record the release or source revision, exact executable or build configuration, fixture seed, OS, CPU and memory limits, browser version, crawl policy, concurrency, and effective settings. Use fresh application state, keep other intensive work idle, run warm-ups and repeated samples, and report variability and failed or inconclusive trials. [Benchmark guide](CRAWL_BENCHMARK.md)

| Metric | Measurement |
| --- | --- |
| Wall-clock time | Elapsed time across the stated workload boundary. Compilation, fixture startup, calibration, and post-run verification are outside the stock timed workload. |
| CPU time | User plus system CPU time for the worker and descendants it reaps via `wait4`. The stock report normalizes utilization to one CPU core. |
| Sonjoo peak memory | Measure Sonjoo and its helpers in isolation. Include protocol buffers, captured documents and evidence held by Sonjoo for any rendering engine. Exclude external browser processes and their children. |
| Benchmark process-tree RSS | The stock sampler takes the greater of simultaneous process-group RSS and the worker high-water mark. This diagnostic can include other processes, double-count shared pages and miss transient peaks. It cannot establish compliance with Sonjoo's memory budget. |
| Storage | Peak and final sizes within the scoped workspace. The stock runner sums logical file sizes. Label allocated bytes separately when collected, and identify the outputs included. |
| Network activity | Fixture request counts, including applicable retries, assets, and rule probes. Separate collection and analysis traffic when available. |
| Throughput | The verified number of units, such as eligible HTML pages, divided by elapsed time for the named phase. State the denominator and time boundary. |

Fixture capacity, local network conditions, and system caches matter. The stock workload calibrates the fixture and can mark a saturated or uncalibrated case inconclusive. The [benchmark guide](CRAWL_BENCHMARK.md) explains how to reproduce each workload. Distinguish the configured reservation budget, process RSS and the isolated Sonjoo cgroup peak. The cgroup includes charged file cache and kernel memory. External browser processes run separately.

### HTTP benchmark on Linux

On December 27, 2026, we benchmarked a pre-release build of Sonjoo 1.8.0
([commit faff15f](https://github.com/sajaddp/sonjoo-seo-audit/commit/faff15f978fd115941e63c4129a59df7ef8cb862))
against a local test site on a shared Linux machine.

**Crawl** fetches pages and writes a resumable journal. **Audit** starts
from scratch, crawls the site, runs all 402 selected rules, saves to SQLite
and writes a compressed JSON report. Each row below summarizes three timed runs
after one warm-up. Throughput uses the median elapsed time. The range and
maximum exclude the warm-up.

| CLI task | Pages | Median (s) | Range (s) | Pages/s | Median peak RSS (MiB) | Highest peak RSS (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Crawl | 100 | 0.097 | 0.094–0.098 | 1,033.9 | 26.2 | 26.5 |
| Crawl | 1,000 | 0.596 | 0.590–0.860 | 1,678.2 | 27.6 | 27.8 |
| Audit | 100 | 1.638 | 1.633–1.737 | 61.1 | 59.1 | 59.2 |
| Audit | 1,000 | 17.430 | 16.388–17.956 | 57.4 | 67.7 | 67.8 |

#### Larger sites

We ran each case once, without a separate warm-up. These individual times
show the cost of processing a larger site. They do not measure run-to-run
variation. Peak disk counts files visible in the run directory, sampled
every 200 ms. Allow extra space for temporary files and verification.

| CLI task | Pages | Elapsed (s) | Pages/s | Peak RSS (MiB) | Peak disk (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Crawl | 10,000 | 7.029 | 1,422.7 | 31.3 | 71.7 |
| Audit | 10,000 | 181.301 | 55.2 | 82.1 | 3,387.7 |
| Crawl | 50,000 | 35.593 | 1,404.8 | 32.3 | 350.6 |
| Audit | 50,000 | 901.923 | 55.4 | 91.9 | 17,031.5 |

[Inspect the raw measurements (CSV)](crawl-benchmark.csv) for all 20 runs, including
warm-ups. The verifier checked the exact URL set and SQLite integrity
after each timed command. Every audit found the seeded missing title on
`/category/00001`. The direct and saved reports matched within each run.
The 10,000-page audit recorded 60,000 unmeasured results across 4,020,000
rule-page rows. At 50,000 pages, 350,000 of 20,100,000 were unmeasured.
The extra unmeasured check per page was `content-duplicate-near`. This
fixture exceeded the 5,000,000 candidate-pair limit, so Sonjoo could not
assess near duplicates on any of the 50,000 pages. All URLs were processed.

#### Test conditions

- Debian 13, Linux 6.18.64 x86-64, AMD EPYC 9V74, a CPU quota equivalent to four cores and a 16 GiB memory limit. Sonjoo used Automatic memory management.
- Rust 1.100.1, Cargo release profile with the locked dependencies, Python 3.12.14 and ijson 3.6.0. Both builds used the same source commit.
- CLI SHA-256 for 100 and 1,000 pages was `38a1fefea79187c3c723b29a598425fdada6a4e2c8a753318975450fe457ad48`. For 10,000 and 50,000 pages it was `88ff732a26ab51bbdc6b8c45e2c357ac30c156958e754e52a994fc172c8c6002`.
- The `healthy` loopback fixture used seed 719777. Concurrency was 20 overall and five per host, with zero configured delays and robots enforcement on. Chromium rendering, sitemap discovery and external link checks were off.
- Each command used a fresh workspace and Sonjoo home. OS caches were left intact. Elapsed time includes CLI startup and exit. It excludes fixture startup and verification. Peak RSS uses the larger of the sampled process-group RSS (200 ms interval) and the child high-water mark from `wait4`. The fixture and verifier are outside that measurement.

The short crawl runs are sensitive to scheduling and timer resolution.
Real sites add network latency, server delays and potentially browser work.
Use these measurements for reference when repeating this workload.

#### Repeat the HTTP benchmark

Run from the repository root in Bash with Python assertions enabled.
To reproduce the recorded build, set `source_dir` to a separate checkout
of `faff15f`. The commands use the verification driver from this checkout.
Choose a temporary volume with space for the databases and both exports.

```bash
set -eu
unset SONJOO_PROCESS_MEMORY_BYTES
source_dir=${source_dir:-$PWD}
(
  cd "$source_dir"
  cargo test --release --locked --test crawl_benchmark --no-run
  SONJOO_BENCH_FIXTURE_SMOKE=1 cargo test --release --locked --test crawl_benchmark smoke -- --exact
)
work=$(mktemp -d)
python3 -m venv "$work/venv"
python="$work/venv/bin/python"
"$python" -m pip install ijson==3.6.0
measure_sonjoo() {
  "$python" -B tests/fixtures/crawl_benchmark/verify_audit.py \
    --binary "$source_dir/target/release/sonjoo" --mode "$1" --pages "$2" \
    --work "$work/$1-$2-$3" "${@:4}"
}
for mode in collection audit; do
  for pages in 100 1000; do
    for run in warmup 1 2 3; do
      measure_sonjoo "$mode" "$pages" "$run"
    done
  done
done
measure_sonjoo collection 10000 1
measure_sonjoo audit 10000 1
measure_sonjoo collection 50000 1
measure_sonjoo audit 50000 1 --disk-mib 20480 --timeout-seconds 3600
```

Check `verified` in each `receipt.json` before comparing
`measurements.wallSeconds` or `measurements.peakRssBytes`. Exclude warm-ups.
The CSV includes each audit's report digest for comparison with its saved
copy. Timestamps and local ports can change the digest between runs.

## Reproducibility and regression prevention

For a rule result, check out the matching source revision and use its locked dependencies and fixture definitions. Inspect the authored contract, expected outcomes, and referenced assets. Set `SONJOO_CHROMIUM` to a supported executable, then run the documented full validation from the repository root.

~~~sh
export SONJOO_CHROMIUM=/path/to/chromium
export SONJOO_VALIDATION_OUTPUT="$(mktemp -d)"
cargo test --locked --test rule_validation -- --include-ignored
python3 scripts/verify_rule_validation.py --input "$SONJOO_VALIDATION_OUTPUT" --require-complete
~~~

Compare the inventory and case results with the verifier’s `summary.json` and `summary.txt`. The artifacts identify the source revision, fixture digest, build fingerprint, and runtime information. CI publishes rule evidence when the selected validation run produces it. Artifact availability depends on access and retention. Use targeted regression fixtures for deliberate changes in behavior. [Commands and acceptance criteria](RULE_VALIDATION.md)

For performance, use the documented fixture generator, scenarios, and oracle, and verify any release archive against its published checksums. The workload oracle verifies the expected URL population, observed outcomes, and relevant evidence. The benchmark comparator checks compatibility and correctness before applying performance tolerances. Use the [reproduction commands](CRAWL_BENCHMARK.md) to collect fresh receipts for the revision under review.

## Limitations and non-claims

Sonjoo does not establish search rankings, search-engine indexing decisions, or AI-generated citations and recommendations. Fixture results do not establish universal real-world detection accuracy. The audit does not certify security or accessibility, establish legal compliance, or assess human credibility or E-E-A-T comprehensively. Laboratory performance samples describe the measured conditions. Interpret every result within its observed evidence, applicable configuration, and measured audit scope.
