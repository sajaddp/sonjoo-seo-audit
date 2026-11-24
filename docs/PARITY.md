# Reference parity and measured improvements

Reference: [SEOmator 8.0.1](https://github.com/seo-skills/seo-audit-skill/tree/f43ba12d65898cea8f043ec2d87fc413c4ca9e0c), pinned to `f43ba12d65898cea8f043ec2d87fc413c4ca9e0c` (MIT).
Project: SEO Audit with Rust 0.1.0. Validation date: 2026-11-24.

The implementation follows the reference source, command contracts, rule registry, dashboard and report design. It contains 398 registered rules across 20 weighted categories. The original task breakdown and five agent assignments are in [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md). This document distinguishes exercised parity from deliberate changes and remaining limits; finite tests cannot establish equality on every website.

## Implemented surfaces

- Native Rust collection, HTML/context extraction, rule execution, category/overall scoring, advisory and not-measured handling, score caps, crawl coverage and CI gates.
- Actual Chromium/CDP rendering, desktop/mobile HTML, web-vitals attribution, trusted synthetic interaction, axe, assets, JavaScript/CSS coverage and page/console/request diagnostics. Browser availability is probed rather than inferred from an executable name.
- Cancellable HTTP/DNS, guarded redirects and browser fulfillment, rate-limit retries, host scheduling, robots, configured URL filtering, sitemap provenance and partial inventories, persistent external-link cache and bounded crawl deadlines.
- TOML discovery and validation, presets/init/config, rule enable/disable/options/overrides, custom search/extraction and source-compatible regular-expression behavior.
- CLI audit/crawl/analyze/report/compare/explain/serve, configuration and database commands, MCP, saved history and compatible source database/crawl records. Stored-page analysis preserves the source's behavior instead of inventing a graph analysis that its analyze command does not perform.
- Authenticated local dashboard/API/SSE, run/cancel, evidence pagination, history/comparison, save/delete and exports. The reference React UI and report structure are retained with English project branding.
- JSON, HTML, Markdown, LLM XML and terminal reports, generated natively. No Node.js audit-engine subprocess is used; Node.js is only needed for frontend development and reference/browser acceptance tests.

## Acceptance evidence

Final same-site and interface results are retained under [acceptance](acceptance). The harnesses execute the pinned tool and Rust tool against the same local fixtures and compare rule/page IDs, severity/status, score, declared/advisory weight, reason, messages, evidence, category/overall scores, stable result fields and CLI exit/error behavior. Every raw difference is retained; only named live timings and randomized probe suffixes are classified as variable.

The resumed final run passed **186 Rust tests**, **55 frontend tests**, and **2,600 reference tests** (seven existing upstream skips), formatting, strict Clippy and debug/frontend/reference builds. Eight base plus 28 extended same-site scenarios compared **18,413 rule/page results** with **zero unexpected differences**. The raw ledger retains 134 observations: 133 named timing/random probe differences and one explicit synthetic INP evidence improvement. The interface matrix passed **89 paired checks**, the entry/error matrix **24 cases**, and four live-DevTools interruption cases left no live Chromium processes. Four additional executed-source comparison goldens cover imported history and changing findings.

The report corpus uses 13 actual-reference inputs across five formats (65 comparisons), including crawl scope, score caps, snapshot, override/ignore and missing-measurement cases. Identical-input JSON and terminal output are checked separately from live audit differences. HTML branding/footer and escaped Markdown/LLM nonces are explicitly accounted for. Live report checks run both real CLIs on healthy and broken pages.

Playwright drives both actual dashboards from URL entry through audit completion, report details, four downloads, history and reload. Additional dashboard checks cover narrow mobile widths, overflow, keyboard/focus state, double submission, filtering and navigation. The required creator footer is checked. Browser lifecycle tests execute real Chromium, validate measured HTML/diagnostics against the actual reference, test cancellation and private-origin sentinels, and check context/process/profile disposal.

Source-derived fixtures additionally cover the individual rule groups, configuration, custom checks, JSON-LD parser behavior, near duplicates, transport/crawler/robots/sitemap normalization, snapshot clipping and Node/ICU collation. These are concrete branch tests, not a claim of an exhaustive proof of all HTML, JavaScript, HTTP or CSS inputs.

## Improvements and intentional differences

| Area | Behavior |
|---|---|
| Identity | English project name, creator attribution, native version and a separate default application home. Upstream copyright and third-party license notices remain intact. |
| Dashboard recovery | Unsaved runs use the complete report view with export/save/retry. Transient start/save errors stay actionable. The retained layout is tested at 390 px and native recovery/overflow also at 320 px. |
| Browser INP | When the pinned attribution collector omits a real interaction reading on newer Chromium, native Event Timing evidence can be retained with explicit synthetic/provenance metadata. The rule remains not-measured and unscored when the reference would not score it; an observation is never silently promoted to a pass. |
| Resource use | Shared crawl, sitemap and external-link inventories avoid per-page copies. Compiled regexes are bounded and cached. Requests, response/decompression sizes, parser/regex execution, queues and browser resources are bounded. Performance is measured, not assumed from the implementation language. |
| Network isolation | Browser requests use checked Rust HTTP fulfillment and a rejecting direct-network proxy. Unrelated private browser origins, workers and WebSockets are restricted. Explicit HTTP(S) network modes and host allowlists remain available as documented. |
| Unsafe parser inputs | Pathologically deep JSON-LD, non-finite numeric literals and unrepresentable escaped surrogate strings are reported with explicit unscored diagnostics rather than false syntax failures. Ordinary valid deep JSON and JavaScript numeric rounding are reference-tested. |
| Fractional TOML timeouts | Valid fractional timeout settings are safely converted to native clock resolution instead of reproducing the reference's AbortSignal integer exception. Fractional capacity settings preserve source ceiling behavior and the raw run profile. |
| Reports | Deliberate branding, safe Markdown URL escaping, LLM untrusted-data nonces, JSON integral-number representation and serialized JavaScript undefined fields can prevent byte equality. Semantic differences remain visible in the comparison artifacts. |

## Remaining limits

- Live elapsed times, paints, event timings, generated IDs/nonces, native engine identity and timestamps are inherently different. Timings are not normalized when they change status, scoring or other stable evidence.
- Standard Retry-After values, HTTP dates and known legacy Date.parse cases are tested. Every malformed string accepted by V8's permissive historical date parser is not exhaustively reproduced.
- Browser-native exotic protocols and every CSS selector/JavaScript grammar combination are not exhaustively verified. Native request/response/parser limits can reject unusually large inputs that the source would attempt to retain.
- Explicit proxy configuration and Electron desktop/release packaging are outside this local Rust CLI/dashboard deliverable. Source command warning/no-op behavior is preserved where the pinned CLI itself does not implement an advertised crawler switch; native library resume support is tested separately.
- Low-level operating-system/DNS/TLS library error wording can differ outside exercised cases; typed categories and source hints are retained.
- Debug benchmark results show lower sampled native memory but slower wall time on the exercised workloads; this is a remaining performance limitation, not a speed improvement. See [benchmark](acceptance/benchmark/README.md).
- Linux is the exercised development platform. No release executables, installers or platform certification are provided.
- Both tools attempted a public `https://example.com` smoke audit and both encountered environment DNS failure. Successful same-site network parity results therefore refer to controlled HTTP test sites, including actual Chromium rendering, rather than unrestricted public-site validation.

See [README](../README.md) for setup, commands and the complete URL-to-report workflow, [CONFIGURATION.md](CONFIGURATION.md) for configuration details, and [DASHBOARD_AND_REPORTS.md](DASHBOARD_AND_REPORTS.md) for UI/report acceptance.
