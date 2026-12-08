# Independent rule validation

Sonjoo's rule lab verifies all 399 built-in rule IDs across 20 categories with deterministic cases and the production audit engine. Each case tests a specific observable behavior. The [rule evidence matrix](SCORING_RULE_EVIDENCE.md) connects the catalog to the technical evidence, applicability and scoring rationale. The [scoring methodology](SCORING.md) explains how measured results affect the active model.

## Where to make changes

- `assets/audit/checks.tsv` and `engine::registry()` identify the rules and render requirements. The registry supplies the coverage inventory.
- `src/rules/` contains the production detectors. `src/engine/scoring_policy.rs` and its modules define scoring roles, weights, and applicability.
- `tests/fixtures/rule_validation/<category>.json` holds each rule's behavioral contract, evidence sources and reviewed cases. The [fixture format reference](../tests/fixtures/rule_validation/README.md) defines inputs, expectations, review digests and evidence assertions.
- `tests/rule_validation.rs` runs the cases through the real engine. It reuses `tests/fixtures/sites.py`, `tests/fixtures/browser_sites.py` and the loopback transport fixtures.
- `scripts/verify_rule_validation.py` combines run artifacts and checks completeness against the registry and reviewed fixtures.

## Define a case from the evidence

Write the expected status and structured evidence from a documented requirement, a stated heuristic or a reproducible behavior. Include the relevant inputs and prerequisites. Record the source section and the basis for using it. For local heuristics, state the actual policy and its limits.

Cover healthy and defective inputs, relevant boundaries, scope exclusions and unavailable evidence. The contract explains an intent that does not apply. Assertions should distinguish observed evidence from uncertainty. A ranking, field Core Web Vital, legal compliance conclusion or page's standing in an AI product requires evidence beyond the local fixture. Source material is reviewed when defining cases and remains independent of test execution.

Use the actual outcome fields for each contract. For example, the missing-title fixture removes the HTML document title and checks `core-title-present`, the affected page URL and `details.found: false`. Findings outside scoring keep their status and any recorded reason while reporting zero weight and a null score. `scoringRole` distinguishes diagnostic and advisory findings from unmeasured checks and checks of absent or unknown applicability. Archived results retain their original evidence and model ID.

Review changes to the expected results separately from changes to the implementation. For a rule whose contract or cases changed, generate its review digest from the final inputs and record the independent review.

```sh
python3 scripts/verify_rule_validation.py --review-digest core-title-present
```

## Choose a test mode

| Mode | Production behavior checked |
| --- | --- |
| Context | Real rule interpretation of explicit HTML, response metadata or supplied measurement inputs. Synthetic metric values can exercise threshold boundaries. |
| HTTP | Fetcher and request behavior against controlled responses, including headers, redirects, failures and locally verified TLS. |
| Crawl | Collection and cross-page reasoning on small deterministic URL graphs. Check relevant requests as well as result evidence. |
| Browser | Chromium collection and rule interpretation for rendered markup, mobile parity, accessibility, JavaScript and lab performance. Use stable evidence and ranges for inherently variable timings. |

Use loopback fixtures, bounded timeouts and isolated temporary state. Keep HTTPS trust scoped to the test transport. Use the existing Chromium harness for checks that require a browser.

## Commands and CI

Run the fast suite from the repository root.

```sh
cargo test --locked --test rule_validation
```

Run the complete suite with a supported local Chromium executable and a fresh output directory.

```sh
export SONJOO_CHROMIUM=/path/to/chromium
export SONJOO_VALIDATION_OUTPUT="$(mktemp -d)"
cargo test --locked --test rule_validation -- --include-ignored
python3 scripts/verify_rule_validation.py --input "$SONJOO_VALIDATION_OUTPUT" --require-complete
```

When `SONJOO_VALIDATION_OUTPUT` is set, the runner writes the inventory and case results. The verifier checks the data and writes `summary.json` and `summary.txt` to that directory by default. Review failing or missing requirements by rule and case ID. The fast suite omits the Chromium cases. Complete validation requires each applicable case and mode to pass.

The Linux runtime CI route uploads its rule validation evidence, including evidence from a failed run. CI coverage and case pass rates describe these fixtures. Binary healthy/defect cases also report false-positive and false-negative counts within the explicitly labeled sample. Add reviewed cases with a new rule or an intentional semantic correction. [CI coverage](CI.md) · [Crawl benchmark](CRAWL_BENCHMARK.md)
