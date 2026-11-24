# Configuration acceptance

Pinned source: `f43ba12d65898cea8f043ec2d87fc413c4ca9e0c` (SEOmator 8.0.1). Executing that source generates the committed fixture in `tests/fixtures/config-custom-reference.json`.

| Contract | Source cases | Result |
| --- | ---: | --- |
| Validation, unknown keys, suggestions, ranges and types | 798 | Match |
| Complete custom search/extraction corpora | 6 | Match |
| Score/rule/custom/coverage gates | 8 | Match |
| Effective configurable rule behavior | 255 | Match |
| Sitemap provenance and completeness | 7 | Match |
| Frozen evaluation time | 7 | Match |
| Locale comparison signs | 35,344 across 188 strings | Match |
| Stable locale sorting | 188 strings | Match |

Thirteen config/custom integration tests, twelve group1 tests and the collation test cover these contracts. The collation fixture records Node's actual en-US/variant defaults and ICU 78.3. The generated cases compare complete JSON values, including optional fields, messages, severity and evidence; JSON numbers compare by value. Defaults and all four presets also match.

```sh
node scripts/generate-config-oracle.mjs ../reference
cargo test --test config_custom
node scripts/generate-collation-oracle.mjs ../reference
cargo test --lib collation::tests
python3 scripts/verify_entry_responses.py --reference ../reference --output parity-artifacts/entry-responses
```

The entry-response CLI corpus checks 24 cases with exact errors, valid report fields, request counts and Accept headers. See `../entry-responses/summary.json` for the latest recorded run. Separate request-counter regressions verify disabled rules issue no unrelated probes and custom checks leave scores unchanged.

Intentional differences are explicit in `docs/CONFIGURATION.md`: `_runtime` capabilities cannot come from files, regex execution has an additional memory cap, and fractional timeout rounding retains robots/preflight protection instead of copying the source's silently skipped checks. Arbitrary malformed CSS/regex diagnostics are not claimed to be exhaustively equivalent.
