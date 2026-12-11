# Sonjoo roadmap

Use the [Sonjoo SEO Audit Roadmap](https://github.com/users/sajaddp/projects/4) to
track work. The [repository issues](https://github.com/sajaddp/sonjoo-seo-audit/issues) describe scope,
prerequisites, and acceptance requirements.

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

## Website Audit

**Start with #41, evidence-backed shared-cause repair grouping.**

Work through P1 in the order below.

| Order | Issue |
| --- | --- |
| 1 | [Evidence-backed shared-cause repair grouping (#41)](https://github.com/sajaddp/sonjoo-seo-audit/issues/41) |
| 2 | [Unified crawl and audit page limits (#42)](https://github.com/sajaddp/sonjoo-seo-audit/issues/42) |
| 3 | [Advanced Custom Extraction (#43)](https://github.com/sajaddp/sonjoo-seo-audit/issues/43) |
| 4 | [Comparable frame provenance (#44)](https://github.com/sajaddp/sonjoo-seo-audit/issues/44) |
| 5 | [Complete agent-driven audit configuration through MCP (#45)](https://github.com/sajaddp/sonjoo-seo-audit/issues/45) |
| 6 | [Agent-accessible crawl diagnostics (#46)](https://github.com/sajaddp/sonjoo-seo-audit/issues/46) |
| 7 | [Machine-readable references and URL-variant validation (#47)](https://github.com/sajaddp/sonjoo-seo-audit/issues/47) |
| 8 | [Cross-source consistency and complete redirect evidence (#48)](https://github.com/sajaddp/sonjoo-seo-audit/issues/48) |
| 9 | [Local URL evidence import (#49)](https://github.com/sajaddp/sonjoo-seo-audit/issues/49) |

[#47](https://github.com/sajaddp/sonjoo-seo-audit/issues/47) and [#48](https://github.com/sajaddp/sonjoo-seo-audit/issues/48) can share the
`feat/evidence-validation` branch.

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

## Log File Analyser

1. [Server access-log ingestion and event capacity (#86)](https://github.com/sajaddp/sonjoo-seo-audit/issues/86)
2. [Automatic crawler verification and IP activity (#87)](https://github.com/sajaddp/sonjoo-seo-audit/issues/87)

Build this as a separate local-first module with its own Dashboard entry,
import workflow, saved projects, results, exports, CLI commands, HTTP API
routes, and MCP tools. Support offline analysis without requiring a website
audit. Reuse shared storage, resource controls, and safe URL matching where
appropriate. Keep log data and analysis separate from saved crawl results.
Let users explicitly join log evidence to saved audit inventories and keep
that evidence outside built-in SEO, AEO/GEO, and audit-health scores.

## Shared platform

Both package tasks are P2, in this order.

1. [Windows ARM64 release packages (#94)](https://github.com/sajaddp/sonjoo-seo-audit/issues/94)
2. [Linux ARM64 release packages (#95)](https://githubcom/sajaddp/sonjoo-seo-audit/issues/95).

## Release and distribution verification

- [ ] Verify the published Windows x64 MSI checksum, installation, launch
  and removal on Windows 11. Reuse existing native installer evidence.
  Release CI exercises Windows Server 2022.
- [ ] Verify that the Sonjoo audit skill runs an audit in a signed-in
  **Claude Code** session.
- [ ] Verify that the Sonjoo audit skill runs an audit in a live
  **Google Antigravity** workspace with an eligible account.

[Release verification instructions](RELEASING.md)
