# Validation evidence

Executed against reference f43ba12d65898cea8f043ec2d87fc413c4ca9e0c.

- Rust: cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings, cargo test --locked, cargo build --locked.
- Frontend: npm typecheck, Vitest and Vite build.
- Reference: npm typecheck, Vitest (2,600 passed / 7 skipped) and build.
- Differential: python3 scripts/parity.py --reference ../reference --semantic (exit 0; 4,378 matching statuses/category scores/overall scores/exit codes; only 29 declared dynamic raw rows).
- API, CLI and both dashboards: python3 scripts/verify_workflows.py --reference ../reference --playwright (exit 0).
- Both-CLI and same-input reports: python3 scripts/compare_reports.py --reference ../reference --binary target/debug/seo-audit-with-rust (observational exit 0; actual differences retained).
- Standalone HTML reports: Playwright filters, quiet sections and theme; zero exceptions.

Playwright used an official Debian Chromium headless-shell 156.0.8078.79 extracted temporarily because the system Chromium launcher required a Unix socket denied by this execution environment. No privileged install was used and no browser executable is committed. Set CHROMIUM_PATH to your Chromium executable when reproducing.

The report differential's strict mode intentionally fails on recorded branding/dynamic/representation differences. See ../PARITY.md for boundaries and remaining feature gaps. Raw full HTML/report artifacts can be regenerated; only summaries, differences and check logs are retained here.
