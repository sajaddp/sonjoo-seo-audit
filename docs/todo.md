# Sonjoo TODO

## P0 — Audit and reporting

- [ ] Name the report sections **E-E-A-T Signals** and **AI Search Readiness (GEO)**.
  Keep their existing category IDs. Make the full names and acronyms searchable,
  and show both sections in the summary even when they have no warnings.
- [ ] Add a rule coverage summary to the CLI, dashboard, HTML, and JSON reports.
  Show catalog size, selected rules, measured results, advisory results, and
  reasons for unmeasured rules. Keep the counts consistent across formats.
- [ ] Make E-E-A-T checks depend on page type. Show the URL and evidence for the
  author, credentials, sources, and publication dates where relevant. Mark
  expertise and source quality for manual review when the evidence is insufficient.
- [ ] Add an **AEO** report for a user-supplied question and page. Quote the
  passage that answers the question and show any missing part or supporting
  source. Record an unavailable or inconclusive assessment explicitly.
- [ ] Report GEO crawler access by provider and purpose. Show the matching
  `robots.txt` directive for each audited URL. Test independent controls for
  OpenAI search and training, and keep Google Search AI controls distinct from
  `Google-Extended`.
- [ ] Validate `/llms.txt` with a direct request. Report a valid file without a page
  link, a broken reference, and an HTML fallback as different outcomes. Keep the
  check informational and outside the audit score.
- [ ] Add a fix queue ordered by severity, affected URL count, and estimated
  effect on the audit score. Show why each issue appears in its position.
- [ ] Verify the URL-to-report workflow with Playwright and a local fixture.
  Assert the E-E-A-T, AEO, and GEO states, affected URLs, severity, and evidence,
  then compare the corresponding HTML and JSON exports with the dashboard.

## P1 — Crawl Explorer

- [ ] Add a **Crawl Explorer** view backed by a saved crawl. Show one row per URL
  with HTTP status, final URL, canonical, indexability reason, discovery source,
  and crawl depth. Keep the table paginated and the audit entry screen simple.
- [ ] Add filters for status code, indexability, canonical target, URL path,
  and discovery source. Keep filters when opening a URL and returning to the table.
- [ ] Store and display internal inlinks and outlinks for a selected URL. Include
  source URL, target URL, anchor text, and link type. A local fixture with two
  pages linking to the same 404 must show both sources.
- [ ] Export filtered URL rows and broken-link inlinks as separate CSV files.
  Match the on-screen filters and test commas, quotes, Unicode, and spreadsheet
  formula prefixes.
- [ ] Add list mode for pasted URLs and CSV imports. Validate and deduplicate
  inputs, record invalid rows, and keep redirect targets outside the seed list
  visible in the results without expanding the crawl scope.
- [ ] Flag orphan candidates by comparing sitemap and imported URLs with
  discovered internal links. Show each candidate's discovery source and the
  crawl coverage that supports the finding.
- [ ] Add a before-and-after crawl view for two saved runs. Show added and removed
  URLs and changes in status, canonical, indexability, and inbound links. Flag
  scope or crawl settings that differ between runs.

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
- [ ] Add optional local crawl schedules for saved sites. Record the schedule,
  prevent overlapping runs for one site, and surface missed runs and regressions
  in history.
- [ ] Support large, resumable crawls with a disk-backed frontier. Verify a local
  crawl above 1,000 URLs can stop and resume without losing completed URLs or
  duplicating requests for completed pages.
