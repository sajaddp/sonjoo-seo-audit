# Content, social, structured data, E-E-A-T, AI and legal parity

The native implementation covers all 89 reference rules in these six categories.
Source: `seo-skills/seo-audit-skill` at
`f43ba12d65898cea8f043ec2d87fc413c4ca9e0c` (MIT; see `reference/UPSTREAM_LICENSE`).

`tests/group2_reference.rs` checks the actual rule inventory, missing-measurement
semantics, several upstream regressions and 48 exact rule result goldens generated
by executing the pinned reference. The golden comparisons include status, score,
message, reason and every evidence field; they do not discard evidence to obtain a
match. Regenerate after preparing the pinned reference:

```sh
node scripts/generate-group2-goldens.mjs ../reference
cargo test --test group2_reference
```

The end-to-end differential runs in `parity-artifacts` additionally cover these
rules against the same HTTP fixture sites as the other categories. Those fixtures
are evidence for the exercised cases, not proof of equivalence on arbitrary sites.

Known implementation differences beyond those fixtures:

- Invalid non-empty JSON-LD reports `serde_json` syntax error wording in
  `schema-valid.details.invalidScripts[].error`; upstream uses Node's
  `JSON.parse` wording. The rule still distinguishes all-invalid (fail) from
  partially invalid (warn) and empty JSON-LD has the same explicit message.
- Near-duplicate comparison computes exact Unicode word-trigram Jaccard similarity
  among eligible pages, using the reference's first-500-word window. It does not
  use upstream's MinHash/LSH candidate pruning; unusually large, repetitive crawls
  can therefore have different performance/candidate-limit behavior. This must not
  be represented as verified large-crawl parity.
- Transport errors and refused external requests can have platform-specific error
  wording. A resource that could not be measured remains `not-measured`.

The engine runs solely in Rust. Node is used only to build the retained upstream
React dashboard and to execute the reference/browser validation tooling.
