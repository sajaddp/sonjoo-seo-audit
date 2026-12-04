# Sonjoo roadmap

This is an ordered backlog, not a feature list or a release commitment. Keep
Sonjoo accurate, local-first, lightweight, secure and easy to maintain.
Prioritize technical SEO value, user reach, confidence, implementation effort
and dependencies; see [RICE prioritization](https://www.intercom.com/blog/rice-simple-prioritization-for-product-managers).
The order is qualitative because usage and effort estimates have not been
measured. Finish each item before expanding its scope.

Product principle: make Sonjoo exceptionally capable without transferring
technical complexity to the user. Start with the user's real problem and
the smallest actionable solution. Provide sensible defaults, progressive
disclosure of advanced options, evidence-backed recommendations and a clear
way to verify repairs. Seek comprehensive coverage of essential technical
SEO workflows and equally usable human and agent interfaces. Address
substantiated gaps from independent reviews rather than optimizing for
ratings, feature counts or superficial parity.

See the [current feature guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/) for
supported capabilities. Scientific validity, correct findings and reliable
operation within supported limits guide future work. Reuse the shared Rust
pipeline, SQLite, existing profiles and report interfaces.

## P0 — Confirmed correctness defects (fix before the next release)

The [v1.3.0 production benchmark](benchmark-results/current.md) reproduced
the following defects in the published Linux x64 executable. Preserve the
recorded findings and address their root causes before adding new features.

- [ ] **Deterministic click-depth measurement.** Fix the `links-depth`
  result changing with concurrent response completion order on an unchanged
  link graph. The existing shortest-path calculation is overwritten by the
  first-discovered queue depth when sitemap discovery is disabled. A
  ten-page reproduction yields depth 4 (warning) or depth 6 (failure) for
  the same target whose observed shortest path is four links. Separate
  traversal scheduling depth from measured internal-link distance; use one
  authoritative shortest-path calculation for equivalent graph evidence.
  Check affected rule evidence, crawl inventory and architecture views,
  including sitemap and rendered discovery, redirects, unreachable URLs,
  resumed and partial crawls. Do not treat unknown paths as verified
  excessive depth or alter severity thresholds to hide the defect.
  Preserve crawl concurrency, resource limits and historical reports.
  Convert the [focused reproducer](../scripts/benchmark_link_depth_order.py)
  into a regression check that requires the correct result under both
  response orders. See [benchmark evidence](benchmark-results/current.md#link-severity-reproducibility).
- [ ] **Accurate saved MCP finding severities.** Fix saved `get_audit`
  AI-readable reports assigning the worst per-rule severity to every
  affected URL. In the verified 1,000-page case, `core-title-length`
  contained one failure and 999 warnings, but saved text described all
  1,000 as critical. The structured and retained results preserved the
  distinction. Keep exact counts and representative evidence by recorded
  severity in saved-report projections. Reuse shared reporting logic and
  verify equivalent saved, retained, structured and textual outputs,
  including other affected text-report consumers and mixed-severity,
  unmeasured and advisory cases. Do not rewrite historical finding rows,
  change scoring semantics or load an entire archive just to correct an
  aggregate. Add focused regression tests.
  See [MCP benchmark evidence](benchmark-results/current.md#mcp-audits-and-retrieval).

## P1 — Core local audit capabilities (in order)

- [ ] **Action-first repair priorities.** Extend the existing Fix queue and
  report overview so independently verified, actionable findings remain
  visible even when their SEO scoring weight is zero. Keep technical SEO
  health, security, accessibility, performance and other diagnostic
  priorities distinct from score impact. Rank actions by evidence quality,
  actual severity, affected-page scope, dependencies and user-defined
  objectives; use business metrics only when available and properly scoped.
  Do not promote unverified observations to confirmed defects or fabricate
  ranking, revenue, effort or score gains. Give users a concise default list
  explaining what to fix first, why it matters, which URLs are affected and
  how to validate the correction. Reuse existing findings, developer briefs,
  scoped validation and reporting across interfaces.
- [ ] **Evidence-backed shared-cause repair grouping.** Extend the existing
  rule-level aggregation to group verified related findings by common
  template, component, resource, redirect target or other demonstrated
  repair cause. Show one actionable repair with its affected rules and URLs
  when a shared cause is supported; label suspected relationships as
  hypotheses and retain individual evidence and drill-downs. Do not equate
  coincident symptoms with causation or sum overlapping estimated gains.
  Integrate these groups into the repair queue, developer briefs and
  agent-readable results without introducing a second scoring system.
- [ ] **Bounded-memory text reporting.** Eliminate unnecessary full-report
  materialization for saved Markdown, AI-readable text and CLI console
  output. The v1.3.0 1,000-page benchmark measured approximately 953–964 MiB
  of sampled peak RSS for outputs of only about 30–46 KiB. Reuse the
  existing streaming SQLite/archive readers, bounded summaries and shared
  report rendering paths. Preserve exact severity counts, recommendations,
  ordering, output contracts, evidence limits and historical compatibility.
  Inspect the saved MCP text path alongside the correctness fix above.
  Compare representative 1,000- and 10,000-page saved-report workloads for
  memory, CPU, elapsed time, scratch storage and semantic equivalence.
  Complete this work before enabling larger interactive audit limits;
  numerical improvement targets are not substitutes for correctness.
  See [export measurements](benchmark-results/current.md#saved-report-exports).
- [ ] **Unified crawl and audit page limits.** Align all supported linked
  crawl and audit entry points with the existing engine ceiling of 10,000
  pages: CLI crawl and audit flags, TOML configuration, Dashboard, HTTP API,
  MCP, and Rust library. Apply the same page-budget policy to saved profiles,
  scheduled runs, and replayed settings. Keep the default at 10 pages and
  derive shared limits and defaults from one authoritative contract; avoid
  duplicated hard-coded ceilings in validation, tool schemas and the UI.
  Accept explicitly requested budgets through 10,000 without silently
  reducing them to 1,000. Validate out-of-range values consistently and
  disclose effective limits and stop reasons. Keep independently justified
  URL-list ingestion, request-size, network, concurrency, timeout and
  resource protections distinct from the crawl page budget. Reuse the
  existing bounded-memory pipeline; verify complete representative
  10,000-page audits through the newly enabled interfaces, boundary cases,
  saved and retained results, progress, cancellation and exports. Update
  all affected documentation and examples. Do not raise the engine ceiling
  or change the default crawl behavior.
- [ ] **Crawl depth and orphan-page accuracy.** Add an optional maximum
  link-following depth across the Dashboard, CLI, HTTP API, MCP, Rust library,
  saved profiles and schedules. Define the entry depth as zero; distinguish
  link distance from URL path depth and sitemap/import discovery. Honor the
  shared crawl page-budget contract and preserve default behavior. Extend the existing orphan
  candidate detection using sitemaps, supplied URL inventories and observed
  links; distinguish zero known internal inlinks from an unreachable linked
  group, deliberately excluded pages and incomplete evidence. Never claim
  complete-site isolation from a partial crawl. Report the reason for excluded
  or unmeasured URLs. See [crawlable links](https://developers.google.com/search/docs/crawling-indexing/links-crawlable)
  and [sitemaps](https://developers.google.com/search/docs/crawling-indexing/sitemaps/overview).
- [ ] **Advanced Custom Extraction.** Extend the existing CSS, XPath and regex
  extraction implementation to support up to 100 configurable extractors per
  profile, with bounded memory, CPU and temporary storage. Improve multiple
  values, output limits, attribute extraction, structured JSON/JSON-LD
  extraction and streaming persistence. Preserve original/rendered source
  selection, reusable profiles, inventory columns and exports. Add a direct
  URL preview with existing network safeguards. Use the
  [extraction requirements and 100 reference recipes](CUSTOM_EXTRACTION.md)
  as the development and validation reference.
- [ ] **Complete agent-driven audit configuration through MCP.** Extend
  the existing MCP tools and shared configuration schema so an authorized
  agent can discover supported settings and limits, inspect effective
  configuration and precedence, validate proposed settings, preview
  changes, and manage reusable site profiles and rule/extraction settings.
  Support all relevant audit options (including depth, scope, pacing,
  rendering, custom extraction, and rule selection) through the same
  validation and execution paths as other interfaces. Default to
  per-run overrides; require explicit, scoped user authorization for
  persistent changes, schedules and destructive operations. Preserve
  existing tool contracts, structured errors, bounded responses and safe
  network policies. Do not expose arbitrary filesystem or shell access,
  credentials, or unrestricted private-network access. Keep TOML as the
  project configuration format; expose typed structured inputs and results
  rather than building a parallel configuration engine.
- [ ] **Agent-accessible crawl diagnostics.** Extend existing run state,
  progress and self-diagnostic mechanisms with bounded structured evidence
  for DNS, TLS, redirects, HTTP status, robots decisions, rate limiting,
  timeouts, browser availability, coverage gaps, storage failures and
  cancellation. Expose relevant diagnostics through MCP and the Dashboard
  so users and agents can understand why a crawl stopped or remained
  partial and choose an appropriate next action. Preserve observed evidence,
  distinguish recoverable conditions from verified defects, and recommend
  safe, targeted retries only where justified. Allow authorized public-site
  rendering through MCP only when browser network restrictions can be
  enforced independently of private-destination permission; do not require
  weakening the existing protections to enable rendering.
- [ ] **Local URL evidence import.** Extend existing CSV/list handling to
  import supplemental per-URL evidence and metrics into saved crawl
  inventories without forcing an audit or external account. Reuse the
  canonical URL identity and scoped matching policy; report unmatched,
  duplicate, invalid and ambiguous rows. Retain source and date provenance,
  and let users filter, compare and export joined observations. Use this same
  mechanism for later log and optional provider data where appropriate.
  Imported metrics must not alter built-in SEO scores.
- [ ] **Server access-log analysis.** Analyze common Apache and Nginx
  access-log formats locally with bounded memory. Support large and compressed
  log inputs where useful, and report crawler activity by bot, URL, date and
  HTTP status, including verified versus unverified crawler identities.
  Correlate observed URLs with crawl inventory and orphan candidates; minimize
  sensitive log retention, handle malformed records and report gaps. Do not
  equate crawler visits with indexing or AI citations.
  See [Apache log formats](https://httpd.apache.org/docs/current/en/logs.html),
  [Nginx logging](https://nginx.org/en/docs/http/ngx_http_log_module.html) and
  [crawler identity verification](https://developers.google.com/crawling/docs/crawlers-fetchers/verify-google-requests).

## P2 — Local diagnostics and recurring workflows

- [ ] **Configurable issue priorities in the Dashboard.** Expose existing
  rule-selection, reporting-priority and CI policy capabilities through
  validated site/profile settings where applicable. Let users inspect
  defaults, adjust priorities, explicitly suppress or re-enable findings,
  and restore defaults. Clearly distinguish reporting preferences from
  scientific scoring and required validation coverage. Do not silently
  weaken security checks, CI gates, or scoring methodology; record the
  effective configuration with each audit and preserve historic results.
  Use the same configuration contracts as the CLI, API and MCP.
- [ ] **Adaptive crawl pacing.** Build on existing per-host limits,
  Retry-After handling and rate-limit backoff. Evaluate bounded adaptive
  pacing/concurrency from observed latency, overload and rate-limit signals
  where it improves reliability or throughput. Honor robots policy, user
  ceilings, deadlines and cancellation; provide clear slowdown and resume
  reasons. Keep safe defaults and stable behavior on healthy sites.
  Avoid blind retries, aggressive probing or new parallel scheduling logic.
- [ ] **Rendering controls.** Extend existing Chromium rendering with
  configurable resource blocking, bounded readiness/wait conditions and
  original-versus-rendered HTML diagnostics. Report blocked resources,
  timeouts and incomplete captures; preserve the default render profile and
  distinguish altered profiles from comparable lab measurements.
- [ ] **Advanced extraction extensions.** After the core extraction work,
  add opt-in, strictly isolated custom JavaScript extraction and useful
  value transformations where verified demand justifies them. Use the
  existing execution infrastructure where safe, prevent host filesystem,
  credentials and unintended network access, and enforce resource limits.
  Consider visual element selection, iframe and Shadow DOM extraction only
  after the core paths are reliable. See [extraction requirements](CUSTOM_EXTRACTION.md).
- [ ] **Actionable comparisons and local alerts.** Extend existing saved-crawl
  comparisons and schedules with opt-in regression alerts, configurable
  thresholds, affected URLs/rules and audit references. Require comparable
  scope and scoring versions, and distinguish confirmed changes from missing
  evidence. Reuse the local scheduler; no external service is required.
  Prioritize repair work using verified impact and affected pages without
  conflating technical health with popularity or traffic.

## P2 — Distribution and platform support

- [ ] **Windows ARM64 release packages.** Add a native Windows ARM64 build
  for `aarch64-pc-windows-msvc` and an ARM64 MSI containing the Dashboard,
  CLI and MCP server. Reuse the existing release, packaging, version and
  checksum infrastructure; preserve the Windows x64 packages. Verify the
  actual binary and installer architecture, install, launch, local audit,
  CLI/MCP operation, upgrade and removal on native Windows ARM64. Validate
  supported Chromium discovery and rendering when available. Clearly
  document platform prerequisites, unsupported capabilities and signing
  status. Do not treat successful cross-compilation or x64 emulation as
  native runtime verification.
- [ ] **Linux ARM64 release packages.** Add a native
  `aarch64-unknown-linux-gnu` portable TAR.GZ and ARM64 DEB for supported
  Ubuntu/Debian environments. Reuse existing packaging and release checks,
  preserve x64 support, and verify package architecture, runtime
  compatibility, installation, launch, local audit, CLI/MCP operation,
  upgrade and removal on native ARM64. Check Chromium support where
  available, retain dependency notices and SHA256SUMS verification, and
  document the exact verified distribution versions. Publish artifacts only
  after the applicable native verification and existing release gates pass.

## P2 — Reporting efficiency and benchmark evidence

- [ ] **PDF rendering resource efficiency.** Investigate the observed
  roughly 1,040–1,047 MiB sampled process-tree RSS during Client and Branded
  PDF exports of a saved 1,000-page audit, predominantly attributable to
  Chromium. Distinguish actual memory pressure from shared-mapping RSS
  accounting and normal browser overhead. Make only evidence-backed,
  maintainable improvements that preserve report readability, pagination,
  branding, security and process cleanup. Reuse the existing browser
  infrastructure; do not replace the PDF engine merely to reduce a
  benchmark number. See [export measurements](benchmark-results/current.md#saved-report-exports).
- [ ] **Accessible benchmark evidence and reproducibility.** Make the
  exact measurement harness, commands, sanitized raw receipts and
  verification manifests accessible to independent reviewers through an
  appropriate durable artifact location. The v1.3.0 evidence archive
  requires access to the benchmark workspace, and public retrieval and
  long-term retention were unavailable. Verify actual retrieval and
  checksums, disclose retention and access limits, and exclude credentials
  or private data. Keep one authoritative current report focused on the
  published executable; retain superseded source-build measurements at
  immutable revisions rather than duplicating historical tables. Retain
  necessary deterministic fixtures and benchmark runners, not large
  generated databases or exports. If reliable memory isolation becomes
  available, complete the previously blocked enforced 8 GiB evaluation
  without claiming that sampled RSS alone proves that limit.
  See [reproduction and evidence](benchmark-results/current.md#reproduction-and-evidence).

## P3 — Optional first-party evidence integrations (in order)

Start after the local evidence import and matching foundation is stable.
All integrations are opt-in, read-only by default and independent of core
audits. Use least-privilege authorization, explicit property selection,
secure local credential storage, revocation/disconnection, bounded requests,
cache freshness, clear quota/error handling and locally retained results.
Never expose secrets in logs or exports. Do not require credentials for
normal Sonjoo use or transmit audit data without explicit consent.

- [ ] **Google Search Console: Search Analytics.** Connect verified
  properties using read-only OAuth. Join page-level clicks, impressions,
  CTR and average position to crawled URLs for a selected period, and use
  returned URLs as additional discovery evidence. Label missing and unmatched
  data explicitly; the API does not guarantee all rows. See
  [Search Analytics](https://developers.google.com/webmaster-tools/v1/searchanalytics)
  and [desktop OAuth](https://developers.google.com/identity/protocols/oauth2/native-app).
- [ ] **Google URL Inspection.** Build on the Search Console connection.
  Retrieve the selected URL's reported index status, Google-selected
  canonical, last crawl time and lookup time on demand. Distinguish the
  recorded indexed-version result from a live test; handle quota,
  permissions and unavailable data explicitly. See
  [usage limits](https://developers.google.com/webmaster-tools/limits).
- [ ] **Chrome UX Report (CrUX).** Integrate the official API with an optional
  user-supplied Google Cloud API key. Retrieve field p75 LCP, INP and CLS for
  eligible URLs with an explicitly labeled origin fallback. Show device,
  collection period, scope and freshness; no-data is not a failure.
  Cache results and keep field observations separate from Chromium lab
  measurements. See [CrUX API](https://developer.chrome.com/docs/crux/api/).
- [ ] **Google Analytics 4.** Use read-only OAuth and the Analytics Data API.
  Join organic-search landing-page sessions and key events to crawled URLs
  using explicit hostname and URL matching for a selected period. Include
  engagement or revenue only when available and properly scoped. Surface
  missing, unmatched, thresholded and permission-limited data. Use the
  evidence to prioritize repairs, not to change technical SEO scores.
  See [Analytics Data API dimensions and metrics](https://developers.google.com/analytics/devguides/reporting/data/v1/api-schema).

## P4 — Optional delivery and specialist extensions

- [ ] **Lightweight dashboard personalization.** Extend existing inventory
  columns, filters and saved profiles with reusable view preferences where
  demonstrated user needs justify them. Keep the action-first default
  report simple, accessible and consistent; allow experienced users to
  reveal additional evidence without adding a separate dashboard builder,
  arbitrary widgets or duplicated reporting logic.
- [ ] Add opt-in outbound webhooks to the existing regression alerts only
  when a concrete automation need justifies them. Protect credentials,
  minimize payloads and bound delivery time and retries. Record delivery
  outcomes; do not require a separate scheduler.
- [ ] Improve generic CSV/Excel and local HTTP API interoperability for
  downstream dashboards if demonstrated demand remains after the local
  evidence and comparison work. Avoid vendor-specific BI connectors,
  duplicate export formats and paid backlink-provider integrations.
- Defer external AI answer evaluation and citation tracking to a separately
  scoped product; they are not technical SEO audit or scoring requirements.
  Prioritize current Chromium lab measurements and the proposed CrUX
  integration for performance evidence.

## Release and distribution verification — not a feature backlog

- [ ] Verify the published Windows x64 MSI checksum, installation, launch
  and removal on Windows 11. Reuse existing native installer evidence;
  release CI exercises Windows Server 2022.
- [ ] Verify that the Sonjoo audit skill runs an audit in a signed-in
  **Claude Code** session.
- [ ] Verify that the Sonjoo audit skill runs an audit in a live
  **Google Antigravity** workspace with an eligible account.

[Release verification instructions](RELEASING.md)
