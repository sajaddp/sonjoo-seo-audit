# Sonjoo SEO Audit Roadmap

Sonjoo's development roadmap follows a **user pain point first** approach. Development priorities reflect the problems users encounter when auditing websites, interpreting findings, analyzing crawler behavior, and managing SEO projects.

## Roadmap overview

| Phase | Focus | Issues |
|---:|---|---:|
| 1 | Audit Accuracy, Trust and Actionability | 7 |
| 2 | Audit Coverage and Ease of Use | 6 |
| 3 | Log File Analyser Accuracy and Scalability | 9 |
| 4 | Professional Workflows and Software Reliability | 5 |
| 5 | Advanced Capabilities and Product Differentiation | 6 |
| | **Total** | **33** |

## Development principles

- Follow the phases and issue order defined in this roadmap.
- Each issue belongs to exactly one phase.
- Complete the entire scope and all acceptance criteria of each issue within its assigned phase.
- Never split an issue across phases or defer part of its requirements to another phase.
- A phase may contain multiple branches and pull requests.
- Keep implementation changes focused, independently reviewable, and verifiable.
- Preserve audit accuracy, evidence quality, security, performance, and backward compatibility.
- Verify each implementation against its acceptance criteria before merging.
- Complete and independently verify all issues in a phase before proceeding to the next phase.
- Remove completed issues from this roadmap and update the counts without renumbering the remaining phases.

The [GitHub Project](https://github.com/users/sajaddp/projects/4) tracks development progress. Individual [GitHub issues](https://github.com/sajaddp/sonjoo-seo-audit/issues) define implementation scope, technical requirements, prerequisites, and acceptance criteria.

## Phase 1 — Audit Accuracy, Trust and Actionability

**User problem**

Users need to understand whether audit results are trustworthy, which problems deserve immediate attention, and how to communicate findings to clients and teammates.

**Objective**

Improve diagnostic accuracy, scoring transparency, repair prioritization, and report accessibility.

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#113](https://github.com/sajaddp/sonjoo-seo-audit/issues/113) | Explain score reliability and audit coverage when Chromium is unavailable. |
| 2 | [#134](https://github.com/sajaddp/sonjoo-seo-audit/issues/134) | Prevent contradictory findings for redirecting canonical URLs. |
| 3 | [#133](https://github.com/sajaddp/sonjoo-seo-audit/issues/133) | Prevent incorrect descriptive keyword findings for root URLs. |
| 4 | [#111](https://github.com/sajaddp/sonjoo-seo-audit/issues/111) | Surface actionable zero-weight findings in the repair queue with a clear verification state. |
| 5 | [#114](https://github.com/sajaddp/sonjoo-seo-audit/issues/114) | Prioritize verified SEO impact in the default repair queue. |
| 6 | [#110](https://github.com/sajaddp/sonjoo-seo-audit/issues/110) | Make numeric score thresholds opt-in for CLI audits and analysis. |
| 7 | [#79](https://github.com/sajaddp/sonjoo-seo-audit/issues/79) | Improve CSV, Excel, and local HTTP API interoperability. |

**Expected outcome**

Users can interpret audit results with greater confidence, identify the most important repairs, and share findings through practical reporting workflows.

## Phase 2 — Audit Coverage and Ease of Use

**User problem**

Users encounter inaccurate findings on multilingual websites, installation friction when working with AI agents, and unnecessary limitations when auditing large websites through MCP.

**Objective**

Expand language-aware auditing capabilities and simplify the installation, maintenance, and operation of Sonjoo across supported AI agent environments.

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#112](https://github.com/sajaddp/sonjoo-seo-audit/issues/112) | Detect high-confidence mismatches between declared HTML language and visible content. |
| 2 | [#115](https://github.com/sajaddp/sonjoo-seo-audit/issues/115) | Extend Persian content analysis across word counts, readability, keyword repetition, and URL stop words. |
| 3 | [#106](https://github.com/sajaddp/sonjoo-seo-audit/issues/106) | Improve privacy policy and terms of service link detection across seven languages. |
| 4 | [#105](https://github.com/sajaddp/sonjoo-seo-audit/issues/105) | Remove the fixed 1,000-page limit from MCP audits. |
| 5 | [#104](https://github.com/sajaddp/sonjoo-seo-audit/issues/104) | Support agent skill installation and updates through the Sonjoo CLI. |
| 6 | [#108](https://github.com/sajaddp/sonjoo-seo-audit/issues/108) | Check CLI and agent skill compatibility through `sonjoo self doctor`. |

**Expected outcome**

Users can audit multilingual websites more accurately, maintain compatible agent skills, and perform large-scale audits through MCP without an arbitrary page ceiling.

## Phase 3 — Log File Analyser Accuracy and Scalability

**User problem**

SEO professionals need reliable evidence of crawler activity, accurate request counts, support for diverse server environments, and the ability to analyze large datasets without extensive manual preparation.

**Objective**

Improve the accuracy, scalability, compatibility, and reliability of the Log File Analyser.

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#118](https://github.com/sajaddp/sonjoo-seo-audit/issues/118) | Apply crawler verification filters to URL coverage and period comparisons. |
| 2 | [#120](https://github.com/sajaddp/sonjoo-seo-audit/issues/120) | Detect overlapping log rotations and prevent accidental double counting. |
| 3 | [#121](https://github.com/sajaddp/sonjoo-seo-audit/issues/121) | Identify inconsistent HTTP responses and summarize the latest crawl per URL. |
| 4 | [#119](https://github.com/sajaddp/sonjoo-seo-audit/issues/119) | Stream large URL inventories and CSV datasets into log coverage analysis. |
| 5 | [#122](https://github.com/sajaddp/sonjoo-seo-audit/issues/122) | Support IIS/W3C, Amazon ELB, HAProxy, JSON, CSV, and TSV access logs. |
| 6 | [#123](https://github.com/sajaddp/sonjoo-seo-audit/issues/123) | Import log folders and ZIP archives with field mapping previews. |
| 7 | [#125](https://github.com/sajaddp/sonjoo-seo-audit/issues/125) | Configure crawler identities, discover unknown agents, and filter by multiple bots. |
| 8 | [#124](https://github.com/sajaddp/sonjoo-seo-audit/issues/124) | Filter imports by crawler and URL and normalize selected query parameters. |
| 9 | [#126](https://github.com/sajaddp/sonjoo-seo-audit/issues/126) | Extend crawler verification through provider feeds, DNS, ASN, and local IP ranges. |

**Expected outcome**

Users can investigate crawler behavior across large and diverse log datasets while maintaining trustworthy counts, traceable evidence, and explicit verification states.

## Phase 4 — Professional Workflows and Software Reliability

**User problem**

Professional SEO projects require efficient investigation, flexible reporting, reliable data management, and consistent behavior as the software evolves.

**Objective**

Connect website auditing and log analysis workflows, improve data exploration and project management, and strengthen the maintainability of the underlying software.

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#128](https://github.com/sajaddp/sonjoo-seo-audit/issues/128) | Import XML sitemaps and Excel inventories and start website audits from log results. |
| 2 | [#129](https://github.com/sajaddp/sonjoo-seo-audit/issues/129) | Search complete log reports and filter by local time and IP country. |
| 3 | [#130](https://github.com/sajaddp/sonjoo-seo-audit/issues/130) | Compare time series across multiple URLs and customize the log overview. |
| 4 | [#132](https://github.com/sajaddp/sonjoo-seo-audit/issues/132) | Back up, transfer, and restore local log projects through the dashboard. |
| 5 | [#137](https://github.com/sajaddp/sonjoo-seo-audit/issues/137) | Improve maintainability by splitting large Rust modules and introducing typed structures for shared JSON data. |

**Expected outcome**

Users can investigate complex SEO problems more efficiently, manage and transfer projects safely, and benefit from more consistent behavior across future releases.

## Phase 5 — Advanced Capabilities and Product Differentiation

**User problem**

Advanced users need deeper AI-related insights, customizable content analysis, flexible reporting destinations, and broader browser compatibility.

**Objective**

Extend Sonjoo with advanced, optional capabilities while preserving the independence and reliability of its core auditing engine.

| Order | Issue | Scope |
|---:|---|---|
| 1 | [#127](https://github.com/sajaddp/sonjoo-seo-audit/issues/127) | Measure AI referral traffic alongside crawler requests by provider. |
| 2 | [#139](https://github.com/sajaddp/sonjoo-seo-audit/issues/139) | Add dedicated IETF AI Preferences (AIPREF) policy auditing. |
| 3 | [#131](https://github.com/sajaddp/sonjoo-seo-audit/issues/131) | Export complete filtered log reports to CSV, Excel, and optionally Google Sheets. |
| 4 | [#82](https://github.com/sajaddp/sonjoo-seo-audit/issues/82) | Provide multilingual spelling and grammar diagnostics. |
| 5 | [#84](https://github.com/sajaddp/sonjoo-seo-audit/issues/84) | Support optional per-page AI prompts using local models and authorized external providers. |
| 6 | [#81](https://github.com/sajaddp/sonjoo-seo-audit/issues/81) | Support optional Firefox and WebKit rendering. |

**Expected outcome**

Users can perform specialized audits, investigate AI-related traffic, customize content analysis, and evaluate browser-specific behavior through optional capabilities.

## Phase completion requirements

A phase is complete when all of the following conditions are satisfied.

- [ ] Every assigned issue has been implemented in full.
- [ ] All issue-specific acceptance criteria have been satisfied and verified.
- [ ] Relevant automated tests and regression checks have passed.
- [ ] Relevant formatting, linting, and build checks have passed.
- [ ] Affected documentation and examples have been updated.
- [ ] Performance, resource usage, and compatibility have been validated where applicable.
- [ ] An independent review has been completed and all confirmed blocking findings have been resolved.
- [ ] All associated pull requests have been merged into `main`.
- [ ] GitHub issue statuses, project tracking, and roadmap counts have been updated.
