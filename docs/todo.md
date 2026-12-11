# Sonjoo roadmap

Use the [Sonjoo SEO Audit Roadmap](https://github.com/users/sajaddp/projects/4) to
track work. The [repository issues](https://github.com/sajaddp/sonjoo-seo-audit/issues) describe scope,
prerequisites, and acceptance requirements. Keep proposed implementation order
and branch groupings in the [recommended implementation plan](#recommended-implementation-plan).

## How to read priorities

Read the priority and position in the issue description together. For example,
`Website Audit · P1 · 1` is the first P1 item in Website Audit. Within a
workstream, start with the first available item in the highest priority tier
whose prerequisites are satisfied.

| Priority | What it covers |
| --- | --- |
| P1 | Core audit work or the foundation of the selected workstream |
| P2 | Diagnostics, reporting, recurring workflows, and platform support |
| P3 | Optional evidence integrations after local URL evidence matching is stable |
| P4 | Optional delivery features and specialist extensions |

Website Audit and Log File Analyser each have their own queue. A P1 item in
Log File Analyser sets the order for that workstream. When continuing Website
Audit, use the Website Audit queue below. Shared platform work has a separate
queue for platform and distribution needs.

Priority sets the order of work. The board status records progress through
Backlog, Ready, In progress, In review, and Done.

## Recommended implementation plan

Each row links to the issues that define the work. When several issues can
share one branch, the recommendation names that branch.

### Website Audit

Start with [#41](https://github.com/sajaddp/sonjoo-seo-audit/issues/41). The table shows the P1 order.

| Order | Recommendation | Issues |
| --- | --- | --- |
| 1 | Group findings in the repair queue when the evidence supports a shared cause. | [#41](https://github.com/sajaddp/sonjoo-seo-audit/issues/41) |
| 2 | Apply the existing 10,000-page ceiling consistently across crawl and audit interfaces. | [#42](https://github.com/sajaddp/sonjoo-seo-audit/issues/42) |
| 3 | Extend core custom extraction, including a direct URL preview and bounded output. | [#43](https://github.com/sajaddp/sonjoo-seo-audit/issues/43) |
| 4 | Compare original and rendered frame content when both observations can be matched. | [#44](https://github.com/sajaddp/sonjoo-seo-audit/issues/44) |
| 5 | Expose shared audit settings and profile validation through MCP. | [#45](https://github.com/sajaddp/sonjoo-seo-audit/issues/45) |
| 6 | Make crawl failures and incomplete coverage diagnosable through MCP and the Dashboard. | [#46](https://github.com/sajaddp/sonjoo-seo-audit/issues/46) |
| 7–8 | Validate machine-readable references and URL variants, then preserve cross-source findings and full redirect chains. Both issues can share `feat/evidence-validation`. | [#47](https://github.com/sajaddp/sonjoo-seo-audit/issues/47), [#48](https://github.com/sajaddp/sonjoo-seo-audit/issues/48) |
| 9 | Import local URL evidence into saved crawl inventories with source provenance and explicit match results. | [#49](https://github.com/sajaddp/sonjoo-seo-audit/issues/49) |

#### Follow-on work

| Priority | Recommendation | Issues |
| --- | --- | --- |
| P2 | Finish core extraction before adding isolated JavaScript extraction and bounded browser interactions. | [#43](https://github.com/sajaddp/sonjoo-seo-audit/issues/43), [#52](https://github.com/sajaddp/sonjoo-seo-audit/issues/52) |
| P3 | Stabilise local URL matching before adding Search Console. Reuse that connection for URL Inspection. | [#49](https://github.com/sajaddp/sonjoo-seo-audit/issues/49), [#71](https://github.com/sajaddp/sonjoo-seo-audit/issues/71), [#72](https://github.com/sajaddp/sonjoo-seo-audit/issues/72) |
| P4 | Complete saved-audit comparisons and local alerts before adding email or webhook delivery. | [#53](https://github.com/sajaddp/sonjoo-seo-audit/issues/53), [#78](https://github.com/sajaddp/sonjoo-seo-audit/issues/78), [#85](https://github.com/sajaddp/sonjoo-seo-audit/issues/85) |

Keep website audits accurate, local-first, lightweight, secure, and easy to
maintain. Prefer evidence-backed recommendations, clear verification steps, and
sensible defaults. Present advanced options as users need them and support both
human and agent workflows. Reuse the shared Rust pipeline, SQLite, existing profiles,
and report interfaces. For scoring, repair priorities, or coverage changes,
use the [audit and validation methodology](METHODOLOGY.md),
[audit-health scoring](SCORING.md), and
[rule evidence matrix](SCORING_RULE_EVIDENCE.md).
The [feature guide](https://sajaddehshiri.ir/sonjoo-seo-audit/features/) describes
currently supported capabilities. Backlog priorities express relative value
and dependencies without committing to a release date.

Keep external evidence integrations opt-in, read-only by default, and
independent of core audits. Require explicit property and destination
selection, use least-privilege authorization, store credentials securely
and locally, and support revocation. Bound requests, label cache freshness,
and handle quotas and provider failures without delaying or changing the
core audit result. Keep secrets out of logs and exports and require consent
before sending audit data. External AI answer evaluation and citation tracking
belong to a separately scoped product.

### Log File Analyser

| Priority and order | Recommendation | Issues |
| --- | --- | --- |
| P1 · 1 | Build bounded log ingestion and storage before adding log analysis views. | [#86](https://github.com/sajaddp/sonjoo-seo-audit/issues/86) |
| P1 · 2 | Add crawler verification to the stored events and keep unverified activity visible. | [#87](https://github.com/sajaddp/sonjoo-seo-audit/issues/87) |
| P2 · 1–2 | Build the overview and response-code reports on the same event aggregates. Both issues can share `feat/log-analysis-overview`. | [#88](https://github.com/sajaddp/sonjoo-seo-audit/issues/88), [#89](https://github.com/sajaddp/sonjoo-seo-audit/issues/89) |
| P2 · 3 | Use recorded requests to surface possible crawl-budget issues. | [#90](https://github.com/sajaddp/sonjoo-seo-audit/issues/90) |
| P2 · 4 | Report response size and request duration where recorded. | [#91](https://github.com/sajaddp/sonjoo-seo-audit/issues/91) |
| P2 · 5 | Join log events to saved crawl inventories after local URL evidence matching is available. | [#49](https://github.com/sajaddp/sonjoo-seo-audit/issues/49), [#92](https://github.com/sajaddp/sonjoo-seo-audit/issues/92) |
| P2 · 6 | Expose the analysis through the dedicated workspace, interfaces, and exports. Verify the results against independent fixtures. | [#93](https://github.com/sajaddp/sonjoo-seo-audit/issues/93) |

Build this as a separate local-first module with its own Dashboard entry,
import workflow, saved projects, results, exports, CLI commands, HTTP API
routes, and MCP tools. Support offline analysis without requiring a website
audit. Reuse shared storage, resource controls, and safe URL matching where
appropriate. Keep log data and analysis separate from saved crawl results.
Let users explicitly join log evidence to saved audit inventories and keep
that evidence outside built-in SEO, AEO/GEO, and audit-health scores.

### Shared platform

Keep these P2 package changes in separate pull requests so each can be verified
on its target platform.

| Order | Recommendation | Issues |
| --- | --- | --- |
| 1 | Build the Windows ARM64 MSI and verify it on native Windows ARM64. | [#94](https://github.com/sajaddp/sonjoo-seo-audit/issues/94) |
| 2 | Build the Linux ARM64 packages and verify them on supported native distributions. | [#95](https://github.com/sajaddp/sonjoo-seo-audit/issues/95) |

## Release and distribution verification

- [ ] Verify the published Windows x64 MSI checksum, installation, launch
  and removal on Windows 11. Reuse existing native installer evidence.
  Release CI exercises Windows Server 2022.
- [ ] Verify that the Sonjoo audit skill runs an audit in a signed-in
  **Claude Code** session.
- [ ] Verify that the Sonjoo audit skill runs an audit in a live
  **Google Antigravity** workspace with an eligible account.

[Release verification instructions](RELEASING.md)
