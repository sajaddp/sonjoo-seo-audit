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

## Completion status

The five assigned rule/UI/report tracks were integrated. Native CLI and dashboard workflows, both-tool fixture parity and Playwright checks passed; native browser collection and other drop-in parity gaps remain explicitly tracked in PARITY.md. An independent review corrected transport compression/DNS/cancellation, crawl-delay/deadline/sitemap metadata and history aggregation. No release binaries were produced.
