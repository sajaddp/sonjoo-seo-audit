# Sonjoo SEO Audit Roadmap

The roadmap orders **28 open issues in 15 execution groups** across two remaining levels of delivery complexity. There are 10 single-issue groups and five coordinated groups covering the other 18 issues.

## Roadmap overview

| Level | Complexity | Groups | Issues | Points | Share of points | pain score |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| [4](#level-4) | Complex | 8 | 11 | 107 | 46.9% | 5.9/10 |
| [5](#level-5) | Very complex | 7 | 17 | 121 | 53.1% | 7.2/10 |
| **Total** | | **15** | **28** | **228** | **100%** | **6.7/10** |

## How to use this roadmap

- Follow the levels in order and use the table order within each level. Group numbers are stable identifiers. Independent groups and tasks with the same step number can proceed in parallel when their inputs are ready and their changes are compatible. Verify each level before moving to the next.
- Each issue appears in exactly one group. A single-issue group can meet its acceptance criteria without another open issue being completed first. A coordinated group shares evidence or has a specific prerequisite described below.
- Points estimate relative engineering effort, including implementation, integration, testing and regression risk. Use 1, 2, 3, 5, 8, 13 or 21 points per issue. Count shared work once and sum the member estimates to place a coordinated group. Points exclude fees and calendar delays. A high compatibility risk or a funding dependency can place a group in a later level without changing its effort estimate.
- `pain score` estimates how much an issue affects users on a scale from 1 (minor inconvenience) to 10 (critical disruption). It weighs severity, likely frequency and the availability of workarounds independently of engineering effort. These are planning estimates. The overview shows the mean across individual issues in each level and overall, rounded to one decimal place.
- Review the [GitHub issues](https://github.com/sajaddp/sonjoo-seo-audit/issues) and their linked comments for the full scope and acceptance criteria. The [GitHub Project](https://github.com/users/sajaddp/projects/4) tracks progress. Close each issue only after verifying its own requirements.
- Keep each issue intact within its assigned level. Coordinate shared data contracts and test fixtures before implementation. Use focused pull requests that can be reviewed and verified independently.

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

Build the shared query and landing-page dataset once in step 1. Page-level Search Console data alone cannot supply the query dimension. Keep property, date range, dimensions, matching, aggregation and partial coverage consistent across these analyses.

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
