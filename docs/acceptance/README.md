# Acceptance record

This record describes previously executed comparisons and the current local checks.

| Check | Final result | Evidence |
|---|---:|---|
| Rust tests, including actual opt-in Chromium integration | 186 passed | [tests](../validation/post-storage-tests.log), [checks](checks/post-storage-checks.json) |
| Formatting, strict Clippy, debug builds | Passed | [pipeline](checks/final-checks.json) |
| Frontend typecheck, tests and build | 55 tests passed | [tests](../validation/frontend-tests.log) |
| Reference typecheck, tests and build | 2,600 passed; 7 existing skips | [tests](../validation/reference-tests.log), [build](../validation/reference-install-build.log) |
| Same-site audit scenarios | 36; 18,413 rule/page comparisons; zero unexpected differences | [base](same-sites-base/summary.json), [extended](same-sites-extended/summary.json) |
| CLI/API/MCP and bidirectional storage | 89 paired checks; zero differences | [results](interface-checks.json), [inventory](interfaces.md) |
| Entry responses, retries and errors | 24 cases; zero differences | [results](entry-responses/summary.json) |
| Fixed report inputs × five formats | 13 × 5; all 65 semantic comparisons passed | [corpus](reports/immutable-corpus-summary.json) |
| Both real CLIs × five report formats | Healthy/broken sites; classified differences retained | [live reports](reports/live-summary.json) |
| Standalone HTML behavior | Both reports: filters, quiet sections, theme, no exceptions | [Playwright](reports/browser-checks.json) |
| URL → dashboard → report → four exports → reload/history | Both actual dashboards passed | [workflows](workflows/workflows.json) |
| Keyboard/error/cancel/compare/recovery and narrow layouts | Both at 390 px; native also at 320 px | [native](dashboard/quality-native.json), [reference](dashboard/quality-reference.json), [320 px](dashboard/quality-native-320.json) |
| Native/source browser extraction | 30 exact field comparisons across three real sites | [baseline](browser/baseline/summary.json), [diagnostics](browser/diagnostics/summary.json), [cookies](browser/cookies/summary.json) |
| Rendered crawl deadline | Coverage/completion/crawl/score match | [results](browser/crawl-deadline.json) |
| SIGINT/SIGTERM during CLI/MCP rendering | Four passed; live DevTools required before signaling; exit 130 and no live Chromium left | [results](interface-signal-checks.json) |
| Source-derived transport/config/parser/rule cases | Passed | [transport](transport/README.md), [configuration](configuration/README.md), [collation](collation/README.md), [content/parser](../GROUP2_PARITY.md) |
| Runtime and process-tree memory | Three alternating repetitions per tool/scenario | [benchmark](benchmark/README.md) |

The same-site ledgers retain **134 differing observations**: 133 live timing/random probe observations and one explicitly identified synthetic INP evidence improvement. Status, score, weight, thresholds and other stable fields remain exact. Raw rows: [base](same-sites-base/differences.json), [extended](same-sites-extended/differences.json). Strict mode rejects raw differences; semantic checks classify only named variable observations. Scoring differences are never normalized away.

The original 100-capture lifecycle evidence was preserved from the checkpoint in [tests/browser-evidence](../../tests/browser-evidence); its browser implementation is unchanged. Current recovery reran real Chromium integration, cancellation, process/profile cleanup, source extraction and strengthened live-DevTools signal tests. Chromium Headless Shell 156.0.8078.79 and matching ICU/resources were installed temporarily. No browser executable or release binary is distributed.

Recovery restored the exact 270-file checkpoint tree `fae4d92f1fdf166d94880c54b2979046adfe68d2`. The 11 MiB near-duplicate corpus was regenerated from pinned source and matched its original Git blob hash exactly. Post-checkpoint changes were verified and pushed incrementally: [native recovery](https://github.com/sajaddp/seo-audit-with-rust/commit/35bbb1a143e96a07033b6a35d59fbcc4ce8da969), [comparison/interfaces](https://github.com/sajaddp/seo-audit-with-rust/commit/3065719592c7108d2e082a35634415aa6c5f2107). The independent comparison audit additionally fixed missing saved-comparison values, distinct new/fixed failures, category ordering, completed-history filtering and unknown engine versions, with four actual-source goldens.

## Run the current checks

The tables above describe the completed comparison at the [verified checkpoint](https://github.com/sajaddp/seo-audit-with-rust/tree/90b85399bf70da291864ffb56883c6602494b5d6). The comparison scripts are preserved in that revision. Current tests replay local fixtures and exercise the Rust dashboard.

```sh
cargo test --locked --all-targets
cargo build --locked --examples
cargo build --locked
python3 scripts/check_report_corpus.py
python3 scripts/verify_entry_responses.py
python3 scripts/verify_workflows.py
```

For dashboard browser checks, install the web development dependencies with `npm ci --prefix web` and set `CHROMIUM_PATH` to a compatible browser executable.

```sh
python3 scripts/verify_workflows.py --playwright
python3 scripts/verify_dashboard_quality.py
VIEWPORT_WIDTH=320 python3 scripts/verify_dashboard_quality.py
```
