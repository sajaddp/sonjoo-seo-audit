# Dashboard and report implementation

The dashboard preserves the React screens, components, design tokens, interactions,
HTTP adapter, artwork and tests of upstream SEOmator at
`f43ba12d65898cea8f043ec2d87fc413c4ca9e0c` (MIT). The product name, creator footer and Rust command are updated; recovery
behavior is described below. `web/UPSTREAM_LICENSE` preserves the upstream notice.
`web/upstream-types.d.ts` is the reference's bundled declaration contract, not a
second audit runtime. The only copied runtime TypeScript outside React consists
of pure presentation helpers: verdicts, fix wording, rule-result classification,
coverage wording, and custom-result formatting. All fetching, rule evaluation,
scoring, persistence, HTTP routes and report rendering run in Rust.

## Rebuild the dashboard

```sh
npm ci --prefix web
npm run typecheck --prefix web
npm test --prefix web
npm run build --prefix web
```

The generated `web/dist` directory contains static web assets, not a release
binary. Rust serves these files locally. The dashboard's HTTP-only web workflow
is the target; Electron packaging is outside this project.

## End-to-end dashboard regression

Install Chromium for Playwright, then run the harness while the dashboard and
controlled test website are running in the same environment:

```sh
(cd web && npx playwright install chromium)
BASE_URL=http://127.0.0.1:7360 TARGET_URL=http://127.0.0.1:9000 \
  node tests/dashboard.mjs
```

`CHROMIUM_PATH` can select an already installed Chromium executable.
`EXPECT_RUST=false` runs the same workflow against the pinned upstream dashboard.
`PLAYWRIGHT_REPORT` selects the JSON evidence path. The harness enters a URL,
starts the audit, follows progress to the saved report, downloads all four report
formats, reloads the saved report, and checks its history entry. It rejects
uncaught browser exceptions and malformed or empty downloads.

## Native reports

`src/reports.rs` renders JSON, terminal, Markdown, HTML and LLM XML directly in
Rust. JSON preserves the caller's full raw result or saved audit-detail object.
Other formats display the result member when given an audit detail. Weighted
scores, finding messages, evidence, not-measured status, page attribution and
score-cap reasons are carried through.

`assets/report/styles.css`, `script.js` and `fixes.json` were extracted from the
same pinned reference. The CSS includes the original design tokens and inline
Geist/Geist Mono Latin variable fonts. Their OFL notices are included alongside
them. Reports remain usable without a network connection.

HTML and Markdown escape site-authored content. XML quotes site text in
per-report nonce-stamped untrusted blocks and strips invisible control sequences.
Terminal output strips controls that could otherwise change a terminal title or
execute terminal escape sequences.

Report output is a native port rather than byte-identical to upstream. Branding
and timestamps differ. HTML retains the upstream visual system, sidebar, score,
fix queue, category progress, filter tabs and folded quiet rules; detailed parity
results and the remaining intentional differences are recorded in the project parity report.

## Report differential harness

```sh
cargo build --example render_report
python3 scripts/compare_reports.py --reference ../reference \
  --binary target/debug/seo-audit-with-rust
```

The harness starts its own controlled test website, runs both real CLIs on the
same healthy and broken pages in every format, and retains raw output, errors,
exit codes, and every differing field. It then renders the exact same raw
reference JSON through the upstream renderer and the native renderer to isolate
reporting differences from rule/measurement differences. The upstream adapter
is built from the pinned source by `scripts/reference_renderers.mjs`; it is never
used by the Rust application. A development-only Rust example provides the
native adapter.

The HTML comparison inspects score and queue wording, rule IDs, statuses,
messages, names, descriptions, advice, page scope, page selectors, categories,
headings, fonts, and branding. It does not claim pixel equality. LLM comparison
normalizes only the explicitly recorded random nonce. All original bytes remain
available. `--strict` fails when any semantic/structural difference remains,
including intentional project branding.

To exercise the generated HTML reports themselves in a real browser:

```sh
REFERENCE_REPORT=parity-artifacts/reports/healthy.shared-input.reference.html \
RUST_REPORT=parity-artifacts/reports/healthy.shared-input.rust.html \
  node tests/reports.mjs
```

This checks failure/not-measured filters, quiet sections, the appearance toggle,
and uncaught browser errors for both implementations. `CHROMIUM_PATH` selects
an existing compatible Chromium or Chromium Headless Shell when needed.


## Expanded source acceptance and recovery behavior

The retained upstream screens now also display unsaved runs using the same report
view, allow downloads and retries after a save failure, and keep start/cancel/save
errors visible. The product name wraps within the existing toolbar at phone sizes.

```sh
cargo build --example render_report
cargo test --test report_reference
python3 scripts/check_report_corpus.py
CHROMIUM_PATH=/path/to/chromium python3 scripts/verify_dashboard_quality.py \
  --reference ../reference
VIEWPORT_WIDTH=320 CHROMIUM_PATH=/path/to/chromium \
  python3 scripts/verify_dashboard_quality.py --native-only
```

The immutable report corpus contains 13 frozen measurement inputs and all 65
actual pinned-source outputs: five formats covering custom searches/extractions,
broken-link bounds/asides, internal link scores, configured priority/ignore,
crawl status/scope, caps/staging waivers, hostile text, snapshots, all-pass,
all-unmeasured, live undefined evidence and exact/binary/large-number rounding.
The comparator retains raw outputs and each difference. It compares complete
console bytes and Markdown content, LLM structure, and HTML cards, score/queue,
filters, quiet summaries and custom/link-score/broken-link sections. Required
branding, Markdown escaping and random LLM nonces are explicitly accounted for.

`render_live` preserves two proven undefined properties in live source objects
for human CLI output. Serialized JSON and saved report rendering stay unchanged.

Advanced Playwright drives real APIs on both dashboards at 390px: temporary HTTP
start error, keyboard menu focus/End/Escape, two audits and comparison, cancellation
of an actual slow request, and recovery. Native acceptance additionally covers a
retained unsaved report, JSON download, injected transient save error, retry,
persistence/reload and the full flow at 320px. The pinned UI's save-disabled
completion remains on the form; reusing the report screen fixes that source bug.
Test HTTP failure injection is explicit and never replaces the real audit,
cancellation or persistence calls.
