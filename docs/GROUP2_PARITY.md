# Content, social, structured data, E-E-A-T, AI and legal parity

The native port covers the 89 rules in these six categories from upstream
`f43ba12d65898cea8f043ec2d87fc413c4ca9e0c` (MIT;
`reference/UPSTREAM_LICENSE`). The rule runtime is Rust.

`tests/group2_reference.rs` retains the initial rule-inventory, missing-reading
and source-regression cases. Expanded source-generated corpora verify:

- `tests/near_duplicate_reference.rs`: nine multilingual shingle sets and all
  128 MinHash values, eleven complete LSH corpora (including 640 template/copy
  pages), candidate budgets, reverse input, UTF-16 URL ordering, and eight
  whole-rule cases for eligibility, thresholds and the 20-URL evidence limit.
- `tests/jsonld_reference.rs`: 107 parser cases and 110 HTML cases across all
  18 schema rules. Valid 128/200-level JSON, malformed types, graphs, multiple
  scripts, syntax diagnostic wording, UTF-16 positions and IEEE-754 numeric
  rounding at 2^53/i64/u64/exponent boundaries are compared with the actual source.
- `tests/config_custom.rs`: per-rule options, candidate eligibility and duplicate
  comparisons. Disabled social image and GEO checks do not issue their probes.

```sh
node scripts/generate-near-duplicate-goldens.mjs ../reference
node scripts/generate-jsonld-goldens.mjs ../reference
cargo test --test near_duplicate_reference --test jsonld_reference
```

Five additional source-accepted JSON fixtures record intentional native safety
boundaries: numeric overflow beyond finite JSON numbers, isolated escaped UTF-16
surrogates, and nesting past 256 levels. Their schema readers return
`not-measured`, weight zero, and an explicit resource/representation diagnostic;
they never falsely classify these valid JavaScript values as malformed JSON.
Audited scripts are not evaluated to parse JSON-LD.

These tests establish parity for the exercised branches, rather than universal
proof for arbitrary websites or every possible JavaScript value. Transport error
wording may differ by platform; an unread resource stays unmeasured.
