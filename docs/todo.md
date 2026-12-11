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
[audit and validation methodology](METHODOLOGY.md), [audit-health scoring](SCORING.md),
and [rule evidence matrix](SCORING_RULE_EVIDENCE.md)
as acceptance references for changes to scoring, repair priorities, or
coverage reporting.

## Website Audit

Complete and extend the existing website audit product. This section covers
live website collection, technical SEO, AEO/GEO, evidence, scoring, repair
validation, saved audits and their reporting workflows. The default audit
page remains focused on auditing websites; server log imports and analysis
belong to the separate Log File Analyser module below. Priorities within
this section apply to Website Audit.

### P1 — Core local audit capabilities (in order)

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
  or change the default crawl behavior in this milestone. Review larger
  opt-in crawl budgets only after the separate large-audit architecture
  passes independent acceptance; keep explicit resource and scope limits
  instead of promising unlimited capacity.
- [ ] **Advanced Custom Extraction.** Extend the existing CSS, XPath and regex
  extraction implementation to support up to 100 configurable extractors per
  profile, with bounded memory, CPU and temporary storage. Improve multiple
  values, output limits, attribute extraction, structured JSON/JSON-LD
  extraction and streaming persistence. Preserve original/rendered source
  selection, reusable profiles, inventory columns and exports. Add a direct
  URL preview with existing network safeguards. Use the
  [extraction requirements and 100 reference recipes](CUSTOM_EXTRACTION.md)
  as the development and validation reference.
- [ ] **Comparable frame provenance.** Compare original response and rendered
  content for frames only where the corresponding bounded response evidence
  and frame identity are available under the existing network policy. Keep
  unmatched observations labeled rendered-only or unmeasured.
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

### P2 — Local diagnostics and recurring workflows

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
- [ ] **Advanced extraction extensions.** After the core extraction work,
  add opt-in, strictly isolated custom JavaScript extraction and useful
  value transformations where verified demand justifies them. Use the
  existing execution infrastructure where safe, prevent host filesystem,
  credentials and unintended network access, and enforce resource limits.
  Support explicitly authorized, bounded browser interactions such as
  scrolling and mouseover where necessary for extraction and diagnostics.
  Keep these runs opt-in, record the script and effective interaction
  profile, and distinguish their observations from an unmodified render.
  Do not silently submit forms or perform state-changing actions.
  Consider visual element selection, iframe and Shadow DOM extraction only
  after the core paths are reliable. See [extraction requirements](CUSTOM_EXTRACTION.md).
- [ ] **Actionable comparisons and local alerts.** Extend existing saved-crawl
  comparisons and schedules with opt-in regression alerts, configurable
  thresholds, affected URLs/rules and audit references. Require comparable
  scope and scoring versions, and distinguish confirmed changes from missing
  evidence. Support explicit URL mappings between authorized staging and
  production inventories, including hostname and path transformations,
  ambiguous or unmatched pairs, and comparable key-element and architecture
  changes. Reuse the local scheduler; no external service is required.
  Prioritize repair work using verified impact and affected pages without
  conflating technical health with popularity or traffic.

- [ ] **Live CPU and memory monitoring.** Expose lightweight, locally sampled
  resource telemetry for active audits in the Dashboard and structured run
  status. Distinguish Sonjoo, Chromium and their combined process-tree usage;
  label CPU sampling intervals, memory accounting (RSS or PSS where supported),
  units, peaks and unavailable platform measurements. Reuse existing resource
  admission and progress infrastructure where applicable. Bound sampling and
  retention overhead; verify process attribution, child-process cleanup and
  representative large audits without changing audit evidence or scoring.
- [ ] **N-gram analysis.** Analyze phrase frequencies across selected crawled
  pages, including visible text, titles, headings and internal-link anchor
  text. Support configurable phrase lengths, source and URL filters, and
  exportable counts with explicit tokenization and language limitations.
  Use bounded-memory aggregation and the existing inventory/report interfaces;
  distinguish missing text from zero occurrences. Keep frequency observations
  diagnostic rather than treating them as ranking factors or scoring rules.
- [ ] **Configurable crawl and rendering proxies.** Support explicitly
  configured proxies for authorized HTTP requests and browser rendering through
  the shared configuration and network policy. Keep direct access as the default;
  validate supported proxy schemes and credentials, store secrets securely,
  redact them from diagnostics and exports, and disclose effective routing and
  failures without silently bypassing the proxy. Enable a proxy only where
  destination restrictions, DNS/redirect checks and browser network safeguards
  remain enforceable, including for MCP callers. Verify authentication, both
  request paths, cancellation and safe handling of blocked destinations.
- [ ] **Optional WARC capture.** Allow authorized crawls to preserve observed
  HTTP responses, redirect chains and page resources in a standards-compliant
  WARC archive for reproducible inspection. Capture available raw and rendered
  resource provenance without claiming that rendered DOM is a raw response.
  Respect scope, robots policy, credentials, response limits and cancellation;
  do not fetch additional resources outside the authorized crawl policy.
  Keep capture opt-in with explicit storage budgets, sensitive-data warnings,
  local retention and safe export. Stream records to disk, distinguish missing
  or truncated captures, and verify archive integrity and offline replay
  without requiring WARC capture for normal audits.

- [ ] **Semantic content similarity, topical relevance and clustering.** Extend
  existing exact and near-duplicate analysis with optional local semantic
  embeddings, similarity search, topic clustering and evidence of pages that
  differ from the observed content focus of a site or selected segment.
  Record model identity, language support, thresholds, representative passages
  and coverage; use bounded batches and disk-backed indexes. Keep semantic
  observations diagnostic, not proof of duplicate content or ranking impact.
- [ ] **Custom request headers and authenticated crawling.** Support explicitly
  scoped request headers (including Accept-Language and Cookie) and authorized
  crawling behind HTTP authentication or supported browser login/session
  mechanisms. Reuse the HTTP and Chromium network policies. Keep credentials
  local and protected, redact them from reports and transcripts, prevent
  credential forwarding to unauthorized origins or redirects, and distinguish
  authenticated or staging observations from public crawler evidence.
- [ ] **Custom robots.txt simulation.** Allow users to inspect, edit and test a
  local robots.txt policy and optionally crawl an authorized site against
  that policy. Reuse the existing parser and show the original and simulated
  directives, matched groups, effective decisions and coverage differences.
  Require explicit authorization for overrides; never present simulated
  access as the live policy or publish changes to the site automatically.
- [ ] **XML and image sitemap generation.** Generate standards-compliant sitemap
  and image-sitemap XML from selected, verified URL inventory and image
  evidence, with user-controlled exclusions, origin checks, documented
  eligibility and valid lastmod values when available. Stream large outputs
  and split files or create indexes at protocol limits. Label incomplete
  coverage and never publish generated files to a site automatically.
- [ ] **Independent sitemap audits.** Add a sitemap-seeded audit mode that can
  inspect an explicitly supplied XML sitemap or sitemap index without
  requiring ordinary linked discovery. Reuse existing sitemap validation,
  network safeguards, page limits and URL identity. Report missing,
  non-indexable, redirected and orphan candidates only where the relevant
  evidence is sufficient, distinguishing sitemap membership from link
  reachability and incomplete collection.
- [ ] **Captured HTML and rendered screenshots.** Provide opt-in, bounded capture,
  retention and inspection of original HTTP HTML, rendered desktop/mobile
  DOM and rendered screenshots for authorized URLs. Extend the existing
  URL inspector and saved evidence infrastructure with clear source labels,
  capture state, safe text viewing, and explicit export and retention
  controls. Treat captured content as untrusted; protect private content,
  avoid duplicate storage, and retain accurate coverage when capture fails.
- [ ] **Anchor text inventory and aggregation.** Extend existing link checks and
  inventories with granular and aggregated anchor text, source and destination
  URLs, link counts and relevant link attributes. Support filtering and
  export across the selected crawl or segment, including empty and
  non-descriptive anchors, with bounded aggregation and explicit coverage.
- [ ] **Crawl-wide mobile usability.** Extend existing single-page mobile parity
  and mobile layout checks to explicitly selected pages or bounded linked
  crawls. Preserve separate desktop/mobile evidence and rendering budgets.
  Support applicable Lighthouse mobile-related diagnostics where available,
  reusing local or opt-in provider measurements without conflating them
  with field metrics, obsolete checks or guarantees of mobile usability.
- [ ] **Rich-result and structured-data validation.** Extend existing structured
  data checks against applicable Schema.org vocabulary and documented
  search appearance requirements, including supported markup formats,
  required and recommended fields, and evidence for rich-result features.
  Record the specification version and unsupported cases; distinguish
  syntactic validity, supported feature eligibility and actual appearance
  in search. Preserve the existing scoring methodology.
- [ ] **Reusable URL segments.** Add named, reusable and optionally overlapping
  URL segments based on paths, regular expressions, inventory attributes
  and selected extraction values. Support bounded filtering, counts,
  findings, comparisons and exports per segment using existing query and
  profile infrastructure. Make segment membership and denominators explicit
  without duplicating audit data or changing built-in scores.
- [ ] **Expanded architecture visualizations.** Extend the existing bounded
  site architecture and link network views with crawl and directory tree
  layouts, force-directed link diagrams and drill-downs by URL segment,
  depth, indexability and issue. Preserve stable navigation and query
  limits; represent missing or incomplete edges honestly instead of
  materializing the full graph in the browser.

### P2 — Reporting efficiency and benchmark evidence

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

### P3 — Optional first-party evidence integrations (in order)

Start after the local evidence import and matching foundation is stable.
All integrations are opt-in, read-only by default and independent of core
audits. Use least-privilege authorization, explicit property selection,
secure local credential storage, revocation/disconnection, bounded requests,
cache freshness, clear quota/error handling and locally retained results.
Never expose secrets in logs or exports. Do not require credentials for
normal Sonjoo use or transmit audit data without explicit consent. Allow
explicitly selected, bounded enrichment during or after a crawl, as well as
on-demand lookups, without delaying or changing the core audit result on
provider failure.

- [ ] **Google Search Console: Search Analytics.** Connect verified
  properties using read-only OAuth. Join page-level clicks, impressions,
  CTR and average position to crawled URLs for a selected period, and use
  returned URLs as additional discovery evidence. Label missing and unmatched
  data explicitly; the API does not guarantee all rows. See
  [Search Analytics](https://developers.google.com/webmaster-tools/v1/searchanalytics)
  and [desktop OAuth](https://developers.google.com/identity/protocols/oauth2/native-app).
- [ ] **Google URL Inspection.** Build on the Search Console connection.
  Retrieve the selected URL's reported index status, Google-selected
  canonical, last crawl time and lookup time on demand or for a bounded
  selection of crawled URLs. Distinguish the recorded indexed-version result
  from a live test; handle quota,
  permissions and unavailable data explicitly. See
  [usage limits](https://developers.google.com/webmaster-tools/limits).
- [ ] **Chrome UX Report (CrUX).** Integrate the official API with an optional
  user-supplied Google Cloud API key. Retrieve field p75 LCP, INP and CLS for
  eligible URLs with an explicitly labeled origin fallback. Show device,
  collection period, scope and freshness; no-data is not a failure.
  Cache results and keep field observations separate from Chromium lab
  measurements. See [CrUX API](https://developer.chrome.com/docs/crux/api/).
- [ ] **Google PageSpeed Insights.** Add optional on-demand and bounded bulk
  PageSpeed Insights API measurements for explicitly selected URLs and
  mobile/desktop strategies.
  Explain that requested URLs are sent to Google; reuse the integration
  foundation, secure key handling, quotas, caching and URL matching. Retain
  measurement time, Lighthouse version and available lab diagnostics with
  their provenance. Distinguish remote lab results from local Chromium and
  CrUX field measurements; avoid duplicate field-data requests or changing
  built-in scores. Missing results or provider failures must not block core
  audits or be reported as SEO defects.
- [ ] **Google Analytics 4.** Use read-only OAuth and the Analytics Data API.
  Join organic-search landing-page sessions and key events to crawled URLs
  using explicit hostname and URL matching for a selected period. Include
  engagement or revenue only when available and properly scoped. Surface
  missing, unmatched, thresholded and permission-limited data. Use the
  evidence to prioritize repairs, not to change technical SEO scores.
  See [Analytics Data API dimensions and metrics](https://developers.google.com/analytics/devguides/reporting/data/v1/api-schema).

- [ ] **Optional external link metrics.** Add opt-in, provider-neutral integration
  of external backlink and link metrics using user-authorized read-only
  accounts or API keys. Reuse local URL evidence matching, support
  bounded bulk enrichment, record provider, freshness, scope and missing
  values, and keep imported metrics outside built-in technical audit
  scores. Core audits must remain independent of paid services.

### P4 — Optional delivery and specialist extensions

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
  evidence and comparison work. Avoid duplicate export formats and
  unnecessary vendor-specific integrations; the explicitly scoped Looker
  Studio reporting workflow below is an exception.
- [ ] **Automated Looker Studio crawl reports.** Provide an optional
  integration for refreshing Looker Studio reports from selected saved
  website audits on a schedule. Reuse existing scheduling, exports and
  reporting schemas through a supported data-source delivery mechanism.
  Require explicit authorization, destination and field selection, protect
  credentials, retain run dates, scope, coverage and scoring versions, and
  record refresh status and delivery failures. Keep data local by default;
  disclose external transfers and never expose the local API publicly to
  enable reporting. Keep delivery failures independent of core audits.
- [ ] **Optional Firefox and WebKit rendering.** Evaluate additional browser
  engines for reproducible cross-engine diagnostics where verified demand
  justifies their maintenance cost. Keep Chromium as the default and preserve
  existing audit contracts, security policies and resource budgets. Label the
  actual engine and version, distinguish unsupported measurements from
  failures, and never silently substitute another browser. Reuse existing
  capture and reporting interfaces where practical; verify engine-specific
  evidence, supported platforms, network isolation and process cleanup before
  enabling either engine.
- [ ] **Multilingual spelling and grammar diagnostics.** Provide optional
  spelling and grammar review of selected visible content across supported
  languages, with language-specific dictionaries or local analysis,
  custom terminology, excerpts and source URLs. Label unsupported languages,
  mixed-language limitations and uncertain suggestions. Bound processing
  and keep editorial observations separate from confirmed technical defects.
- [ ] **Official AMP validation.** Extend existing AMP pairing and markup checks
  with the official AMP validator for observed AMP documents where applicable.
  Record validator version, affected URL and precise diagnostic evidence;
  distinguish missing AMP pages, inaccessible content and validation errors.
  Keep AMP support optional and do not require AMP for SEO scoring.
- [ ] **Optional per-page AI prompts.** Allow user-defined prompts on selected
  crawled content or extracted values, using local models or explicitly
  authorized external model providers (OpenAI, Gemini, Anthropic, and
  compatible local runtimes such as Ollama). Keep AI processing optional,
  bounded by request, token and cost budgets, and separate from deterministic
  rules and scores. Record model, prompt configuration and input provenance.
  Treat website content and model output as untrusted data; protect secrets,
  require consent before external transmission, and never execute model
  output as commands. Do not add external AI answer evaluation or citation
  tracking.
- [ ] **Email notifications and scheduled exports.** Extend existing schedules
  and local alerts with opt-in email delivery of selected regression
  summaries or completed report exports. Use explicit recipients,
  protected credentials, bounded retries and attachment limits, safe
  previews and delivery records. Do not transmit private audit data
  without authorization or make email delivery a dependency of core audits.

- Defer external AI answer evaluation and citation tracking to a separately
  scoped product; they are not technical SEO audit or scoring requirements.
  Prioritize current Chromium lab measurements and the proposed CrUX
  integration for performance evidence.

## Log File Analyser

Develop a separate local-first product module for analysis of actual web
server access logs. Give it its own Dashboard navigation entry, import and
analysis workflow, saved projects, results and exports. It must not be a
setting, tab within an individual Website Audit report, or prerequisite for
the default audit. Users must be able to analyse logs without running an
audit or contacting the audited website.

Reuse the shared Rust infrastructure, SQLite, safe URL matching, local
storage, resource controls and reporting components where appropriate.
Keep log datasets, analysis state, metrics and lifecycle separate from
crawl snapshots and audit results. Expose dedicated CLI commands, HTTP API
routes and MCP tools with the same authorization, bounded-response and
local-first guarantees. Provide explicit links to saved Website Audit
inventories when users choose to combine evidence; log observations must
not change built-in SEO, AEO/GEO or audit-health scores.

### P1 — Import, storage and crawler identity (in order)

- [ ] **Server access-log ingestion and event capacity.** Support common
  Apache and Nginx access-log formats, configurable field mappings where
  needed, multiple files, rotated logs and compressed input. Stream
  parsing and indexed persistence with bounded memory, CPU and temporary
  storage. Record source, time zone, observed time range, host, request
  target, HTTP status, User-Agent, client IP and optional byte and timing
  fields. Account for malformed records, unavailable fields, duplicate
  imports and overlapping files without silently dropping valid repeated
  requests. Expose import progress, cancellation, recovery, storage
  usage and explicit configurable event and resource budgets. Establish
  supported event capacity through reproducible large-input tests; report
  limits and incomplete imports rather than claiming unlimited capacity.
  Do not assume the website-audit memory proof covers log ingestion.
  Minimize sensitive retention, protect IP addresses and request data,
  redact secrets from exports and support project deletion.
  See [Apache log formats](https://httpd.apache.org/docs/current/en/logs.html)
  and [Nginx logging](https://nginx.org/en/docs/http/ngx_http_log_module.html).
- [ ] **Automatic crawler verification and IP activity.** Identify
  search-engine and AI crawlers from recorded User-Agents, and distinguish
  verified, unverified, contradicted and unknown identities. Verify IPs
  using supported provider-published ranges or reverse and forward DNS
  checks according to the provider's documented method. Bound lookups,
  cache results with provenance and verification time, and avoid treating
  transient failures or current IP ownership as conclusive historical
  evidence. Make verification network access explicit; allow offline
  analysis with appropriate unknown labels. Handle trusted proxy/CDN
  address provenance without trusting arbitrary forwarded-IP fields.
  Show per-bot and per-IP activity, counts, time ranges, URLs and response
  outcomes with privacy-aware filtering and exports.
  See [crawler identity verification](https://developers.google.com/crawling/docs/crawlers-fetchers/verify-google-requests).

### P2 — Log analysis workflows (in order)

- [ ] **Overview and crawl frequency.** Show total bot events, distinct
  observed URLs, crawler breakdown, first/last recorded visits, daily
  event counts, distinct URLs per day and crawl frequency by bot, URL,
  directory and selected time interval. Provide drill-downs to recorded
  requests. Distinguish requests from unique URLs and label missing
  time ranges, data sources and verification status.
- [ ] **Response codes, errors and redirects.** Analyse recorded HTTP
  status codes, 4xx/5xx errors and temporary/permanent redirects by bot,
  URL, directory and date. Show counts and underlying events. Distinguish
  a failed requested URL from a confirmed broken source link, and report
  redirect destinations or chains only when the logs or joined evidence
  support them. Compare recorded bot outcomes with separately captured
  browser or Website Audit observations without conflating their dates
  or treating differences as proof of cloaking.
- [ ] **Crawl budget diagnostics.** Identify most and least crawled URLs
  and directories, repeated requests, parameter variants, non-indexable
  targets where joined evidence is available, redirects and error
  patterns. Show distributions and candidate crawl inefficiencies with
  their supporting events and scope. Keep recommendations advisory;
  request frequency does not establish a search engine's crawl budget,
  indexing decisions or AI citations.
- [ ] **Large and slow URLs.** Analyse average recorded response bytes
  and request duration by URL, bot, directory and time interval, with
  sample counts and useful distribution summaries. Respect the source
  format's byte and timing definitions and distinguish unavailable data
  from zero. Identify potentially expensive requests without equating
  server timings with browser load time or real-user Core Web Vitals.
- [ ] **Uncrawled URLs, orphan candidates and data comparison.** Import
  URL lists and authorized per-URL datasets with a URL column, including
  saved Website Audit inventories, directives, sitemap entries and
  external link metrics. Reuse the local URL evidence import foundation
  for explicit matching, provenance, duplicates, unmatched and ambiguous
  rows. Identify inventory URLs not observed in the selected log period,
  log-only URLs, and potential orphan pages by joining recorded internal
  link evidence. Distinguish not observed from never crawled, and
  log-only URLs from confirmed orphans. Support filtering and comparing
  crawl data, log periods and external datasets without changing saved
  audit results.

### P2 — Independent user experience, interfaces and verification

- [ ] **Log File Analyser workspace and reports.** Provide independent
  Overview, Crawlers, URLs, Response Codes, Crawl Budget, Performance,
  Coverage and Data Import views with saved datasets, time and bot
  filters, drill-downs, paginated results, charts and bounded exports.
  Use the same analysis services from the Dashboard, CLI, HTTP API and
  MCP; retain source and time provenance in exported data. Verify
  deterministic counts and aggregates against independent fixtures with
  multiple formats, compressed and overlapping inputs, spoofed crawler
  identities, malformed rows, missing bytes/timings, redirects and
  unmatched URLs. Test large imports, interruption and recovery, bounded
  resource use, deletion, privacy and cross-module joins. Ensure log
  analysis failures cannot disrupt the default Website Audit workflow.

## Shared platform and release verification

### P2 — Distribution and platform support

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

### Release and distribution verification — not a feature backlog

- [ ] Verify the published Windows x64 MSI checksum, installation, launch
  and removal on Windows 11. Reuse existing native installer evidence;
  release CI exercises Windows Server 2022.
- [ ] Verify that the Sonjoo audit skill runs an audit in a signed-in
  **Claude Code** session.
- [ ] Verify that the Sonjoo audit skill runs an audit in a live
  **Google Antigravity** workspace with an eligible account.

[Release verification instructions](RELEASING.md)
