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

This roadmap and its linked extraction reference describe future product
work, not historical development artifacts. Retain them during repository
cleanup; keep planned capabilities distinct from shipped features.

Complete current branch work and final release verification before starting
new features. Scientific validity, correct findings and reliable operation
within supported limits take precedence over feature count or aspirational
performance targets. Reuse the shared Rust pipeline, SQLite, existing profiles
and report interfaces. No new legacy or parallel execution paths.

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
- [ ] **Crawl depth and orphan-page accuracy.** Add an optional maximum
  link-following depth across the Dashboard, CLI, HTTP API, MCP, Rust library,
  saved profiles and schedules. Define the entry depth as zero; distinguish
  link distance from URL path depth and sitemap/import discovery. Preserve
  existing page limits and default behavior. Extend the existing orphan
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
  Additional performance providers are not a priority while local lab
  measurements and CrUX cover the required evidence.

## Release and distribution verification — not a feature backlog

- [ ] Verify the published Windows x64 MSI checksum, installation, launch
  and removal on Windows 11. Reuse existing native installer evidence;
  release CI exercises Windows Server 2022.
- [ ] Verify that the Sonjoo audit skill runs an audit in a signed-in
  **Claude Code** session.
- [ ] Verify that the Sonjoo audit skill runs an audit in a live
  **Google Antigravity** workspace with an eligible account.

Keep feature-level tests focused on affected code; comprehensive platform,
release-package and final performance verification belongs to the designated
final release-readiness task. Do not repeat completed checks unnecessarily.
