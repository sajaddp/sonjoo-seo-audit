# Configuration and custom checks

SEO Audit with Rust follows the pinned SEOmator schema. Run commands from the project directory so its `seomator.toml` can be discovered:

```sh
cargo run -- init --preset blog --yes
cargo run -- config validate
cargo run -- config --list --json
cargo run -- config crawler.max_pages 100
cargo run -- config crawler.max_pages
cargo run -- audit https://example.com --crawl --config seomator.toml --format html --output audit.html
```

`init` supports `default`, `blog`, `ecommerce`, and `ci`. `config path` displays the active paths. `config --global KEY VALUE` writes a global setting; without `--global`, editing writes `.seomator/settings.json` in the current project directory. Values support booleans, numbers, arrays, and strings.

Precedence, lowest to highest: defaults, global JSON settings, discovered or explicitly selected TOML, project JSON settings, and explicit CLI options. TOML discovery searches upward toward the home directory. A missing `--config` file is an error. Ordinary unknown keys are preserved. Misspelled CI, override, custom-check and rule-option keys are rejected with suggestions. The reserved `_runtime` object is stripped from files/settings; trusted interfaces add runtime grants after loading.

```toml
[project]
name = "Example website"
domains = ["example.com"]

[crawler]
max_pages = 100
concurrency = 3
respect_robots = true
respect_crawl_delay = true
exclude = ["/account/**"]

[ci]
fail_under = 70
min_coverage = 90

[rules]
enable = ["*"]
disable = []

[rules.override."core-canonical-present"]
priority = "high"
fail_ci = true

[rule_options."core-description-length"]
min_length = 120
max_length = 160

[rule_options."content-duplicate-near"]
include_paginated = false
include_non_indexable = false
fail_threshold = 0.8
warn_threshold = 0.6

[[custom.search]]
name = "Remove the old brand"
where = "text"
text = "Old Brand"
expect = "absent"
severity = "fail"
fail_ci = true

[[custom.extract]]
name = "Product SKU"
selector = "[itemprop=sku]"
multiple = true
```

Rule patterns support `*`; disabling takes precedence. Filtered scores are marked as incomparable to full audits. Disabled network rules do not issue probes. Overrides change report priority and CI gating without changing measured scores or statuses. `priority = "ignore"` hides findings from the action list while retaining measurements. A `fail_ci` rule excluded by categories or rule filters fails configuration validation before requests begin.

Custom search subjects are `text`, `html`, `head`, `body`, and `selector`. A selector without `text` checks element presence. `match = "regex"` uses ECMAScript regular expressions for `text` and `scope`; literal scope is a URL path prefix. Expressions run in a native isolated VM with a 50 ms interruption deadline and 64 MiB memory limit. Interrupted searches are recorded as stopped. Custom checks have no SEO score weight. A `fail_ci` search fails CI if any page fails, no page is checked, or any expression stops. Listed URLs stop at 50 while counts cover every page.

Extraction takes the first selected element, or all matches with `multiple = true`. `attribute = "content"` selects an attribute instead of text. Empty values are omitted and control characters/whitespace are cleaned. Custom CSS includes tested Cheerio positional, text, form and attribute-inequality selectors, including positional filters nested in `:not`.

## Reference checks

```sh
node scripts/generate-config-oracle.mjs ../reference
cargo test --test config_custom
cargo test --test transport_crawler
```

The source generator checks `reference/COMMIT` and executes the pinned source. Its corpus has 798 validation cases, six complete custom-check corpora, eight gate cases, 255 option cases, seven sitemap provenance/completeness cases, and seven frozen-clock cases. Tests compare complete JSON values, including severity, evidence, optional fields and counts; JSON numbers compare by numeric value. Duplicate checks cover both page roles and all pagination/non-indexable flag combinations. Near-duplicate algorithm and threshold tests are in `tests/near_duplicate_reference.rs`; external request budgets are covered separately.

Request-counter tests verify five singleton rule selections issue only entry preflight/HTML, robots.txt and sitemap discovery requests. Unrelated canonical, PDF, AMP, random-404, social-image and GEO probes remain disabled. Other regressions verify custom checks preserve scores, filtered gates fail before requests, and files cannot grant runtime capabilities. This evidence covers tested contracts; it does not establish exhaustive equivalence for arbitrary malformed CSS or V8 diagnostics.

## Fractional numeric settings

The schema accepts fractions. Capacities follow source comparisons and worker loops: `1.5` permits two pages/workers. Millisecond timers floor fractions; `max_duration_s = 0.5` remains a 500 ms deadline. Raw effective configuration stays in the run profile when it produced the rounded settings.

`node scripts/verify-fractional-config.mjs ../reference` executes the pinned CLI against a real local HTTP server and saves source evidence in `tests/fixtures/fractional-config-reference.json`.

One deliberate correction concerns fractional `timeout_ms`: Node's `AbortSignal.timeout()` rejects it, and the source catches this by silently skipping redirect preflight and the crawler's robots.txt read. Rust floors milliseconds and keeps those checks active. A regression verifies disallowed URLs remain unfetched with `timeout_ms = 1000.5`; fractional settings are never silently replaced with defaults.
