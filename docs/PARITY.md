# Parity status

Reference: SEOmator 8.0.1 at `f43ba12d65898cea8f043ec2d87fc413c4ca9e0c` (MIT).
Development port: SEO Audit with Rust 0.1.0. Validation date: 2026-11-23.

This is measured development parity, **not a complete drop-in replacement**.
The upstream source/tests were read and executed. The source-derived plan and
five agent assignments are retained in [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md).

## Observed CLI parity

Both real CLIs ran on the same controlled HTTP sites with browser rendering off.
Each rule/page comparison includes ID, status, score, weight, advisory/reason,
message and evidence. All category scores, overall scores and exit codes matched
in these exercised cases.

| Scenario | Rule/page results | Status matches | Reference/Rust score | Exit code |
|---|---:|---:|---:|---:|
| healthy | 398 | 398 | 89/89 | 0/0 |
| broken | 398 | 398 | 49/49 | 1/1 |
| empty | 398 | 398 | 30/30 | 1/1 |
| noindex | 398 | 398 | 20/20 | 1/1 |
| redirect | 398 | 398 | 89/89 | 0/0 |
| js-shell | 398 | 398 | 85/85 | 0/0 |
| rich | 398 | 398 | 90/90 | 0/0 |
| crawl | 1592 | 1592 | 87/87 | 0/0 |

Total: **4,378 rule/page results**,
**4,378 matching statuses**.
The final run retained **29 raw rule-level differences**;
all 29 were live elapsed-millisecond readings or the
random nonexistent-page probe URL. No unexpected rule-level differences remained.
These raw differences are preserved in [validation/parity-differences.json](validation/parity-differences.json).
The only semantic normalizations are explicitly enumerated in the
[summary](validation/parity-summary.json); status, threshold and scoring differences
are never normalized away. `--strict` still reports these raw differences.

The golden suites execute actual pinned upstream rule functions: 624 core/URL/
redirect results, 48 content/social/schema/E-E-A-T/GEO results, 658 image/link/
performance/security results, 3,030 accessibility/mobile/i18n/HTML/JS results and
20 complete link-graph results. Golden comparisons retain status, messages and
all evidence fields. These 4,380 comparisons cover concrete branches, not every
possible website or configuration.

## Browser and report verification

The actual reference React dashboard is reused. Playwright verified both servers
on the same target: URL entry → run progress → persisted report → HTML/Markdown/
JSON/LLM downloads → reload → history. Both had 398 rule rows and zero console or
uncaught page errors. API checks also covered tokens/origins/Host/frame guards,
invalid options, persistence, unsaved-run save, comparison, evidence pagination
and deletion. CLI checks exercised help, invalid input, CI exit 1, explain,
stored crawl/analyze, report and compare. Evidence: [validation/workflows.json](validation/workflows.json).

Both CLIs were also compared in all five output formats on healthy and broken
sites. A second test rendered the same raw reference input through both report
implementations: JSON was byte-identical; Markdown, LLM and terminal semantic
comparisons matched; the expanded HTML comparison differed only in its two
intentional branding fields. HTML names/descriptions/fixes, scope, 398 cards,
queue text/points, next-grade wording, fonts and filters were checked. A separate
Playwright test exercised both HTML reports' filters, quiet sections and theme.
See [validation/report-summary.json](validation/report-summary.json).

The terminal layout is native and not byte-identical. Generated HTML preserves
the reference design system but is not a byte-identical serialization. Markdown
uses escaped page URLs and an attribution footer. XML uses a fresh untrusted-data
nonce. Actual-CLI differences additionally include integral-float JSON encoding,
timestamps and two optional JavaScript `undefined` evidence keys that disappear
when the upstream object is serialized; native reports do not invent them.

## Remaining gaps

| Area | Remaining behavior |
|---|---|
| Browser measurements | Native browser collection is unavailable. `--render`/`--cwv`, mobile rendering and synthetic interactions fail explicitly; browser-only UI options are disabled. Their rule logic can consume injected fixture measurements, but that is not live-browser support. Default no-render rows preserve upstream not-measured behavior. |
| Configuration/custom checks | No TOML configuration, presets/init/config editing, rule overrides/options or custom searches/extractions. Explicit/discovered local `seomator.toml` is rejected for audit instead of silently ignored. |
| Other CLI surfaces | No MCP server, Electron packaging, upstream DB migrate/restore, or release packaging. Doctor/help/terminal text, some auxiliary flags and machine-error details are not exact upstream equivalents. |
| Network scheduling | No upstream 429/503 retry/backoff, adaptive host abandonment or persistent external-link cache. Blocking OS DNS and in-flight reads obey system/request limits but cannot always cancel immediately. Implicit proxies are disabled to keep checked DNS addresses tied to sockets; explicit proxy configuration is unsupported. Some older checks still use GET where upstream uses HEAD, so unusual servers can differ. |
| Crawling | Inclusion/exclusion configuration, all upstream URL-filter normalization and crawler resume behavior are incomplete. Native crawl snapshots are not upstream-compatible. Custom `crawl --output` snapshots currently require moving to the default crawl directory before `analyze` can find them. |
| Sitemaps | Traversal is bounded to 20 documents and 50,000 URLs; depth/partial-read coverage metadata differs in complex or truncated sitemap trees. XML metadata, duplicates, CDATA/entities and document provenance are retained, without external entity expansion. |
| Rule edges | Invalid JSON-LD syntax uses serde_json error wording. Near-duplicate content uses exact word-trigram Jaccard rather than upstream MinHash/LSH candidate pruning, affecting large-crawl behavior. Transport failures can have platform-specific evidence wording. See [GROUP2_PARITY.md](GROUP2_PARITY.md). |
| Storage/API | Native SQLite schema/home is separate; upstream histories are not imported. IDs, engine identity and timestamps differ. Some API error details and SSE heartbeat encoding differ (comment keepalive versus named upstream heartbeat event). |
| Reports | Intentional project branding/attribution, terminal layout, safe Markdown escaping, numeric representation and optional in-memory `undefined` fields prevent byte-level interchangeability. |

Public live smoke audits of `https://example.com` were attempted in both tools;
both failed because the execution environment could not resolve the host.
Successful network parity claims therefore refer to the controlled local sites,
not unrestricted public-site validation.

## Reproduction and checks

See README for Rust setup, cargo commands, reference preparation and the complete
URL-to-report flow. The final checks passed: 81 Rust tests, 55 frontend tests,
Rust formatting, Clippy with warnings denied, debug build, frontend typecheck/build,
reference typecheck/build and 2,600 upstream tests (7 upstream skips), differential
site/report harnesses and Playwright workflows. Logs are retained in
[validation](validation). No release executable or installer was produced.
