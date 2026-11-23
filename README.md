# SEO Audit with Rust

A native Rust development port of [SEOmator](https://github.com/seo-skills/seo-audit-skill), pinned to commit [`f43ba12d65898cea8f043ec2d87fc413c4ca9e0c`](https://github.com/seo-skills/seo-audit-skill/tree/f43ba12d65898cea8f043ec2d87fc413c4ca9e0c), package version **8.0.1**.

The Rust engine implements the reference's **398 registered rules across 20 weighted categories**, HTML parsing, guarded HTTP requests, bounded crawling, scoring/caps, SQLite history, a local HTTP dashboard, and JSON/HTML/Markdown/LLM/terminal reports. The dashboard reuses the pinned reference React interface, with English project branding and the footer **Created by Sajad Dehshiri**.

This is a **development version**, with measured parity and explicit remaining gaps. Browser measurement collection (`--render`, Core Web Vitals, mobile rendering, axe and code coverage), TOML configuration/custom checks, MCP/Electron, and upstream database migration are not complete. Unsupported browser/configuration requests fail explicitly; missing measurements remain unscored. Read [docs/PARITY.md](docs/PARITY.md) before treating this as a drop-in replacement. No release executables or installers are published.

## Rust development setup

Install a stable Rust toolchain with [rustup](https://rustup.rs/). Development checks were run with **rustc/cargo 1.100.0**. The toolchain file requests stable Rust, rustfmt and Clippy; `Cargo.lock` pins the application dependencies. A C compiler/linker is needed for bundled SQLite and compression dependencies.

```sh
git clone https://github.com/sajaddp/seo-audit-with-rust.git
cd seo-audit-with-rust
rustup show
cargo build --locked
cargo test --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
```

The repository is private: use a GitHub account with access. `cargo build` creates a local debug executable under `target/debug`; it does not create a release distribution. SQLite is compiled from the bundled source, so a separate database server is unnecessary.

## Complete URL-to-report workflow

### Local dashboard

Built web assets are committed so a normal Rust development checkout can serve the dashboard without installing Node.js.

```sh
cargo run -- serve --port 7360 --no-open
```

1. Open **http://127.0.0.1:7360** in your browser.
2. Select **Run audit**, enter a complete `http://` or `https://` URL, and choose single-page or crawl mode.
3. Start the audit and follow its progress. Browser-only options are disabled because this port cannot collect those measurements yet.
4. The completed report shows the health score, score-cap explanations, category results, severity, evidence, affected pages and suggested fixes. A missing measurement is separate from a warning or failure and has weight zero.
5. Use **Export** to download **HTML, Markdown, JSON or LLM** output.
6. Return to **History**, reopen the saved report, or compare two audits of the same domain. Reports survive browser reloads and server restarts. Unsaved runs can be exported or saved while retained in memory.

The dashboard binds only to loopback. Its API requires a fresh per-launch token supplied as an HttpOnly, SameSite=Strict cookie or `X-SEOmator-Token` header; Host, Origin and embedding checks are enforced. `serve.json` is owner-readable and removed on graceful shutdown.

### CLI

```sh
cargo run -- audit https://example.com --no-cwv
cargo run -- audit https://example.com --format json --output audit.json
cargo run -- audit https://example.com --format html --output audit.html
cargo run -- audit https://example.com --format markdown --output audit.md
cargo run -- audit https://example.com --format llm --output audit.txt
cargo run -- audit https://example.com --crawl --max-pages 20 --concurrency 3
cargo run -- audit https://example.com --categories core,technical --no-save
cargo run -- audit https://staging.example.com --staging
```

Browser rendering is opt-in upstream and unavailable here. `--no-cwv` is accepted for script compatibility. `--cwv`, `--render`, `--mobile`, and `--simulate-interaction` return an explicit unsupported-feature error. Do not interpret them as implemented merely because corresponding rule logic exists.

By default, completed audits are saved. `--no-save` disables history persistence. `--fail-under 70` is the default score gate: exit **0** means passed, **1** means a measured gate failed, and **2** means usage/configuration/runtime failure. A report is still produced when the score gate fails. Crawl coverage can be gated with `--min-coverage`; `--max-duration` records partial coverage when its deadline is reached. Robots rules and a Crawl-delay capped at 10 seconds are honored, with `--ignore-crawl-delay` available explicitly.

```sh
cargo run -- report --list
cargo run -- report --list --format json
cargo run -- report <audit-id> --format json
cargo run -- compare example.com --json
cargo run -- compare example.com --against <audit-id> --fail-on-regression
cargo run -- compare example.com --trend --json
cargo run -- explain core-title-present
cargo run -- explain --list core --json
cargo run -- self doctor
cargo run -- db stats
```

Fetch pages separately, then analyze their stored HTML:

```sh
cargo run -- crawl https://example.com --max-pages 10
cargo run -- analyze --latest --json
cargo run -- analyze <crawl-id> --json --no-save
```

`analyze` uses the saved HTML rather than refetching the entry pages. Rules that verify linked resources can still make HTTP requests. Native crawl snapshots/history are versioned separately from the upstream files; they are not interchangeable. Custom `crawl --output` snapshots are written to that directory; the current `analyze` command reads the default crawl directory.

## Data and network behavior

Data is stored in `~/.seo-audit-with-rust/`; set `SEO_AUDIT_HOME` to choose another directory. The port uses its own SQLite schema and never migrates or overwrites upstream `~/.seomator/audits.db`. History and exports may contain audited URLs including query strings. Cookie values are excluded from cookie findings and saved crawl headers.

HTTP requests allow only HTTP(S), validate every redirect, bound redirects/body/decompression sizes, cache within an audit, and pin DNS answers to checked addresses. A private entry target such as `http://127.0.0.1:8000` is allowed at its pinned addresses; other private destinations are blocked. Implicit environment proxies are disabled to preserve the DNS-pinning guarantee. See the parity document for timeout, retry and proxy limitations.

## Dashboard development

Node.js 24 and npm are used for frontend development and browser/reference tests, not for the native audit engine at runtime.

```sh
npm ci --prefix web
npm run typecheck --prefix web
npm test --prefix web
npm run build --prefix web
cargo run -- serve --no-open
```

Commit rebuilt `web/dist` assets after changing the dashboard. See [docs/DASHBOARD_AND_REPORTS.md](docs/DASHBOARD_AND_REPORTS.md) for frontend provenance and report details.

## Reproduce reference and parity checks

The upstream source and tests were read and run at the pinned commit. Its resolved npm dependency lock is retained at `reference/package-lock.json`; its actual registry/category metadata is retained alongside it.

```sh
./scripts/prepare-reference.sh .reference
cargo build --locked
python3 scripts/parity.py --reference .reference --semantic
python3 scripts/compare_reports.py --reference .reference --binary target/debug/seo-audit-with-rust
```

The differential harness starts controlled healthy, broken, empty, noindex, redirect, JavaScript-shell, rich-markup and four-page crawl sites. Both real CLIs receive the same URLs and options. It compares every rule ID/page, status, score, declared weight, advisory/reason, message and evidence, plus category/overall scores and exit codes. Raw differences remain visible in `parity-artifacts`. `--semantic` permits only explicitly listed live millisecond readings and random nonexistent-page probe suffixes; `--strict` rejects even those expected raw differences.

The report harness runs both CLIs in all five formats and also renders the **same raw reference result** through both reporters, separating renderer differences from engine differences. Branding/nonces and remaining representation differences are recorded, not silently removed.

For browser validation, install Chromium or point `CHROMIUM_PATH` to a compatible executable:

```sh
(cd web && npx playwright install chromium)
python3 scripts/verify_workflows.py --reference .reference --playwright
# Example for an existing browser:
CHROMIUM_PATH=/path/to/chrome python3 scripts/verify_workflows.py --reference .reference --playwright
```

This runs token/origin/validation/persistence/API checks, then uses Playwright on **both dashboards**, from URL entry through completion, all four exports, reload and history. The scripts start all server processes themselves. Test evidence and remaining parity gaps are summarized under [docs/validation](docs/validation) and [docs/PARITY.md](docs/PARITY.md).

## Attribution and license

This is an independent port, not an official SEOmator product or a claim of affiliation. Upstream software, UI, artwork, report assets, rule metadata and derived tests originate from SEOmator and are used under its **MIT license**. The upstream copyright and permission notice are preserved in [LICENSE](LICENSE), [reference/UPSTREAM_LICENSE](reference/UPSTREAM_LICENSE), and [web/UPSTREAM_LICENSE](web/UPSTREAM_LICENSE). Font OFL notices are retained in `assets/report/`. Brand references identify the implementation being ported.
