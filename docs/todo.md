# Sonjoo SEO Audit Roadmap

Sonjoo's development roadmap follows a **user pain point first** approach. Development priorities reflect the problems SEO professionals, developers, and agencies encounter when auditing websites, investigating findings, managing changes, and identifying opportunities for improvement.

The roadmap organizes related issues into execution groups to encourage shared implementation, reduce duplicated work, improve architectural consistency, and simplify testing and verification.

## Roadmap overview

| Phase | Focus | Execution groups | Issues |
|---:|---|---:|---:|
| 1 | Audit Accuracy, Dashboard and Reporting | 4 | 11 |
| 2 | Crawling, Site Architecture and Archiving | 5 | 11 |
| 3 | Content Intelligence and Search Performance | 6 | 12 |
| 4 | External Integrations and Automation | 4 | 7 |
| 5 | Performance, Scalability and Product Maturity | 4 | 7 |
| | **Total** | **23** | **48** |

## Development principles

- Follow the phase order defined in this roadmap.
- Each issue belongs to exactly one phase and one execution group.
- Complete the entire scope and all acceptance criteria of each issue within its assigned phase.
- Never split an issue across phases or defer part of its requirements to a later phase.
- Treat each execution group as a coordinated unit of development.
- Review all issues within a group before making implementation decisions.
- Identify shared data requirements, dependencies, processing logic, and testing needs before implementing related features.
- Reuse existing infrastructure wherever it satisfies the requirements.
- Avoid duplicated implementations, unnecessary abstractions, speculative architecture, and unrelated refactoring.
- Preserve audit accuracy, evidence quality, security, privacy, performance, and backward compatibility.
- Maintain bounded resource usage across small and large audits.
- Preserve the independence and reliability of the core local auditing engine.
- Verify every issue against its individual acceptance criteria before considering it complete.
- Complete and independently verify each phase before proceeding to the next phase.

## Execution strategy

### Grouped implementation

Issues within the same execution group should be reviewed and planned together.

Where appropriate, implement shared functionality once and reuse it across the related issues. Consider common data structures, storage requirements, processing pipelines, user interface components, and regression tests.

Each issue must remain independently understandable, traceable, and verifiable.

### Parallel execution

Independent execution groups and implementation tasks may proceed in parallel when their dependencies and change boundaries allow it.

Coordinate changes that affect shared files, database schemas, public interfaces, report formats, or common processing pipelines.

Avoid parallel implementations that introduce conflicting behavior or duplicate shared infrastructure.

### Branches and pull requests

A phase may contain multiple branches and pull requests.

An execution group may be implemented through one or more pull requests depending on its size, complexity, dependencies, and review requirements.

Keep changes focused, independently reviewable, and verifiable. Choose pull request boundaries according to the actual implementation rather than the number of issues.

### Performance and regression control

Establish a reproducible performance baseline before beginning the roadmap.

Monitor relevant changes in execution time, memory consumption, disk usage, and processing throughput throughout development.

Investigate meaningful regressions as they appear. Preserve the accuracy and completeness of audit results while improving performance.

The dedicated optimization work in Phase 5 does not replace performance validation during earlier phases.

## Tracking and source of truth

The [GitHub Project](https://github.com/users/sajaddp/projects/4) tracks development progress.

Individual [GitHub issues](https://github.com/sajaddp/sonjoo-seo-audit/issues) define implementation scope, technical requirements, prerequisites, and acceptance criteria.

This roadmap defines development priorities, execution groups, and implementation order. The summaries below do not replace the complete requirements of individual issues.

---

## Phase 1 — Audit Accuracy, Dashboard and Reporting

### User problem

SEO professionals need to trust audit findings, understand the actual impact of each problem, compare website changes, and communicate results clearly to clients and developers.

Irrelevant findings, inaccurate affected URL counts, incomplete comparisons, and difficult report navigation increase investigation time and reduce confidence in audit results.

### Objective

Improve the accuracy, clarity, consistency, and practical usefulness of audit findings and reports throughout the Sonjoo dashboard and reporting workflow.

### Group A — Finding accuracy and evidence attribution

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#183](https://github.com/sajaddp/sonjoo-seo-audit/issues/183) | Avoid irrelevant on-page SEO warnings on HTTP error responses. |
| 2 | [#184](https://github.com/sajaddp/sonjoo-seo-audit/issues/184) | Count affected targets accurately for sitemap and other site-wide findings. |
| 3 | [#170](https://github.com/sajaddp/sonjoo-seo-audit/issues/170) | Identify conflicting telephone numbers and organization names in structured data and visible page content. |

**Shared implementation considerations**

- Rule applicability and measurement coverage.
- Accurate attribution of findings to affected pages and targets.
- Evidence consistency across summaries, repair priorities, and exports.
- Regression tests for false positives, ambiguous evidence, and incorrect counts.

### Group B — Dashboard usability and finding classification

| Order | Issue | Scope |
|---:|---|---|
| 4 | [#180](https://github.com/sajaddp/sonjoo-seo-audit/issues/180) | Allow users to classify findings as issues, warnings, or opportunities. |
| 5 | [#197](https://github.com/sajaddp/sonjoo-seo-audit/issues/197) | Improve dashboard usability, audit insights, historical comparisons, and report navigation. |

**Shared implementation considerations**

- Finding classification and repair priorities.
- Report navigation and investigation state.
- Historical audit selection and compatible filters.
- Evidence presentation and measurement coverage.
- Efficient handling of large findings.

Issue #197 includes all eight proposed enhancements for Sonjoo 1.7.0. Keep them together as a single issue and preserve their classification as product enhancements.

### Group C — Historical audit and content comparisons

| Order | Issue | Scope |
|---:|---|---|
| 6 | [#178](https://github.com/sajaddp/sonjoo-seo-audit/issues/178) | Show page word count changes between saved crawls. |
| 7 | [#176](https://github.com/sajaddp/sonjoo-seo-audit/issues/176) | Calculate and display the percentage of page content that changed between crawls. |
| 8 | [#177](https://github.com/sajaddp/sonjoo-seo-audit/issues/177) | Compare structured data entities and properties between saved crawls. |

**Shared implementation considerations**

- Historical audit storage and retrieval.
- URL matching and comparison eligibility.
- Previous and current measurement evidence.
- Consistent representation of additions, removals, changes, and unavailable measurements.
- Compatibility with saved audits that lack newer evidence.

### Group D — Dashboard customization and professional reporting

| Order | Issue | Scope |
|---:|---|---|
| 9 | [#145](https://github.com/sajaddp/sonjoo-seo-audit/issues/145) | Allow users to configure and save dashboard widget layouts. |
| 10 | [#146](https://github.com/sajaddp/sonjoo-seo-audit/issues/146) | Provide a dedicated Social Meta Tags view for Open Graph and X Cards. |
| 11 | [#143](https://github.com/sajaddp/sonjoo-seo-audit/issues/143) | Support fully white-label client PDF reports with selectable sections. |

**Shared implementation considerations**

- Reusable report components and presentation preferences.
- Consistent metrics, filtering, and evidence presentation.
- Dashboard and export consistency.
- Report customization and accessibility.

### Expected outcome

Users can investigate accurate findings, understand affected URLs, maintain context across audits, measure website changes, customize their dashboard, and deliver professional reports to clients.

---

## Phase 2 — Crawling, Site Architecture and Archiving

### User problem

Website behavior can vary depending on URL structure, link placement, rendering, crawler identity, and server responses.

SEO professionals also need to investigate site architecture, extract custom information, and preserve historical website content for future analysis.

### Objective

Extend Sonjoo's crawling capabilities, improve the investigation of crawler-specific behavior, expand site architecture analysis, and provide practical website archiving and replay workflows.

### Group A — Crawl discovery and document validation

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#144](https://github.com/sajaddp/sonjoo-seo-audit/issues/144) | Exclude crawl links by their DOM location using link path rules. |
| 2 | [#171](https://github.com/sajaddp/sonjoo-seo-audit/issues/171) | Check trailing-slash URL variants even when only one form is linked. |
| 3 | [#83](https://github.com/sajaddp/sonjoo-seo-audit/issues/83) | Extend AMP checks with official AMP validation. |

**Shared implementation considerations**

- Link discovery and crawl eligibility.
- URL normalization and existing response reuse.
- Raw HTML and rendered document handling.
- Crawl scope, request limits, and diagnostic evidence.

### Group B — Crawler-specific response analysis

| Order | Issue | Scope |
|---:|---|---|
| 4 | [#166](https://github.com/sajaddp/sonjoo-seo-audit/issues/166) | Compare HTTP status codes and redirect paths across crawler user agents. |
| 5 | [#167](https://github.com/sajaddp/sonjoo-seo-audit/issues/167) | Detect challenge pages and CAPTCHAs returned to crawler user agents with HTTP 200. |
| 6 | [#168](https://github.com/sajaddp/sonjoo-seo-audit/issues/168) | Identify meaningful content differences across crawler user agents. |

**Shared implementation considerations**

- Baseline requests and selected crawler profiles.
- Comparable request conditions and response evidence.
- Reuse of collected responses across related diagnostics.
- Request budgets, cancellation, and incomplete measurements.
- Distinction between HTTP failures, challenge pages, and content differences.
- Accurate labeling of simulated user-agent observations.

### Group C — Visual custom extraction

| Order | Issue | Scope |
|---:|---|---|
| 7 | [#175](https://github.com/sajaddp/sonjoo-seo-audit/issues/175) | Create custom extraction rules by selecting elements in a page preview. |

**Implementation considerations**

- Existing custom extraction profiles and preview functionality.
- DOM inspection and selector generation.
- CSS selector and XPath editing.
- Match counts and extracted value previews.

### Group D — Site architecture visualization and export

| Order | Issue | Scope |
|---:|---|---|
| 8 | [#147](https://github.com/sajaddp/sonjoo-seo-audit/issues/147) | Add an interactive Sunburst visualization to site architecture reports. |
| 9 | [#179](https://github.com/sajaddp/sonjoo-seo-audit/issues/179) | Export site architecture visualizations as interactive HTML and SVG. |

**Shared implementation considerations**

- Existing site architecture data and directory hierarchies.
- Graph filtering, navigation, and selection.
- Accurate representation of complete and partial datasets.
- Scalable rendering and consistent exported visualizations.

### Group E — Website archiving and replay

| Order | Issue | Scope |
|---:|---|---|
| 10 | [#165](https://github.com/sajaddp/sonjoo-seo-audit/issues/165) | Export website crawl archives as WACZ files. |
| 11 | [#164](https://github.com/sajaddp/sonjoo-seo-audit/issues/164) | Replay archived website pages and resources within the Sonjoo dashboard. |

**Shared implementation considerations**

- Existing website capture and WARC export infrastructure.
- Archived resource identification and retrieval.
- Original URL and capture metadata preservation.
- Archive completeness and missing resource reporting.
- Safe handling and isolation of archived website content.

### Expected outcome

Users can control link discovery more precisely, investigate differences in crawler responses, create extraction rules visually, explore and share site architecture, and inspect historical website captures.

---

## Phase 3 — Content Intelligence and Search Performance

### User problem

Technical audit findings alone do not always explain which improvements will have the greatest impact on organic search performance.

SEO professionals need to connect search visibility, user queries, page content, internal links, and technical findings to identify meaningful opportunities for growth.

### Objective

Combine Google Search Console observations with Sonjoo's crawl evidence and content analysis capabilities to help users prioritize improvements and investigate search performance.

### Group A — Search Console coverage and query analysis

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#150](https://github.com/sajaddp/sonjoo-seo-audit/issues/150) | Extend Google Search Console Search Analytics beyond 1,000 page rows. |
| 2 | [#156](https://github.com/sajaddp/sonjoo-seo-audit/issues/156) | Identify potential keyword cannibalization across URLs using Search Console queries. |

**Shared implementation considerations**

- Search Analytics pagination and import coverage.
- Query and landing-page relationships.
- Property selection, date ranges, and filters.
- URL matching, duplicate prevention, and missing observations.
- Reusable search performance evidence for subsequent analysis.

### Group B — Search performance opportunities

| Order | Issue | Scope |
|---:|---|---|
| 3 | [#158](https://github.com/sajaddp/sonjoo-seo-audit/issues/158) | Identify high-impression queries near the top of search results. |
| 4 | [#157](https://github.com/sajaddp/sonjoo-seo-audit/issues/157) | Identify low-CTR queries using comparable Search Console observations. |
| 5 | [#162](https://github.com/sajaddp/sonjoo-seo-audit/issues/162) | Detect declines in search performance for individual queries over time. |

**Shared implementation considerations**

- Clicks, impressions, CTR, and average position.
- Comparable observations and sufficient sample coverage.
- Historical period comparisons.
- Filtering, sorting, and investigation of search opportunities.
- Distinction between missing data and measured zero values.

### Group C — Search-informed repair prioritization

| Order | Issue | Scope |
|---:|---|---|
| 6 | [#163](https://github.com/sajaddp/sonjoo-seo-audit/issues/163) | Prioritize verified SEO repairs using Search Console search exposure. |

**Implementation considerations**

- Integration with the existing repair queue.
- Accurate aggregation of affected pages.
- Search visibility and traffic coverage.
- Traceability between findings, landing pages, and queries.

### Group D — Semantic analysis and topic visualization

| Order | Issue | Scope |
|---:|---|---|
| 7 | [#148](https://github.com/sajaddp/sonjoo-seo-audit/issues/148) | Support optional local sentence embeddings for semantic content analysis. |
| 8 | [#181](https://github.com/sajaddp/sonjoo-seo-audit/issues/181) | Visualize semantic content clusters and their member pages. |

**Shared implementation considerations**

- Existing semantic similarity and clustering capabilities.
- Model identity, language coverage, and measurement compatibility.
- Topic membership and content relevance.
- Distinction between isolated pages and unavailable analysis.
- Resource-efficient processing and visualization.

### Group E — Query-informed content optimization

| Order | Issue | Scope |
|---:|---|---|
| 9 | [#160](https://github.com/sajaddp/sonjoo-seo-audit/issues/160) | Review page titles against high-visibility Search Console queries. |
| 10 | [#159](https://github.com/sajaddp/sonjoo-seo-audit/issues/159) | Identify potential content gaps for queries already generating page impressions. |
| 11 | [#161](https://github.com/sajaddp/sonjoo-seo-audit/issues/161) | Suggest relevant internal linking opportunities using Search Console queries. |

**Shared implementation considerations**

- Query and page content relationships.
- Titles, headings, visible text, and relevant excerpts.
- Existing internal link relationships.
- Multilingual content processing.
- Evidence supporting each recommendation.
- Reuse of semantic analysis capabilities where appropriate.

### Group F — Multilingual writing diagnostics

| Order | Issue | Scope |
|---:|---|---|
| 12 | [#82](https://github.com/sajaddp/sonjoo-seo-audit/issues/82) | Provide multilingual spelling and grammar diagnostics. |

**Implementation considerations**

- Existing language detection and content extraction.
- Language-specific analysis and custom terminology.
- Source text and affected URL evidence.
- Unsupported languages, mixed-language content, and uncertain suggestions.

### Expected outcome

Users can connect technical audit findings with actual search performance, identify competing pages, discover ranking and CTR opportunities, investigate content gaps, improve internal linking, and evaluate content quality across supported languages.

---

## Phase 4 — External Integrations and Automation

### User problem

SEO professionals often need to combine technical crawl findings with real-user performance, analytics, backlinks, search rankings, and other external observations.

Manually collecting and reconciling these datasets increases investigation time and makes recurring reporting difficult.

### Objective

Expand Sonjoo's optional integrations and automation capabilities while maintaining reliable and independent core auditing functionality.

### Group A — Performance data integrations

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#73](https://github.com/sajaddp/sonjoo-seo-audit/issues/73) | Integrate Chrome UX Report for real-user Core Web Vitals measurements. |
| 2 | [#74](https://github.com/sajaddp/sonjoo-seo-audit/issues/74) | Integrate Google PageSpeed Insights for on-demand and controlled bulk measurements. |

**Shared implementation considerations**

- External performance data retrieval and caching.
- URL and origin matching.
- Device selection and measurement freshness.
- Provider quotas and partial results.
- Clear separation of field data, remote laboratory measurements, and local browser measurements.

### Group B — Analytics, authority and ranking data

| Order | Issue | Scope |
|---:|---|---|
| 3 | [#75](https://github.com/sajaddp/sonjoo-seo-audit/issues/75) | Integrate Google Analytics 4 with crawled landing pages. |
| 4 | [#76](https://github.com/sajaddp/sonjoo-seo-audit/issues/76) | Support optional external backlink and link metrics. |
| 5 | [#189](https://github.com/sajaddp/sonjoo-seo-audit/issues/189) | Track keyword rankings over time by location and device. |

**Shared implementation considerations**

- User-authorized data access.
- External observations and historical data.
- URL, domain, and landing-page matching.
- Provider identity, measurement scope, and freshness.
- Missing, incomplete, and unavailable data.
- Integration with relevant investigation and reporting workflows.

### Group C — Automated reporting

| Order | Issue | Scope |
|---:|---|---|
| 6 | [#80](https://github.com/sajaddp/sonjoo-seo-audit/issues/80) | Support scheduled refreshes of Looker Studio crawl reports. |

**Implementation considerations**

- Existing audit scheduling and export capabilities.
- Reusable reporting schemas and data delivery.
- Authorization and destination management.
- Refresh status, delivery history, and failure handling.

### Group D — AI-assisted content processing

| Order | Issue | Scope |
|---:|---|---|
| 7 | [#84](https://github.com/sajaddp/sonjoo-seo-audit/issues/84) | Support optional user-defined prompts on selected page content using local and authorized external AI providers. |

**Implementation considerations**

- Model and provider configuration.
- Selection of page content and extracted values.
- Request, token, and cost management.
- Input and output provenance.
- Protection of credentials and user data.
- Safe handling of untrusted website content and model responses.

### Cross-group implementation considerations

Review common integration requirements across this phase before introducing new provider-specific infrastructure.

Reuse authentication, credential handling, request management, caching, scheduling, and error reporting where appropriate.

Keep provider-specific behavior explicit and ensure unavailable external services do not prevent core website audits from completing.

### Expected outcome

Users can enrich audit findings with real-user performance, analytics, backlink metrics, and keyword rankings, automate recurring reporting, and apply custom AI-assisted analysis to selected content.

---

## Phase 5 — Performance, Scalability and Product Maturity

### User problem

Large websites, multilingual teams, different browser environments, and professional deployment workflows place additional demands on performance, compatibility, resource consumption, and software distribution.

Users also need reproducible evidence of Sonjoo's capabilities at scale.

### Objective

Improve Sonjoo's efficiency, scalability, international usability, browser compatibility, and release distribution while preserving audit accuracy and reliability.

### Group A — Dashboard internationalization

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#182](https://github.com/sajaddp/sonjoo-seo-audit/issues/182) | Allow users to select the Sonjoo dashboard language and support right-to-left interfaces. |

**Implementation considerations**

- Dashboard navigation, settings, messages, and finding explanations.
- Persistent language preferences.
- Bidirectional text, URLs, source code, and original website evidence.
- Consistent behavior across supported languages and interface layouts.

### Group B — Cross-browser rendering

| Order | Issue | Scope |
|---:|---|---|
| 2 | [#81](https://github.com/sajaddp/sonjoo-seo-audit/issues/81) | Evaluate and support optional Firefox and WebKit rendering for cross-engine diagnostics. |

**Implementation considerations**

- Existing browser capture and reporting interfaces.
- Browser-specific capabilities and measurement availability.
- Engine and version identification.
- Network isolation, process lifecycle, and resource management.
- Reproducible cross-platform validation.

### Group C — Resource efficiency, throughput and large-scale validation

| Order | Issue | Scope |
|---:|---|---|
| 3 | [#191](https://github.com/sajaddp/sonjoo-seo-audit/issues/191) | Investigate and reduce redundant data in full JSON audit exports. |
| 4 | [#152](https://github.com/sajaddp/sonjoo-seo-audit/issues/152) | Improve audit throughput through hardware-aware processing and pipeline optimization. |
| 5 | [#149](https://github.com/sajaddp/sonjoo-seo-audit/issues/149) | Publish a reproducible end-to-end benchmark covering at least one million pages. |

**Shared implementation considerations**

- Reproducible performance baselines.
- CPU, memory, disk, network, and browser utilization.
- Processing bottlenecks and resource contention.
- Data duplication, serialization, and report generation.
- Adaptive scheduling and bounded-memory guarantees.
- Audit completeness, evidence preservation, and scoring consistency.
- Performance validation across small, medium, and large workloads.
- Independent verification of published benchmark results.

Establish comparable measurements before implementing optimizations.

Evaluate improvements against representative workloads and retain sufficient evidence to distinguish genuine performance gains from reduced audit coverage or measurement changes.

Publish large-scale benchmark results according to the complete acceptance criteria of issue #149.

### Group D — Trusted software distribution

| Order | Issue | Scope |
|---:|---|---|
| 6 | [#187](https://github.com/sajaddp/sonjoo-seo-audit/issues/187) | Provide digitally signed Windows installers for x64 and ARM64. |
| 7 | [#188](https://github.com/sajaddp/sonjoo-seo-audit/issues/188) | Distribute signed and notarized macOS builds for Apple silicon and Intel. |

**Shared implementation considerations**

- Existing release packaging and verification workflows.
- Platform-specific signing and publisher verification.
- Secure handling of signing credentials.
- Verification of final distribution packages.
- Installation and verification documentation.

### Expected outcome

Users can operate Sonjoo in their preferred interface language, investigate browser-specific behavior, audit large websites more efficiently, evaluate independently verifiable performance measurements, and install trusted distribution packages.

---

## Phase completion requirements

A phase is complete when all of the following conditions are satisfied.

- [ ] Every assigned issue has been implemented in full.
- [ ] All issue-specific requirements and acceptance criteria have been satisfied and verified.
- [ ] Shared functionality has been reviewed for unnecessary duplication and inconsistent behavior.
- [ ] Relevant unit, integration, end-to-end, and regression tests have passed.
- [ ] Relevant formatting, linting, type checking, and build checks have passed.
- [ ] Existing audit accuracy, evidence quality, and measurement coverage have been preserved.
- [ ] Performance and resource usage have been evaluated against relevant baselines.
- [ ] Backward compatibility has been verified where applicable.
- [ ] Relevant dashboard, CLI, HTTP API, MCP, and export behavior has been verified.
- [ ] Security and privacy implications have been reviewed where applicable.
- [ ] Affected documentation, examples, and user guidance have been updated.
- [ ] An independent review of the completed phase has been performed.
- [ ] All confirmed blocking findings have been resolved and verified.
- [ ] All associated pull requests have been merged into `main`.
- [ ] GitHub issue statuses, project tracking, and roadmap counts reflect the completed work.

## Roadmap maintenance

- Remove completed issues from this roadmap after their implementation has been merged and verified.
- Update execution group, phase, and overall issue counts whenever the roadmap changes.
- Remove empty execution groups and completed phases without renumbering the remaining phases.
- Preserve the original order of remaining issues unless an approved roadmap revision changes their priority.
- Assign newly approved issues to the most appropriate phase and execution group according to user impact, dependencies, and shared implementation opportunities.
- Keep every issue assigned to exactly one execution group.
- Keep unresolved requirements visible and trackable.
- Maintain consistency between this roadmap, GitHub issues, and the GitHub Project.