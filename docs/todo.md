# Sonjoo TODO

## P0 — Independent rule validation

- [ ] Implement the **Sonjoo SEO Test Lab** as specified in
  [RULE_VALIDATION.md](RULE_VALIDATION.md). Independently validate every
  registered SEO rule using reproducible local fixtures and the production
  engine, correct verified defects, and enforce complete rule coverage in CI.
  Publish per-rule validation results and keep this milestone release-blocking
  until all required cases pass.

## P0 — Audit and reporting

- [x] Name the report sections **E-E-A-T Signals** and **AI Search Readiness (GEO)**.
  Keep their existing category IDs. Make the full names and acronyms searchable,
  and show both sections in the summary even when they have no warnings.
- [x] Add a rule coverage summary to the CLI, dashboard, HTML, and JSON reports.
  Show catalog size, selected rules, measured results, advisory results, and
  reasons for unmeasured rules. Keep the counts consistent across formats.
- [x] Make E-E-A-T checks depend on page type. Show the URL and evidence for the
  author, credentials, sources, and publication dates where relevant. Mark
  expertise and source quality for manual review when the evidence is insufficient.
- [x] Add a local **AEO** passage check for a user-supplied question. Match the
  wording against the audited entry page. Show the best matching passage,
  missing terms, and supporting links, with an explicit inconclusive or
  unavailable state when appropriate.
- [x] Report GEO crawler access by provider and purpose. Show the matching
  `robots.txt` directive for each audited URL. Test independent controls for
  OpenAI search and training, and keep Google Search AI controls distinct from
  `Google-Extended`.
- [x] Validate `/llms.txt` with a direct request. Report a valid file without a page
  link, a broken reference, and an HTML fallback as different outcomes. Keep the
  check informational and outside the audit score.
- [x] Add a fix queue ordered by severity, affected URL count, and estimated
  effect on the audit score. Show why each issue appears in its position. Break
  down lost points by category and explain when a score cap limits the benefit
  of a fix. Let users copy a brief for a developer with affected URLs, evidence,
  and the suggested fix.
- [x] Verify the URL-to-report workflow with Playwright and a local fixture.
  Assert the E-E-A-T, AEO, and GEO states, affected URLs, severity, and evidence,
  then compare the corresponding HTML and JSON exports with the dashboard.

## P1 — Crawl performance and scalability

- [ ] Implement the **Sonjoo Crawl Benchmark Lab** as specified in
  [CRAWL_BENCHMARK.md](CRAWL_BENCHMARK.md). Generate deterministic local sites,
  measure production crawl and audit throughput, resource consumption,
  correctness and recovery, and publish reproducible baselines for the fixed
  100-, 1,000- and 10,000-page tiers. Enforce a hard maximum of 10,000 page
  records per run, reject out-of-range workloads, and add opt-in benchmark
  execution and regression comparisons.

## P1 — Crawl Explorer

- [x] Add a **Crawl Explorer** view backed by a saved crawl. Show one row per URL
  with HTTP status, final URL, canonical, indexability reason, discovery source,
  and crawl depth. Keep the table paginated and the audit entry screen simple.
- [x] Add filters for status code, indexability, canonical target, URL path,
  and discovery source. Keep filters when opening a URL and returning to the table.
- [x] Store and display internal inlinks and outlinks for a selected URL. Include
  source URL, target URL, anchor text, and link type. A local fixture with two
  pages linking to the same 404 must show both sources.
- [x] Export filtered URL rows and broken-link inlinks as separate CSV files.
  Match the on-screen filters and test commas, quotes, Unicode, and spreadsheet
  formula prefixes.
- [x] Add list mode for pasted URLs and CSV imports. Validate and deduplicate
  inputs, record invalid rows, and keep redirect targets outside the seed list
  visible in the results without expanding the crawl scope.
- [x] Flag orphan candidates by comparing sitemap and imported URLs with
  discovered internal links. Show each candidate's discovery source and the
  crawl coverage that supports the finding.
- [x] Add a before-and-after crawl view for two saved runs. Show added and removed
  URLs and changes in status, canonical, indexability, and inbound links. Flag
  scope or crawl settings that differ between runs.

## P1 — Dashboard workflows

- [x] Show a score history chart per domain and a dashboard comparison for two
  saved audits. Reuse the existing trend and comparison APIs. Show changed
  category scores, improved and regressed rules, and differences in how the
  audits were measured.
- [x] Add an expandable group of advanced run settings in the dashboard.
  Include crawl concurrency, time limit, mobile parity, and interaction
  simulation where supported. Record the effective settings and restore them
  when rerunning the audit.
- [x] Give findings stable links within a saved report. Opening a link should
  expand and focus the relevant finding and make its evidence reachable.

## P2 — Opportunities for the local edition

- [ ] Replace ASCII-only word counting with Unicode-aware tokenization across
  word count, site-relative thin-content detection, and keyword density.
  Test Persian half-spaces, Cyrillic, and accented Latin text. Mark readability
  unmeasured for unsupported languages or insufficient samples.
- [ ] Make schema-to-content comparison entity-aware. Compare only fields that
  should be visible for the page's primary entity. Test an article that also
  declares publisher metadata and an article with a genuinely mismatched headline.
- [ ] Use the browser-observed LCP element for image-hint findings when available.
  Label any HTML-only estimate and keep it advisory. Test an author avatar that
  appears before the actual cover image in the DOM.
- [ ] Add optional local crawl schedules for saved sites. Record the schedule,
  prevent overlapping runs for one site, and surface missed runs and regressions
  in history.
- [ ] Support resumable crawls with a disk-backed frontier within the
  10,000-page maximum crawl budget. Verify a 10,000-page local crawl can stop
  and resume without losing durably completed URLs or duplicating their page
  collection requests.
- [ ] Add light and dark dashboard themes with a system preference default and
  a manual override. Check contrast and keyboard focus in both themes.

## P2 — Distribution, documentation, and integrations

- [ ] Publish prebuilt Sonjoo binaries for supported operating systems. Provide
  versioned downloads, checksums, and installation instructions. Verify that
  each binary can start the dashboard on a clean system without a Rust toolchain.
- [ ] Add a desktop launcher that opens the local dashboard and manages the
  Sonjoo process. Keep audit history shared with the CLI.
- [ ] Document configuration, exports, CI gates, the local HTTP API, and
  troubleshooting with runnable examples. Identify supported Rust library
  entry points and show how to run an audit and read findings from JavaScript
  or TypeScript through the local API.
- [ ] Write a shared Sonjoo audit workflow for agent skills. Cover starting an
  audit with the CLI or MCP, interpreting coverage, and citing findings with
  affected URLs and evidence.
- [ ] Package and test the Sonjoo audit skill for **Codex**.
- [ ] Package and test the Sonjoo audit skill for **Claude Code**.
- [ ] Package and test the Sonjoo audit skill for **Google Antigravity**.

## Last priority — Integrations requiring third-party API credentials

- [ ] Connect verified Google Search Console properties with read-only OAuth.
  Join clicks and impressions to crawled URLs for a selected date range, and
  show unmatched URLs and properties with no data explicitly.
- [ ] Add on-demand Google URL Inspection for a selected URL. Show the reported
  index status, Google-selected canonical, last crawl time, and lookup time
  alongside the local crawl result. Handle quotas and unavailable data.
- [ ] Add real-user Core Web Vitals from the Chrome UX Report. Show device,
  collection period, and page or origin scope for p75 LCP, INP, and CLS.
  Keep field metrics separate from lab measurements.
- [ ] Track citations for saved questions through a supported web-search API.
  Store the question, provider, model, timestamp, and cited URLs. Report domain
  citation frequency with its sample size, and keep failed requests out of the
  denominator.
- [ ] Evaluate answers generated by an opt-in AI provider using its API
  credentials. Show the provider, model, and citations for the generated answer.
