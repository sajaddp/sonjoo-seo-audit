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
pipeline, SQLite, existing profiles and report interfaces. Use the
[audit-health methodology](SCORING.md) and [rule evidence matrix](SCORING_RULE_EVIDENCE.md)
as acceptance references for changes to scoring, repair priorities, or
coverage reporting.

## P1 — Core local audit capabilities (in order)

- [ ] **Evidence-backed shared-cause repair grouping.** Extend the existing
  shared broken-destination action to group verified related findings by common
  template, component, resource, redirect target or other demonstrated
  repair cause. Show one actionable repair with its affected rules and URLs
  when a shared cause is supported; label suspected relationships as
  hypotheses and retain individual evidence and drill-downs. Do not equate
  coincident symptoms with causation or sum overlapping estimated gains.
  Integrate these groups into the repair queue, developer briefs and
  agent-readable results without introducing a second scoring system.
- [ ] **Unified crawl and audit page limits.** Align all supported linked
  crawl and audit entry points with the existing engine ceiling of 10,000
  pages: CLI crawl and audit flags, TOML configuration, Dashboard, HTTP API,
  MCP, and Rust library. Apply the same page-budget policy to saved profiles,
  scheduled runs, and replayed settings. Preserve the configured default and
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
- [ ] **Per-crawler response comparison.** Add an opt-in, bounded
  diagnostic that requests selected, user-authorized public URLs with
  configured crawler User-Agents and compares each response with a normal
  browser request. Capture status, every redirect hop, selected headers and
  raw response evidence to identify crawler-specific blocking, challenges,
  redirects, content removal or injection. Separate robots.txt eligibility
  from observed HTTP behavior; respect robots policy by default and require
  explicit authorization for any diagnostic override. Label User-Agent
  simulation clearly: it does not verify crawler IP identity or prove how an
  actual crawler fetched the URL. Bound hosts, requests, concurrency, response
  sizes and timeouts; reuse existing network safeguards and never expose
  credentials or unrestricted private-network access.
- [ ] **Raw-versus-rendered content provenance.** Compare the initial HTTP
  response with the bounded Chromium-rendered document. Identify important
  text and sections that are added, removed or replaced after JavaScript
  execution, including content populated from APIs and content inside
  iframes. Preserve the source URL and frame context for each observation.
  Distinguish client-rendered content from content present in the original
  response; do not infer server-side rendering from text ratios or the
  presence of some matching text alone. Treat rendering differences as
  evidence, not automatically as SEO defects, and avoid false positives from
  normal hydration, asynchronous widgets and optional content.
- [ ] **Robots.txt parser compatibility and directive diagnostics.** Improve
  matching and reporting for named crawler groups, malformed or near-match
  User-Agent tokens, site-wide disallow rules and groups containing only
  non-standard extensions such as `Crawl-delay`. Preserve the raw directive,
  line, matched group and effective interpretation; disclose ambiguity where
  consumers may interpret extensions differently. Identify misspelled
  crawler tokens without treating them as aliases. Report unsupported
  directives such as `Noindex:` as ineffective for Google indexing rather
  than as an index-control mechanism. Keep robots access decisions separate
  from observed HTTP responses and actual indexing status.
- [ ] **Machine-readable references and URL-variant validation.** Validate
  bounded links declared in `llms.txt` and Schema.org `sameAs` properties,
  retaining the source document, property and destination response evidence.
  Detect review markup that appears self-serving under applicable search
  appearance policies as an advisory, not as a JSON-LD syntax error. Identify
  potentially duplicate URL variants such as paths with and without a
  trailing slash by comparing canonical declarations, redirects, content
  and internal references; do not classify two HTTP 200 responses as
  duplicates without corroborating evidence. Reuse existing URL identity,
  request limits and safe external-link handling.
- [ ] **Cross-source consistency and complete redirect evidence.** Report
  conflicting robots directives across multiple meta tags and relevant HTTP
  headers, showing each source and value. Compare structured-data values
  such as telephone numbers and Organization names with visible page
  evidence, retaining both values and their locations without assuming that
  every difference is invalid (for example, multiple legitimate offices).
  Preserve every redirect hop, status and Location value instead of
  summarizing a multi-hop chain as a single successful redirect. Identify
  likely staging or development hosts linked from production pages as
  evidence-backed advisories, not merely as broken external links. Keep
  uncertain relationships explicitly qualified.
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
  configurable resource blocking and bounded readiness/wait conditions.
  Report blocked resources, timeouts and incomplete captures; preserve the
  default render profile and distinguish altered profiles from comparable
  lab measurements. Build on the raw-versus-rendered content provenance
  work rather than introducing a second rendering-diagnostics pipeline.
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

## P3 — Optional security and machine-readable web diagnostics

- [ ] **Security disclosure file validation.** Check the HTTPS
  `/.well-known/security.txt` resource against RFC 9116, including its
  required `Contact` and `Expires` fields, expiration value, UTF-8 plain-text
  representation and applicable content type. Preserve response and field
  evidence, and distinguish a missing file from a malformed or expired one.
  Report absence as an advisory and validation defects as security
  configuration findings. Keep this capability evidence-only: it must not
  affect SEO, AEO or GEO scores, and absence must never be presented as an
  SEO defect. Reuse existing bounded request, redirect and network safeguards.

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
