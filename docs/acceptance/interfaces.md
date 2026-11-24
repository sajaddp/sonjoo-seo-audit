# Interfaces and storage acceptance

Reference: `f43ba12d65898cea8f043ec2d87fc413c4ca9e0c`, SEOmator 8.0.1. The source helper executes the actual pinned SQLite, StoredCrawl and ProjectDatabase APIs. Its output-target oracle extracts and executes the unchanged `resolveOutputTarget` function from pinned `src/commands/audit.ts`. `node scripts/reference_interfaces.mjs comparison-cases` regenerates `tests/fixtures/comparison-reference.json` by saving audits with the actual source storage APIs and reading their persisted comparisons.

## Executable checks

- `cargo test --bin seo-audit-with-rust interface_tests`: all 16 commands and 77 flags (72 top-level plus five nested), including short aliases and hidden flags; 12 executed-source output-target goldens; fractional configured capacities/timeouts; browser suppression and last-flag semantics.
- `cargo test --lib server::`: seven tests for route/method inventory, tokens, nested strict options, exact error metadata, eight-stream limit, disconnect/stalled-consumer cleanup and graceful SSE shutdown.
- `cargo test --lib storage::tests`: transactional history roundtrip, aggregation, source-style SQL deletion without native-copy resurrection, saved comparison nullability, completed-only history, and four executed-source comparison goldens (new/fixed failures, mixed per-page observations, missing rules and category order). Unknown engine versions do not trigger model-change warnings; comparison reads do not create rows.
- `cargo test --lib mcp::tests`: nine tool descriptors/argument validation and JavaScript signed/prefix cursor behavior.
- `cargo test --lib errors::tests`: exact source code/message/hint envelopes for observed empty/rate-limited entry errors and honest unknown-error reporting.
- `python3 scripts/verify_interfaces.py`: 89 paired runtime cases covering rich SQLite hydration in both directions, native dual-writing read by upstream, ProjectDatabase HTML, both StoredCrawl producers consumed by both actual analyzers, report filters/plain tables, JSON/plain comparison/trends, all nine MCP descriptor schemas, known errors, findings/LLM/explanations, signed/trailing cursors, actual completion/busy/cancellation, strict HTTP errors/pagination/exports/drilldown/domain history, all 18 route purposes, actual initial single/crawl states, and seven CLI output-target flows.
- `python3 scripts/verify_signal_cleanup.py --chromium <working executable>`: audit/MCP × SIGINT/SIGTERM, requiring a profile `DevToolsActivePort` handshake and a successful live `/json/version` response before signalling, then requiring exit 130 with no surviving live Chromium descendants. The test scans `/proc/*/stat` because this environment omits task `children` files.

Fresh evidence is recorded in `interface-checks.json`, `interface-differences.json` and `interface-signal-checks.json`. Normalization is limited to security nonces, independent localhost server ports, run IDs and wall-clock timestamps; findings, evidence, severity, summaries, lifecycle states, errors and report content remain exact. JSON numbers compare by numeric value.

## Registered CLI inventory

| Command | Flags | Exact source flag inventory |
| --- | ---: | --- |
| `audit` | 25 | `-c, --categories <list>`, `-j, --json`, `-f, --format <type>`, `-o, --output <path>`, `--crawl`, `-m, --max-pages <n>`, `--concurrency <n>`, `--timeout <ms>`, `-v, --verbose`, `--render`, `--cwv`, `--no-cwv`, `--mobile`, `--simulate-interaction`, `--staging`, `-r, --refresh`, `--resume`, `--config <path>`, `--no-save`, `--save`, `--json-report`, `--fail-under <n>`, `--min-coverage <pct>`, `--max-duration <s>`, `--ignore-crawl-delay` |
| `serve` | 11 | `-p, --port <n>`, `--no-open`, `-v, --verbose`, `--audit <url>`, `--crawl`, `-m, --max-pages <n>`, `--cwv`, `--no-cwv`, `-c, --categories <list>`, `--mobile`, `--simulate-interaction` |
| `init` | 3 | `--name <name>`, `--preset <type>`, `-y, --yes` |
| `crawl` | 5 | `-m, --max-pages <n>`, `-r, --refresh`, `--resume`, `--output <path>`, `-v, --verbose` |
| `analyze` | 10 | `-c, --categories <list>`, `--latest`, `--no-save`, `--save`, `--json-report`, `-j, --json`, `-v, --verbose`, `--staging`, `--config <path>`, `--fail-under <n>` |
| `report` | 4 | `--list`, `--project <name>`, `--since <date>`, `--format <type>` |
| `compare` | 4 | `--against <auditId>`, `--trend`, `-j, --json`, `--fail-on-regression` |
| `mcp` | 3 | `--allow-private`, `--allow-host <host:port>`, `--config <path>` |
| `explain` | 2 | `--list [category]`, `--json` |
| `config` | 5 | `--global`, `--local`, `--list`, `--config <path>`, `--json` |
| `db` | 0 | — |
| `db migrate` | 3 | `--dry-run`, `--archive`, `--no-backup` |
| `db stats` | 1 | `-v, --verbose` |
| `db restore` | 0 | — |
| `self` | 0 | — |
| `self doctor` | 1 | `-v, --verbose` |

`interface-inventory.json` maps every flag to its executable registration check and command-level behavior evidence. It also records the complete 18-route method/path/purpose inventory.

## Deliberate differences

- Product branding/version/repository and Rust-specific setup/doctor checks identify **SEO Audit with Rust**. Its wordmark replaces the original ASCII brand while retaining Config/Auditing/category/elapsed information.
- Native data defaults to `~/.seo-audit-with-rust`, with `SEO_AUDIT_HOME` and upstream `SEOMATOR_HOME` support. Existing native data is preserved and dual-written transactionally to compatible upstream tables.
- Snapshots retain true depth and additive frontier metadata; pinned CLI snapshots hardcode depth zero. Credential response headers are omitted and safe cookie attributes retained.
- Migration/archive/restore refuses to overwrite existing backup or current data. Source JSON remains by default; per-input transactions let valid files continue around malformed inputs.
- Source MCP deliberately refuses rendering unless `--allow-private` is present; native preserves that response. Native transport additionally bounds DNS and enforces destination policy for actual requests. MCP input lines are capped at 1 MiB.
- Hidden CLI `--resume` remains the source's explicit no-op warning. Actual native crawler-library resume is tested separately.

These cases establish observed parity, not exhaustive coverage of every possible URL, historical schema or malformed protocol input. The final parity report covers broader rules/browser/report checks.
