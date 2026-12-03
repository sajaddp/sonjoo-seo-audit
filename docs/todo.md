# Sonjoo roadmap

This is an ordered backlog, not a feature list or a release commitment. Keep
Sonjoo accurate, local-first, lightweight, secure and easy to maintain.
Prioritize technical SEO value, user reach, confidence, implementation effort
and dependencies; see [RICE prioritization](https://www.intercom.com/blog/rice-simple-prioritization-for-product-managers).
The order is qualitative because usage and effort estimates have not been
measured. Finish each item before expanding its scope.

Complete current branch work and final release verification before starting
new features. Scientific validity, correct findings and reliable operation
within supported limits take precedence over feature count or aspirational
performance targets. Reuse the shared Rust pipeline, SQLite, existing profiles
and report interfaces. No new legacy or parallel execution paths.

## P1 — Core local audit capabilities (in order)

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
