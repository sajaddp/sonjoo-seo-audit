# External-link ordering

The pinned source orders equal-reach external links with JavaScript `localeCompare`. Its tested Node runtime resolves that operation to en-US, variant sensitivity, punctuation retained, numeric ordering off and caseFirst=false (ICU 78.3).

`src/collation.rs` caches a compiled ICU4X collator with those settings. Both external-link priority selection and report extras use it. URLSearchParams sorting remains separate.

```sh
node scripts/generate-collation-oracle.mjs ../reference
cargo test --lib collation::tests
```

The executed-source fixture contains 188 distinct strings and all 35,344 pairwise comparison signs, plus a stable sorted result. It covers printable ASCII URL punctuation, mixed-case paths, numeric strings, encoded Unicode, raw Unicode and canonical-equivalent sequences. The generator records source commit, Node/ICU versions and resolved collation settings in `tests/fixtures/collation-reference.json`.

API documentation: [ICU4X CollatorBorrowed](https://docs.rs/icu_collator/2.4.0/icu_collator/struct.CollatorBorrowed.html).
