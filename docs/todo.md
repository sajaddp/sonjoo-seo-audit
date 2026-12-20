# Sonjoo SEO Audit Roadmap

Sonjoo's development roadmap follows a **user pain point first** approach. Development priorities reflect the problems users encounter when auditing websites, interpreting findings, analyzing crawler behavior, and managing SEO projects.

## Roadmap overview

| Phase | Focus | Issues |
|---:|---|---:|
| 5 | Advanced Capabilities and Product Differentiation | 6 |
| | **Total** | **6** |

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
