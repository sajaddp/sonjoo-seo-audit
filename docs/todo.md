# Sonjoo SEO Audit Roadmap

The roadmap orders **75 open issues in 62 execution groups** across five levels of delivery complexity. There are 57 single-issue groups and five coordinated groups covering the other 18 issues.

## Roadmap overview

| Level | Complexity | Groups | Issues | Points | Share of points | pain score |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| [1](#level-1) | Simple (1–3 points) | 12 | 12 | 29 | 6.1% | 6.0/10 |
| [2](#level-2) | Moderate | 20 | 20 | 100 | 21.0% | 6.7/10 |
| [3](#level-3) | Moderately complex | 15 | 15 | 120 | 25.2% | 6.9/10 |
| [4](#level-4) | Complex | 8 | 11 | 107 | 22.4% | 5.9/10 |
| [5](#level-5) | Very complex | 7 | 17 | 121 | 25.4% | 7.2/10 |
| **Total** | | **62** | **75** | **477** | **100%** | **6.6/10** |

Completing Levels 1 and 2 would address 32 issues for 129 points, or 27.0% of the estimated work.

## How to use this roadmap

- Follow the levels in order and use the table order within each level. Group numbers are stable identifiers. Independent groups and tasks with the same step number can proceed in parallel when their inputs are ready and their changes are compatible. Verify each level before moving to the next.
- Each issue appears in exactly one group. A single-issue group can meet its acceptance criteria without another open issue being completed first. A coordinated group shares evidence or has a specific prerequisite described below.
- Points estimate relative engineering effort, including implementation, integration, testing and regression risk. Use 1, 2, 3, 5, 8, 13 or 21 points per issue. Count shared work once and sum the member estimates to place a coordinated group. Points exclude fees and calendar delays. A high compatibility risk or a funding dependency can place a group in a later level without changing its effort estimate.
- `pain score` estimates how much an issue affects users on a scale from 1 (minor inconvenience) to 10 (critical disruption). It weighs severity, likely frequency and the availability of workarounds independently of engineering effort. These are planning estimates. The overview shows the mean across individual issues in each level and overall, rounded to one decimal place.
- Review the [GitHub issues](https://github.com/sajaddp/sonjoo-seo-audit/issues) and their linked comments for the full scope and acceptance criteria. The [GitHub Project](https://github.com/users/sajaddp/projects/4) tracks progress. Close each issue only after verifying its own requirements.
- Keep each issue intact within its assigned level. Coordinate shared data contracts and test fixtures before implementation. Use focused pull requests that can be reviewed and verified independently.

## Level 1

**Simple · 12 groups · 12 issues · 29 points**

Start with narrowly scoped fixes and tools that use existing audit evidence. Check agreement between the CLI, dashboard and exported reports wherever the same finding appears.

| Group | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 1 | [#225](https://github.com/sajaddp/sonjoo-seo-audit/issues/225) | Recognize additional Turkish privacy notices and terms links in E-E-A-T checks. | 1 | 3/10 |
| 2 | [#201](https://github.com/sajaddp/sonjoo-seo-audit/issues/201) | Explain how a zero lower bound can coexist with a provisional score in Markdown and CLI reports. | 1 | 8/10 |
| 3 | [#223](https://github.com/sajaddp/sonjoo-seo-audit/issues/223) | Link dashboard startup errors to specific troubleshooting steps. | 2 | 6/10 |
| 4 | [#202](https://github.com/sajaddp/sonjoo-seo-audit/issues/202) | Show URLs excluded by `robots.txt` in Markdown crawl reports and distinguish samples from complete lists. | 2 | 7/10 |
| 5 | [#215](https://github.com/sajaddp/sonjoo-seo-audit/issues/215) | Build and preview campaign URLs with UTM parameters while preserving existing query values. | 2 | 3/10 |
| 6 | [#229](https://github.com/sajaddp/sonjoo-seo-audit/issues/229) | Check that pagination destinations declared in the document head have matching crawlable links in the page body. | 3 | 5/10 |
| 7 | [#210](https://github.com/sajaddp/sonjoo-seo-audit/issues/210) | Preview and edit search result snippets for desktop and mobile. | 3 | 6/10 |
| 8 | [#203](https://github.com/sajaddp/sonjoo-seo-audit/issues/203) | Exclude pages with a known referring page from orphan counts across reports and exports. | 3 | 9/10 |
| 9 | [#230](https://github.com/sajaddp/sonjoo-seo-audit/issues/230) | Detect mismatches between resource usage and the returned MIME type. | 3 | 6/10 |
| 10 | [#213](https://github.com/sajaddp/sonjoo-seo-audit/issues/213) | Analyze keyword use, phrase frequency and readability in unpublished drafts. | 3 | 5/10 |
| 11 | [#224](https://github.com/sajaddp/sonjoo-seo-audit/issues/224) | Preserve the previous JSON report if an uncompressed export fails. | 3 | 9/10 |
| 12 | [#231](https://github.com/sajaddp/sonjoo-seo-audit/issues/231) | Group XML sitemap entries by directory with URL counts, likely page types and examples. | 3 | 5/10 |

## Level 2

**Moderate · 20 groups · 20 issues · 100 points**

Each group can ship independently. The topic view can use existing semantic clusters. Keyword gap analysis can use imported ranking data. The Excel tracker uses recorded repairs even when a project has no manual checklist.

| Group | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 13 | [#233](https://github.com/sajaddp/sonjoo-seo-audit/issues/233) | Audit Bing AI training and grounding preferences separately from search indexing directives. | 5 | 4/10 |
| 14 | [#228](https://github.com/sajaddp/sonjoo-seo-audit/issues/228) | Check localized structured data against the document language and canonical URL. | 5 | 6/10 |
| 15 | [#227](https://github.com/sajaddp/sonjoo-seo-audit/issues/227) | Identify potentially indexable staging copies using authorized staging and production mappings. | 5 | 8/10 |
| 16 | [#234](https://github.com/sajaddp/sonjoo-seo-audit/issues/234) | Compare each page with its user-defined target keyword. | 5 | 7/10 |
| 17 | [#214](https://github.com/sajaddp/sonjoo-seo-audit/issues/214) | Track manual SEO reviews with a persistent project checklist and Markdown export. | 5 | 6/10 |
| 18 | [#239](https://github.com/sajaddp/sonjoo-seo-audit/issues/239) | Export an Excel remediation tracker with owners, due dates, editable statuses and progress totals. | 5 | 8/10 |
| 19 | [#247](https://github.com/sajaddp/sonjoo-seo-audit/issues/247) | Chart international SEO coverage, including languages, regions, `lang` and `hreflang`. | 5 | 5/10 |
| 20 | [#246](https://github.com/sajaddp/sonjoo-seo-audit/issues/246) | Chart word counts, readability, titles, descriptions, H1 headings and image alt text coverage. | 5 | 6/10 |
| 21 | [#244](https://github.com/sajaddp/sonjoo-seo-audit/issues/244) | Visualize incoming link distribution and internal link strength by crawl depth. | 5 | 7/10 |
| 22 | [#251](https://github.com/sajaddp/sonjoo-seo-audit/issues/251) | Compare canonical targets and indexing directives across visitor and simulated crawler responses. | 5 | 9/10 |
| 23 | [#237](https://github.com/sajaddp/sonjoo-seo-audit/issues/237) | Check whether page content, links and named controls support a specified visitor task. | 5 | 5/10 |
| 24 | [#222](https://github.com/sajaddp/sonjoo-seo-audit/issues/222) | Manage multiple agent skill installations and preserve custom copies during replacement. | 5 | 4/10 |
| 25 | [#212](https://github.com/sajaddp/sonjoo-seo-audit/issues/212) | Build, test and export `robots.txt` policies with [expanded crawler profiles](https://github.com/sajaddp/sonjoo-seo-audit/issues/212#issuecomment-8034558702). | 5 | 7/10 |
| 27 | [#226](https://github.com/sajaddp/sonjoo-seo-audit/issues/226) | Test missing URLs across selected route templates for suspected soft 404 responses. | 5 | 8/10 |
| 28 | [#181](https://github.com/sajaddp/sonjoo-seo-audit/issues/181) | Visualize existing semantic topic clusters and let users inspect their member pages. | 5 | 5/10 |
| 29 | [#207](https://github.com/sajaddp/sonjoo-seo-audit/issues/207) | Classify HTTP errors on linked destinations and retain referring pages. | 5 | 9/10 |
| 30 | [#236](https://github.com/sajaddp/sonjoo-seo-audit/issues/236) | Identify competitor keyword gaps using comparable imported or authorized ranking observations. | 5 | 6/10 |
| 31 | [#250](https://github.com/sajaddp/sonjoo-seo-audit/issues/250) | Chart canonical implementation across the inventory and filter by indexability. | 5 | 7/10 |
| 32 | [#73](https://github.com/sajaddp/sonjoo-seo-audit/issues/73) | Retrieve real-user Core Web Vitals from the Chrome UX Report (CrUX) with explicit URL and origin coverage. | 5 | 8/10 |
| 34 | [#150](https://github.com/sajaddp/sonjoo-seo-audit/issues/150) | Extend Search Console page analytics and CSV imports beyond 1,000 rows with bounded pagination. | 5 | 8/10 |

## Level 3

**Moderately complex · 15 groups · 15 issues · 120 points**

Coordinate data formats across related features while keeping the integrations optional. Preserve separate sources for CrUX field data, remote PageSpeed Insights measurements and local Lighthouse runs. PDF export can start with existing charts and adopt new ones as they become available.

| Group | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 35 | [#211](https://github.com/sajaddp/sonjoo-seo-audit/issues/211) | Generate editable JSON-LD from audited page evidence and validate the proposed markup. | 8 | 6/10 |
| 36 | [#241](https://github.com/sajaddp/sonjoo-seo-audit/issues/241) | Share links that reproduce filters, columns and sorting for authorized viewers of a saved report. | 8 | 7/10 |
| 37 | [#242](https://github.com/sajaddp/sonjoo-seo-audit/issues/242) | Chart changes to six SEO elements between original HTML and the rendered page. | 8 | 8/10 |
| 38 | [#243](https://github.com/sajaddp/sonjoo-seo-audit/issues/243) | Show historical trends for individual audit metrics and findings across comparable runs. | 8 | 9/10 |
| 39 | [#248](https://github.com/sajaddp/sonjoo-seo-audit/issues/248) | Set performance budgets and chart resource sizes and budget overruns. | 8 | 6/10 |
| 40 | [#209](https://github.com/sajaddp/sonjoo-seo-audit/issues/209) | Compare SEO findings across multiple sites with visible differences in scope and coverage. | 8 | 7/10 |
| 41 | [#235](https://github.com/sajaddp/sonjoo-seo-audit/issues/235) | Extract and rank important keyphrases locally from page content. | 8 | 5/10 |
| 42 | [#75](https://github.com/sajaddp/sonjoo-seo-audit/issues/75) | Match Google Analytics 4 landing-page sessions and key events to crawled URLs. | 8 | 7/10 |
| 44 | [#76](https://github.com/sajaddp/sonjoo-seo-audit/issues/76) | Import optional external backlink metrics and support [manual disavow file export](https://github.com/sajaddp/sonjoo-seo-audit/issues/76#issuecomment-8031496162). | 8 | 6/10 |
| 45 | [#80](https://github.com/sajaddp/sonjoo-seo-audit/issues/80) | Refresh Looker Studio reports from selected saved audits on a schedule. | 8 | 6/10 |
| 46 | [#249](https://github.com/sajaddp/sonjoo-seo-audit/issues/249) | Let users select analytical charts and tables for printable client PDF reports. | 8 | 8/10 |
| 47 | [#205](https://github.com/sajaddp/sonjoo-seo-audit/issues/205) | Detect redirecting destinations across the crawl graph and [generate redirect rules from reviewed mappings](https://github.com/sajaddp/sonjoo-seo-audit/issues/205#issuecomment-8031495143). | 8 | 8/10 |
| 48 | [#189](https://github.com/sajaddp/sonjoo-seo-audit/issues/189) | Track keyword rankings over time by location and device. | 8 | 7/10 |
| 49 | [#74](https://github.com/sajaddp/sonjoo-seo-audit/issues/74) | Run optional PageSpeed Insights measurements and [chart metric distributions by device and source](https://github.com/sajaddp/sonjoo-seo-audit/issues/74#issuecomment-8034570688). | 8 | 7/10 |
| 50 | [#232](https://github.com/sajaddp/sonjoo-seo-audit/issues/232) | Run optional local Lighthouse audits across selected URLs. | 8 | 6/10 |

## Level 4

**Complex · 8 groups · 11 issues · 107 points**

Groups 51–55 have independent acceptance criteria. The million-page benchmark can use a released build before the pipeline optimization in Group 60. Record the build and test conditions so later results can be compared.

| Group | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 51 | [#82](https://github.com/sajaddp/sonjoo-seo-audit/issues/82) | Provide multilingual spelling and grammar diagnostics with language-specific terminology and evidence. | 13 | 5/10 |
| 52 | [#148](https://github.com/sajaddp/sonjoo-seo-audit/issues/148) | Support optional local sentence embeddings for content similarity, topical focus and clustering. | 13 | 4/10 |
| 53 | [#182](https://github.com/sajaddp/sonjoo-seo-audit/issues/182) | Let users choose the dashboard language and support right-to-left layouts alongside URLs, code and source text. | 13 | 7/10 |
| 54 | [#84](https://github.com/sajaddp/sonjoo-seo-audit/issues/84) | Run optional per-page AI prompts with consent and cost controls, including [content quality and search intent presets](https://github.com/sajaddp/sonjoo-seo-audit/issues/84#issuecomment-8034559621). | 13 | 5/10 |
| 55 | [#149](https://github.com/sajaddp/sonjoo-seo-audit/issues/149) | Publish a reproducible end-to-end benchmark of at least one million pages using a released executable. | 13 | 4/10 |

### Group 56 — Duplicate groups and editable metadata (13 points)

Agree on how to represent conflicting canonical evidence before building the metadata editor. The inventory chart in Group 31 can share filters with this work. It can ship independently.

| Step | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 1 | [#206](https://github.com/sajaddp/sonjoo-seo-audit/issues/206) | Identify duplicate content groups with missing or inconsistent canonicals and [visualize duplicate distribution and canonical consistency](https://github.com/sajaddp/sonjoo-seo-audit/issues/206#issuecomment-8034569119). | 8 | 9/10 |
| 2 | [#208](https://github.com/sajaddp/sonjoo-seo-audit/issues/208) | Validate Open Graph completeness and [generate editable HTML metadata](https://github.com/sajaddp/sonjoo-seo-audit/issues/208#issuecomment-8031495503). Use the canonical evidence from step 1 and leave unresolved choices to the reviewer. | 5 | 6/10 |

### Group 57 — First discovery and radial crawl navigation (13 points)

The radial view needs recorded parent relationships. Establish that evidence first so missing parents and alternative roots remain distinguishable from the original crawl.

| Step | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 1 | [#245](https://github.com/sajaddp/sonjoo-seo-audit/issues/245) | Record first-discovery paths and let users rebuild an exploratory crawl map from a selected URL. | 8 | 7/10 |
| 2 | [#252](https://github.com/sajaddp/sonjoo-seo-audit/issues/252) | Use recorded discovery relationships for a radial crawl view alongside the directory sunburst. Preserve filters, accessible navigation and coverage limits. | 5 | 4/10 |

### Group 58 — Repair planning and report verification (16 points)

Agree on stable repair references and effort bands. Checks for counts and references can start independently. Verifying effort claims requires the estimates from step 1.

| Step | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 1 | [#238](https://github.com/sajaddp/sonjoo-seo-audit/issues/238) | Prioritize repairs in an impact and effort matrix with documented estimates and explicit unknowns. | 8 | 9/10 |
| 2 | [#240](https://github.com/sajaddp/sonjoo-seo-audit/issues/240) | Check custom report narratives against audit evidence, including repair references, numbers, units and effort estimates. | 8 | 5/10 |

## Level 5

**Very complex · 7 groups · 17 issues · 121 points**

Groups 26 and 43 depend on funding for platform signing credentials and access to the respective release services. Schedule each platform independently when its signing budget and credentials are available.

Group 33 carries a compatibility risk across direct JSON exports and downloads of saved audits. Measure duplication on a reproducible crawl first. If the export changes, compare size and evidence coverage on the same crawl, verify that each finding still maps to its URLs and check that large reports still stream within the memory budget.

Keep cross-browser support and throughput work independently measurable. For performance comparisons, establish a reproducible baseline, keep JavaScript rendering enabled and verify accuracy across small, medium and large workloads.

| Group | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 26 | [#187](https://github.com/sajaddp/sonjoo-seo-audit/issues/187) | Sign Windows installers for x64 and ARM64 and verify publisher identity. | 5 | 8/10 |
| 33 | [#191](https://github.com/sajaddp/sonjoo-seo-audit/issues/191) | Measure redundant data in full JSON exports and reduce confirmed duplication while preserving detailed evidence. | 5 | 6/10 |
| 43 | [#188](https://github.com/sajaddp/sonjoo-seo-audit/issues/188) | Sign and notarize macOS builds for Apple silicon and Intel. | 8 | 9/10 |
| 59 | [#81](https://github.com/sajaddp/sonjoo-seo-audit/issues/81) | Evaluate and support optional Firefox and WebKit rendering with explicit engine identity and measurement limits. | 21 | 4/10 |
| 60 | [#152](https://github.com/sajaddp/sonjoo-seo-audit/issues/152) | Improve audit throughput through hardware-aware processing and pipeline optimization while preserving coverage and bounded memory. | 21 | 9/10 |

### Group 61 — Verified CLI updates (23 points)

Start with signed release metadata. The update command and the background notifier can then proceed in parallel. The doctor command needs both verified metadata and the explicit refresh path provided by the update command. Windows and macOS package signing remain separate in Groups 26 and 43.

| Step | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 1 | [#220](https://github.com/sajaddp/sonjoo-seo-audit/issues/220) | Publish and verify signed release metadata, including target identity, expiry and withdrawn releases. | 8 | 8/10 |
| 2 | [#218](https://github.com/sajaddp/sonjoo-seo-audit/issues/218) | Implement `sonjoo self update` and `--check` with verified downloads and safe replacement for supported installations. | 8 | 7/10 |
| 2 | [#219](https://github.com/sajaddp/sonjoo-seo-audit/issues/219) | Notify interactive CLI users of available updates at most once a day using a verified cache. | 5 | 5/10 |
| 3 | [#221](https://github.com/sajaddp/sonjoo-seo-audit/issues/221) | Show the installed version and latest verified release in `sonjoo self doctor`. Keep it read-only and direct users to `self update --check` for a fresh check. | 2 | 4/10 |

### Group 62 — Search Console query and landing-page analysis (38 points)

Build the shared query and landing-page dataset once in step 1. Group 34 expands page-level coverage independently. It cannot supply the query dimension by itself. Keep property, date range, dimensions, matching, aggregation and partial coverage consistent across these analyses.

| Step | Issue | Scope | Points | pain score |
| ---: | --- | --- | ---: | ---: |
| 1 | [#156](https://github.com/sajaddp/sonjoo-seo-audit/issues/156) | Associate queries with landing pages and flag possible keyword cannibalization across URLs. | 5 | 8/10 |
| 2 | [#158](https://github.com/sajaddp/sonjoo-seo-audit/issues/158) | Find high-impression queries near the top of search results using adjustable position and impression thresholds. | 2 | 8/10 |
| 2 | [#160](https://github.com/sajaddp/sonjoo-seo-audit/issues/160) | Review page titles against the queries that generate the most impressions. | 3 | 6/10 |
| 2 | [#157](https://github.com/sajaddp/sonjoo-seo-audit/issues/157) | Identify low CTR against comparable observations and [chart clicks and CTR by position, device and brand segment](https://github.com/sajaddp/sonjoo-seo-audit/issues/157#issuecomment-8034569935). | 5 | 8/10 |
| 2 | [#162](https://github.com/sajaddp/sonjoo-seo-audit/issues/162) | Compare query performance across periods and distinguish site-wide declines from shifts between landing pages. | 5 | 9/10 |
| 2 | [#163](https://github.com/sajaddp/sonjoo-seo-audit/issues/163) | Prioritize verified repairs using search exposure while keeping critical blockers visible. | 5 | 9/10 |
| 2 | [#159](https://github.com/sajaddp/sonjoo-seo-audit/issues/159) | Find content gaps by comparing queries that already generate impressions with page headings and visible text. | 5 | 7/10 |
| 3 | [#161](https://github.com/sajaddp/sonjoo-seo-audit/issues/161) | Use query evidence, relevant passages and existing link relationships to suggest internal links without duplicating them. | 8 | 8/10 |

## Verification and maintenance

Before advancing to the next level, review the completed work independently.

- [ ] Verify every issue against its acceptance criteria and relevant comments. Resolve and retest blocking findings before closing the issue.
- [ ] Run applicable formatting, lint, type, build and test checks. Cover failure paths, regressions and compatibility with saved audits and public interfaces.
- [ ] Check affected dashboard, CLI, HTTP API, MCP and export workflows. Keep unavailable measurements separate from zero values and confirmed failures.
- [ ] Compare execution time, throughput, memory and disk usage against a reproducible baseline. Preserve bounded processing, audit accuracy and evidence coverage at every level.
- [ ] Review privacy, permissions, credential handling and external data transfers. Keep core audits usable without optional services.
- [ ] Update affected documentation and examples. Ensure the corresponding pull requests have merged into `main` and the project reflects verified progress.

Remove an issue from this roadmap only after its implementation has merged and its requirements have been verified. Retain any unresolved work. Assign each newly approved issue to one group and count shared work once. Recalculate group estimates, level totals and progress figures after changes. Remove empty groups and levels while preserving the order and identifiers of the remaining work unless a revised plan is approved.
