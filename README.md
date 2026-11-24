# SEO Audit with Rust

A native Rust port of [SEOmator](https://github.com/seo-skills/seo-audit-skill), following its source and tests at commit [`f43ba12d65898cea8f043ec2d87fc413c4ca9e0c`](https://github.com/seo-skills/seo-audit-skill/tree/f43ba12d65898cea8f043ec2d87fc413c4ca9e0c), version **8.0.1**.

The engine implements **398 rules across 20 weighted categories**, guarded HTTP collection, crawling, scoring and CI gates, optional Chromium measurements, TOML configuration and custom checks, SQLite history, a local web dashboard, reports and an MCP server. The dashboard retains the reference React interface and visual system. Its English footer reads **Created by Sajad Dehshiri**.

This is a development project. No release executables, installers or Electron package are provided. [Parity and remaining limits](docs/PARITY.md) distinguishes verified source behavior, intentional improvements and input/platform boundaries; matching tested fixtures is not a proof of equivalence on every website.

## Development setup

Install [Rust through rustup](https://rustup.rs/) and a C compiler/linker for bundled SQLite, QuickJS and compression dependencies. Validation uses Rust **1.100.0**; `rust-toolchain.toml` selects stable Rust with rustfmt and Clippy, and `Cargo.lock` records application dependencies.

```sh
git clone https://github.com/sajaddp/seo-audit-with-rust.git
cd seo-audit-with-rust
rustup show
cargo build --locked
cargo test --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo run -- self doctor
```

These commands build the local debug executable. SQLite is bundled; no database server is required. Checked-in `web/dist` assets let a Rust checkout serve the dashboard without Node.js. Node.js and npm are needed when editing the frontend or running reference/Playwright comparisons, rather than for the Rust audit runtime.

### Optional browser measurements

Install Chrome, Chromium or Chromium Headless Shell. The engine discovers common installed executables; an explicit path can be supplied:

```sh
SEO_AUDIT_CHROMIUM=/path/to/chromium \
  cargo run -- audit https://example.com --render --no-save
```

Browser rendering is opt-in. Ordinary audits work without it. `--render` (or `--cwv`) collects rendered HTML, lab web-vitals readings, axe accessibility results, assets, JavaScript/CSS coverage and diagnostics. Add `--mobile` for mobile parity or `--simulate-interaction` for synthetic interaction measurements:

```sh
cargo run -- audit https://example.com --render --mobile
cargo run -- audit https://example.com --render --simulate-interaction
```

Unavailable or failed measurements are reported explicitly and remain unscored. The dashboard exposes browser options according to the server's detected capabilities. Lab and synthetic readings are not real-user field data.

## URL to report

### Local web dashboard

```sh
cargo run -- serve --port 7360 --no-open
```

1. Open **http://127.0.0.1:7360** and select **New audit**.
2. Enter an HTTP(S) URL. Choose a single page or **Crawl linked pages**, categories and optional browser measurements. **Save to history** is enabled by default.
3. Select **Run audit** and follow the progress. **Stop** cancels an in-flight audit; **Start over** returns to the form.
4. The report shows the score, caps and measurement gaps, ranked fixes, severity, evidence, affected pages, category results and custom checks. Filters and expandable checks expose individual findings.
5. Use **Export** to download **HTML, Markdown, JSON or LLM** reports.
6. Open **History** to revisit a report or compare audits of the same domain. Saved reports survive reloads and server restarts.

An unsaved run opens the same report screen and can be exported or saved while retained in memory. Temporary save errors stay visible and can be retried. Download or save a retained result before starting another run.

The dashboard binds to loopback. Its API uses a fresh launch token through an HttpOnly, SameSite=Strict cookie or `X-SEOmator-Token`, with Host, Origin and embedding checks. The owner-readable `serve.json` file is removed on graceful shutdown.

### CLI reports and CI

```sh
# Terminal findings and a saved history entry
cargo run -- audit https://example.com

# Export a standalone report
cargo run -- audit https://example.com --format html --output audit.html
cargo run -- audit https://example.com --format markdown --output audit.md
cargo run -- audit https://example.com --format json --output audit.json
cargo run -- audit https://example.com --format llm --output audit.txt

# Bound the scope or avoid saving history
cargo run -- audit https://example.com --crawl --max-pages 20 --concurrency 3
cargo run -- audit https://example.com --categories core,technical --no-save
cargo run -- audit https://staging.example.com --staging

# CI gates: score, coverage and configured fail_ci checks
cargo run -- audit https://example.com --crawl --fail-under 70 --min-coverage 90
```

Formats are `console`, `json`, `html`, `markdown` and `llm`. HTML preserves the reference report design and embeds its assets. LLM reports delimit site-authored text as untrusted data. JSON preserves full measurements, while text formats bound long evidence lists and point to the complete JSON output.

Completed audits are saved by default; `--no-save` disables history persistence. A failed score/configured CI gate returns exit **1** and still produces its report. Successful audit gates return **0**; audit usage/configuration/runtime errors return **2**. `--fail-under` defaults to 70. Coverage, staging waivers and incomplete measurements are visible in the report, rather than silently counted as passes. Use command-specific `--help` for all options and exit behavior.

### Crawl now, analyze later

```sh
cargo run -- crawl https://example.com --max-pages 10
cargo run -- analyze --latest --json
cargo run -- analyze <crawl-id> --json --no-save
```

Crawl snapshots are written under the working directory's `.seomator/crawls`. Run `analyze` from the same project directory. `crawl --output BASE_DIR` uses `BASE_DIR/.seomator/crawls`, following the reference convention. Snapshots use the reference shape with additive native evidence; source-generated snapshots can also be analyzed. Analysis reuses saved entry-page HTML, although rules that verify linked resources can still make requests.

### History and rule descriptions

```sh
cargo run -- report --list
cargo run -- report --list --format json
cargo run -- report <audit-id> --format json
cargo run -- compare example.com --json
cargo run -- compare example.com --against <audit-id> --fail-on-regression
cargo run -- explain core-title-present
cargo run -- explain --list core --json
cargo run -- db stats
```

## Configuration and custom checks

The reference-compatible project filename is `seomator.toml`. Configuration is discovered upward from the working directory or selected with `--config`. Precedence is defaults, global settings, TOML, project settings and explicit CLI options.

```sh
cargo run -- init --preset blog --yes
cargo run -- config validate
cargo run -- config --list --json
cargo run -- config crawler.max_pages 50
cargo run -- audit https://example.com --config seomator.toml
```

Example additions to a project configuration:

```toml
[rule_options."core-description-length"]
min_length = 120
max_length = 160

[rules.override."core-title-present"]
priority = "high"
fail_ci = true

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

Rule enable/disable patterns, priorities, eligibility and per-rule thresholds follow the source schema. Overrides affect presentation/CI decisions without rewriting measured SEO scores. Custom search/extraction results appear in the dashboard and reports; they carry no SEO score weight. ECMAScript regex execution is isolated and bounded. See [configuration details and examples](docs/CONFIGURATION.md).

## MCP

```sh
cargo run --quiet -- mcp
```

This starts the JSON-RPC server on stdin/stdout for an MCP host. Its source-compatible tools are `audit_url`, `audit_status`, `cancel_run`, `list_audits`, `get_audit`, `get_findings`, `compare_audits`, `list_rules` and `explain_rule`. Register the command with an absolute manifest path when the host starts outside this checkout:

```sh
cargo run --quiet --manifest-path /absolute/path/seo-audit-with-rust/Cargo.toml -- mcp
```

MCP restricts private destinations by default. A person configuring the server can grant a specific `--allow-host HOST:PORT`, or use `--allow-private` when appropriate. Browser rendering over MCP requires the explicit private-destination grant because browser pages can initiate additional requests. Configuration files cannot grant these runtime permissions.

## Storage and request boundaries

The default application directory is `~/.seo-audit-with-rust/`, separate from the upstream default. `SEO_AUDIT_HOME` selects another directory; `SEOMATOR_HOME` is accepted as a compatibility fallback. It contains SQLite history, settings and caches. History uses source-compatible audit tables and retains native raw evidence; crawl snapshots remain project-local as described above. Saved HTML, evidence and URLs can include data from the audited site.

Requests permit HTTP(S), validate redirects, pin checked DNS addresses, and bound retries, deadlines, response/decompression sizes and request budgets. An explicitly selected private entry origin can be audited without granting unrelated private destinations. Browser HTTP requests use the same guarded transport; direct browser networking is restricted. Explicit proxy configuration and Electron packaging are outside this deliverable. See [parity details](docs/PARITY.md) for precise exercised behavior and remaining boundaries.

## Frontend development

```sh
npm ci --prefix web
npm run typecheck --prefix web
npm test --prefix web
npm run build --prefix web
cargo run -- serve --no-open
```

Commit rebuilt `web/dist` after UI changes. These are static web assets, not release executables. The retained React implementation, fonts, artwork and report assets keep their upstream/third-party notices. See [dashboard and reports](docs/DASHBOARD_AND_REPORTS.md).

## Reproduce validation

```sh
./scripts/prepare-reference.sh .reference
cargo build --locked --all-targets
cargo test --locked
python3 scripts/parity.py --reference .reference --semantic
python3 scripts/compare_reports.py --reference .reference
python3 scripts/check_report_corpus.py
```

The same-site harnesses run both real tools on identical controlled sites and retain raw reports, exits and every difference. They compare rule/page IDs, severity, evidence, messages, scores and report structures. The immutable report corpus has 13 source inputs across all five formats; source-derived tests also cover configuration, custom checks, JSON-LD, MinHash/LSH, crawler/network behavior and interface contracts.

For actual browser workflows, install Playwright Chromium or select an existing executable:

```sh
(cd web && npx playwright install chromium)
CHROMIUM_PATH=/path/to/chromium \
  python3 scripts/verify_workflows.py --reference .reference --playwright
CHROMIUM_PATH=/path/to/chromium \
  python3 scripts/verify_dashboard_quality.py --reference .reference
```

The tests enter a URL, run the audit, download reports and verify history/reload on both dashboards. Extended checks cover cancellation, error recovery, keyboard controls, comparison and native unsaved-result recovery at narrow widths. [Acceptance evidence](docs/acceptance) and [the parity report](docs/PARITY.md) record actual checks and limitations. Performance measurements use alternating source/native runs and sampled whole-process-tree RSS; debug results are observations, not release-performance promises.

To repeat the three-run single-page, four-page crawl and rendered-page measurements:

```sh
python3 -m pip install psutil
python3 scripts/benchmark.py --reference .reference \
  --chromium /path/to/chromium --samples 3
```

The benchmark isolates data directories, alternates tool order, records the binary hash, and retains all raw reports and process measurements under `parity-artifacts/benchmark`.

## License and attribution

This project is MIT-licensed; see [LICENSE](LICENSE). The pinned reference's copyright and MIT notice are retained in [reference/UPSTREAM_LICENSE](reference/UPSTREAM_LICENSE) and [web/UPSTREAM_LICENSE](web/UPSTREAM_LICENSE). Report font licenses are under [assets/report](assets/report); browser collector licenses/notices are under [assets/browser](assets/browser). Upstream authors retain their attribution. Project branding and the dashboard footer credit **Created by Sajad Dehshiri**.
