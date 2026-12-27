# Sonjoo SEO Audit Roadmap

No items are currently scheduled.

[Open issues](https://github.com/sajaddp/sonjoo-seo-audit/issues?q=is%3Aissue%20is%3Aopen) · [GitHub Project](https://github.com/users/sajaddp/projects/4)

## Planning new work

- Assign each approved issue to one group. Record dependencies, count shared work once and keep group identifiers stable.
- Estimate engineering effort in points (1, 2, 3, 5, 8, 13 or 21). Rate user pain separately from 1 (minor inconvenience) to 10 (critical disruption) based on severity, frequency and available workarounds.

## Verification and maintenance

Before advancing to the next level, review the completed work independently.

- Verify every issue against its acceptance criteria and relevant comments. Resolve and retest blocking findings before closing the issue.
- Run applicable formatting, lint, type, build and test checks. Cover failure paths, regressions and compatibility with saved audits and public interfaces.
- Check affected dashboard, CLI, HTTP API, MCP and export workflows. Keep unavailable measurements separate from zero values and confirmed failures.
- Compare execution time, throughput, memory and disk usage against a reproducible baseline. Preserve bounded processing, audit accuracy and evidence coverage at every level.
- Review privacy, permissions, credential handling and external data transfers. Keep core audits usable without optional services.
- Update affected documentation and examples. Ensure the corresponding pull requests have merged into `main` and the project reflects verified progress.

Remove an issue from this roadmap only after its implementation has merged and its requirements have been verified. Keep unresolved items, remove empty groups and levels, and update the remaining estimates.
