# Reference-derived goals and tasks

Reference: seo-skills/seo-audit-skill, commit f43ba12d65898cea8f043ec2d87fc413c4ca9e0c, package 8.0.1, MIT.

## Milestones
1. Inspect and run reference source/tests; export actual rule/category registry; pin source commit and license.
2. Implement native Rust parsing, fetching, crawling, scoring and rule results (IDs, status, message, details, declared/advisory weights). Missing measurements must never become passing checks.
3. Preserve command workflow (`audit`, `crawl`, `analyze`, `report`, `compare`, `explain`, `serve`), exit codes (0 passed, 1 gate failed, 2 usage/runtime), persisted audit history, JSON/HTML/Markdown/LLM output.
4. Preserve upstream React dashboard and HTTP contracts; URL entry, run progress, results, history, comparison, export. English branding and creator footer.
5. Run reference and Rust on identical controlled sites; compare each rule's status, score, weight, message and evidence; record all discrepancies. Exercise both dashboards using Playwright; independently review integration and security; commit and push.

## Five agent assignments (created before delegation)
- Agent 1: core, technical, crawl, redirect, url rules and associated regression tests.
- Agent 2: content, social, schema, eeat, geo, legal rules and associated regression tests.
- Agent 3: images, links, perf, security rules and associated regression tests.
- Agent 4: a11y, mobile, i18n, htmlval, js rules and associated regression tests.
- Agent 5: upstream dashboard reuse, English branding/footer, native report renderers, browser workflow verification support.
- Integrator: shared models/context, fetching, scoring/caps, CLI, persistence, HTTP service, differential harness, setup/README, independent audit, GitHub publication.

## Acceptance evidence
`cargo fmt --check`, `cargo check`, `cargo test`, clippy, reference typecheck/tests/build and smoke audit, same-site differential artifacts, Playwright URL-to-report/export/reload checks, push verification. Unsupported features and genuine mismatches remain explicitly documented, never silently treated as passes.

## Completion milestones after the full-parity review

The same five agents continued against the pinned implementation instead of replacing its behavior with a new design:

| Track | Source-derived completion tasks |
|---|---|
| Foundation and browser | Native Chromium/CDP, rendered DOM, desktop/mobile measurements, interaction diagnostics, axe, coverage, lifecycle cleanup, shared crawl inventory and configured link graph |
| Transport and crawling | Guarded cancellable DNS/HTTP, redirects, retries and host scheduling, robots, sitemap provenance, URL filters, snapshots, deadlines and persistent link cache |
| Interfaces and persistence | All CLI command surfaces, configuration/output precedence, compatible SQLite/crawl records, MCP schemas and cancellation, authenticated local API/SSE |
| Configuration and content | TOML validation/presets/options/overrides/custom checks, source-derived parser/rule edge cases, frozen clocks, source collation and entry-response refusal tests |
| Dashboard and reports | Preserve the reference UI/report layout, English identity/footer, native format renderers, Playwright workflows/quality checks, measured performance and documentation |
| Integrator | Wire the five tracks, differential execution of both tools, scoring and result-shape parity, final independent audit, reproducible evidence and GitHub publication |

Acceptance requires actual source/native executions on the same URLs, rule/page findings and evidence, category/overall scores, CLI exit/error behavior, report formats, and a Playwright URL-to-report path. Browser collection must execute real Chromium; unsupported measurements stay unscored. Timing and randomized identifiers remain visible as raw differences. Deliberate resource/security bounds and measured improvements are documented separately in PARITY.md.

The final independent audit found and corrected advisory-only category scoring, single-page rate-limit retries and non-HTML refusal order, configured link-score normalization, browser flag precedence, status fallback cancellation, and duplicate allocations of shared crawl data. The final acceptance evidence is recorded in PARITY.md and docs/acceptance; no release distribution is produced.
