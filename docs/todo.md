# Sonjoo roadmap

Use the [Sonjoo SEO Audit Roadmap](https://github.com/users/sajaddp/projects/4) to
track work. The [repository issues](https://github.com/sajaddp/sonjoo-seo-audit/issues) describe scope,
prerequisites, and acceptance requirements. Keep proposed branch groupings
and sequencing in the [recommended implementation plan](#recommended-implementation-plan).

## Recommended implementation plan

Log File Analyser is a separate module within Sonjoo. The large-audit
architecture remains a separate effort with its own acceptance criteria.

| Workstream | Open work items |
| --- | ---: |
| Large-audit architecture | 1 |
| Website Audit | 45 |
| Log File Analyser | 8 |
| Shared platform | 2 |
| Release verification | 3 checklist items |

Work through the phases in order, starting with Phase 0. Within each phase,
follow the branch rows from top to bottom after checking their prerequisites.
Issue numbers identify work items. The priority column records their priority
in the backlog. Board statuses record progress through Backlog, Ready,
In progress, In review, and Done.


### Phase 0 — Large-audit architecture

| # | Proposed branch | Work that fits in one branch | Priority | Issues |
| ---: | --- | --- | --- | --- |
| 0 | `perf/large-audit-foundation` | Remove the fixed engine page ceiling first. Implement one bounded, durable, disk-backed audit pipeline that conforms to the Sonjoo memory model and preserves audit correctness, evidence, scoring, recovery, and complete reports. | P1 | [#96](https://github.com/sajaddp/sonjoo-seo-audit/issues/96) |

Use explicit page budgets without a fixed engine ceiling. Keep page counts
independent of memory policy. **2 GiB (2,147,483,648 bytes) is the
reference budget** for the architecture and capacity checks. Preserve that
workload on the same production pipeline as larger budgets.

#### Memory policy and remaining work

1. **Validate the reference configuration first.** Independently recheck
   the [seven corrections](PHASE_0_AUDIT.md#implementation-follow-up)
   and the affected workloads. Require acceptance of this configuration before
   lifting the runtime ceiling. Rust currently accepts
   `crawler.memory_budget_bytes` from 512 MiB through 2 GiB. It includes
   a 256 MiB infrastructure allowance in each run and counts it once across
   the shared 2 GiB process budget. Linux sampling keeps 128 MiB of headroom.
2. **Verify the budget parameter.** The [Lean suite](../proofs/README.md)
   checks `reserved ≤ effective ≤ limit` for each representable ledger limit
   covering fixed costs. It also checks the 2 GiB instance and generates
   the production arithmetic. Review the adapter again when the policy changes.
3. **Implement Automatic as the default.** Select a conservative shared
   budget from available memory, OS headroom, container limits and concurrent
   activity. Allow growth above 2 GiB on capable systems without a fixed
   product ceiling. Use a safe fallback when measurements are unavailable.
   Adjust worker count and cache size to memory pressure and CPU capacity.
4. **Add Custom on the Audit page.** Accept a per-audit maximum in GiB,
   starting at 2.5 GiB (2,684,354,560 bytes). Validate the same choice at
   the UI and server boundaries with checked conversion to bytes. This
   minimum applies only to manual Audit input. Automatic, existing explicit
   byte budgets and reduced-budget validation can operate below it.
5. **Revalidate both modes independently.** Check the manual boundary and
   invalid inputs, pressure and recovery, simultaneous audits and readers,
   and operation above 2 GiB. Compare evidence, scores and complete saved
   and streamed output on identical observations. Repeat the reference
   checks and independent review before final acceptance.

Treat a user maximum as an upper bound. Available resources can lower the
admission target. Charge both the run and shared process ledger before
growing a reservation. Report a lower target as effective only when live
reservations fit. Apply backpressure and spill to disk under pressure.
Preserve durable work and return a recoverable resource error if progress
is unsafe. Never trade evidence, rules or rendering for lower memory use.

#### Production pipeline

Apply the same memory boundary to every rendering engine. Count Sonjoo and
its helpers, including protocol buffers, queued messages, captured documents,
parser allocations and retained evidence. External browser processes and
their children are outside the budget. Preserve default JavaScript rendering.
The [browser communication review](CRAWL_BENCHMARK.md#browser-communication)
covers admission before decoding, evidence lifetimes, cancellation, failure
and measurement of the Sonjoo process. Run the
[practical checks](CRAWL_BENCHMARK.md#phase-0-practical-checks) with independent
rule expectations, recovery after interruption and complete report comparison.

The crawl journal persists pending retry counts, priority and cooldowns across
restarts. An indexed, private SQLite database stages URL depths, ordered
discovery sources, measurement status, page records and pending URLs. Journal
export writes these sections incrementally. Snapshot analysis indexes them
as it reads. The capture spool looks up page metadata by ordinal and shares
the configured transport across a run. Saved crawls in live audits sync
capture frames before committing references, observations and discoveries
together. A [fresh process](CRAWL_BENCHMARK.md#saved-audit-recovery)
can rebuild the same spool from committed frames. The report transaction
records a unique receipt before the checkpoint is removed.

The HTTP and TLS memo stores completed observations on disk. In-flight callers
share a pending request. Response bodies use compressed temporary storage.
Each memo targets 64, 256 or 1,024 SQLite pages of 4 KiB according to configured
budget and sampled headroom. These targets are advisory. They use part of the
fixed allowance and are outside the Lean theorem. Provision temporary disk
space for captures, indexes and response data in addition to saved reports.
Robots policies are indexed by origin. Charge the active matchers and
their readers. Resolve anchors individually and stage eligible links in
document order. JSON-LD consumers borrow typed nodes and reserve space
for repeated evidence.

The page inventory uses SQLite ordinals and separate indexes for exact,
normalized, resource and document identities. Global rules retrieve peer
metadata on demand and read bodies from the capture spool. Comparison groups,
structured data, title suffixes and length distributions use temporary tables.
Near-duplicate evaluation stores exact shingle cohorts, signatures, 32 bands
of four values, distinct candidate pairs and memberships on disk. The rule
keeps the occurrence count and first 20 matches in similarity and UTF-16 URL
order. Equality, candidate budgets and the exact Jaccard check still apply.

Sitemap ingestion stages validated occurrences, including repeated locations
and document provenance. Checkpoints commit metadata, occurrences and
discovery history together. The crawler keeps the configured discovery and
protocol protections and reports unread or truncated coverage. An imported
URL list alone supplies no evidence of the declaring document.

Link Score stages identities, redirects, canonical relationships and ordered
edges on disk. Rank vectors, contributions and degrees use temporary files.
One destination tile holds at most 1,048,576 doubles (8 MiB). Contributions
retain source order and multiplicity. SQLite also stores incoming links,
click distances, isolation and hreflang indexes. The Explorer graph reads
recorded nodes and edges incrementally and retrieves a bounded neighborhood.
Complete spooled reports stream rows, links, details and scores. Compressed
saved reports also index URL and edge records in the audit transaction.

Scoring reduces each page's observations immediately. For site-wide votes,
SQLite retains the minimum measured value and the unresolved flag per origin
and rule. Finalization folds one origin at a time. Report summaries use
indexed page identities and per-rule severity flags, preserving the counts
of distinct affected pages. External checks keep targets, referring pages
and the priority queue on disk.

Use `collect_spooled_audit` and `load_spooled` for ordinal page access,
`visit_records` for records, `visit_covered_pages` for coverage and
`visit_sitemap` for validated occurrences. The CLI uses `audit_for_store` for
all live formats. Use `write_spooled_audit` for the complete JSON report.
The header alone omits staged arrays. JSON and live HTML read long duplicate
and incoming URL lists from indexes. A saved audit stores each referenced
cohort once in the rule index and serializes every observation in its full
archive. Ordered fragments hold large hreflang, canonical, schema and
contact conflicts. The report writer streams CI failure pages and extraction
values. Domain history streams counts and bounded recent samples in a
single database snapshot.
Console, Markdown, LLM and MCP stage message groups, representatives and
distinct URLs in private SQLite tables. Ranking uses severity, priority,
affected pages, rule ID and first occurrence. Filter and count groups before
reading the requested window. Console and Markdown write each group directly.
Saved custom extraction pages use the same ordered list store as live reports.
Dashboard listings, CSV, PDF and XLSX read the same ordered inventory.
A temporary SQLite table orders selected rows by the original keys before
publication. Page lookup can use the indexed source and destination of
each link. The dashboard stages large coverage, score, custom extraction
and URL evidence fields in private files and checks each referenced range
before returning the response. Rule pagination serializes the selected
cohorts from their index. Saved JSON and JSON.GZ downloads use the same
streaming serializer for native text and compressed archives, including
archives whose URL follows the findings. HTML writes technical evidence from
private file ranges. MCP restores deferred fields only for selected groups.
Wrapped and repeated-key legacy reports use a disk normalization pass when
required by HTML, comparison or dashboard readers. Read native UTF-8 and
UTF-16 text incrementally. Never retry a failed export by loading the report.

Fix validation stages targets, document identities, coverage and observations
from both audits in SQLite. An ambiguous observation cannot establish a fix.
Indexed joins check coverage and relationship evidence, count every outcome
and retain the first 100 changes in priority order. The existing explicit URL
scope limit still applies. A linked validation uses the recorded crawl scope
when the affected set exceeds that limit.

HTML admission estimates nodes, attributes, and resolved URL copies before
building a tree. Keep the reservation with the parsed peer, page or probe.
Apply the configured analysis budget while selecting and reading a stored
crawl, including its shared metadata. Archive readers check encoded token
length before handing buffers to the JSON parser. Projected records charge
for strings and structural slots as they are decoded. Sequential scans reuse
a reservation for the largest record so far. The first 64 KiB of a small
reader is part of the infrastructure allowance. Selected evidence and
explicitly owned outputs can still require a whole individual value. Reject
requests that exceed admission with a resource error. Callers retaining an
owned result after return must budget for it separately. The public owned
convenience APIs are outside the streaming contract.

Use the [parser and native memory review](CRAWL_BENCHMARK.md#parser-and-native-memory)
to distinguish SQLite cache targets, QuickJS reservations and observed
working sets. Run the [concurrent pressure test](CRAWL_BENCHMARK.md#concurrent-memory-pressure)
to check process-wide admission, journal recovery, simultaneous saves
and JSON.GZ reads. Require independent peak measurements for acceptance.
The reservation model does not measure allocator capacity, SQLite JSON
operations on legacy rows or OS file cache charges.
Provision disk for the response spool, URL and edge indexes,
candidates and the full report. Complete evidence can be quadratic in the
number of pages when every page cites every peer.

**Architectural acceptance** requires bounded storage and working sets for the
entire production audit, durable recovery, complete streaming JSON.GZ export,
bounded report access, and one implementation across entry points. Require
successful Lean verification, production correspondence, complete correctness
and recovery checks, representative 1,000- and 10,000-page audits, an audit
past 10,000 pages, and independent review. Document any unexecuted check and
any allocation outside the verified scope. The ledger theorem alone cannot
establish peak process or cgroup memory.

**Empirical capacity validation** requires a later reproducible live run of
five million distinct eligible pages. Render every eligible page with the
configured browser, record the engine and version, and verify complete
persistence and export. Independently measure Sonjoo and its helpers in
isolation and require their combined peak to stay within 2 GiB. This validation
is a distinct milestone from architectural acceptance. [Tracking issue #96](https://github.com/sajaddp/sonjoo-seo-audit/issues/96)

### Phase 1 — Accuracy, stability, and core capabilities

| # | Proposed branch | Work that fits in one branch | Priority | Issues |
| ---: | --- | --- | --- | --- |
| 1 | `feat/evidence-validation` | Validate links in `llms.txt` and Schema.org `sameAs`, flag potentially self-serving review markup such as `AggregateRating`, corroborate duplicate URL variants, and preserve conflicting evidence, complete redirect chains, and staging-link observations. | P1 | [#47](https://github.com/sajaddp/sonjoo-seo-audit/issues/47), [#48](https://github.com/sajaddp/sonjoo-seo-audit/issues/48) |
| 2 | `fix/frame-provenance` | Compare original and rendered iframe content when the response evidence can be matched to the frame. | P1 | [#44](https://github.com/sajaddp/sonjoo-seo-audit/issues/44) |
| 3 | `feat/unified-crawl-limits` | Apply one validated, configurable page-budget and default policy across all crawl and audit interfaces without a fixed page ceiling. | P1 | [#42](https://github.com/sajaddp/sonjoo-seo-audit/issues/42) |
| 4 | `feat/crawl-reliability` | Add structured crawl diagnostics, monitor CPU and Sonjoo memory use, and adapt crawl pacing. | P1–P2 | [#46](https://github.com/sajaddp/sonjoo-seo-audit/issues/46), [#54](https://github.com/sajaddp/sonjoo-seo-audit/issues/54), [#51](https://github.com/sajaddp/sonjoo-seo-audit/issues/51) |
| 5 | `feat/repair-workbench` | Group findings with a verified common cause. Add configurable Dashboard priorities once the shared-cause repair workflow is established. | P1–P2 | [#41](https://github.com/sajaddp/sonjoo-seo-audit/issues/41), [#50](https://github.com/sajaddp/sonjoo-seo-audit/issues/50) |
| 6 | `feat/sitemap-workflows` | Add standalone sitemap audits and generate XML and image sitemaps from verified inventory. | P2 | [#62](https://github.com/sajaddp/sonjoo-seo-audit/issues/62), [#61](https://github.com/sajaddp/sonjoo-seo-audit/issues/61) |
| 7 | `feat/rich-result-validation` | Extend Schema.org validation and explain eligibility for supported rich-result features. | P2 | [#66](https://github.com/sajaddp/sonjoo-seo-audit/issues/66) |

### Phase 2 — Completing Website Audit

| # | Proposed branch | Work that fits in one branch | Priority | Issues |
| ---: | --- | --- | --- | --- |
| 8 | `feat/local-evidence` | Import local URL evidence and metrics into saved inventories and provide shared URL matching with provenance. | P1 | [#49](https://github.com/sajaddp/sonjoo-seo-audit/issues/49) |
| 9 | `feat/advanced-extraction` | Support up to 100 CSS, XPath, and regex extractors with URL preview, bounded output, and streaming storage. | P1 | [#43](https://github.com/sajaddp/sonjoo-seo-audit/issues/43) |
| 10 | `feat/extraction-extensions` | Add isolated JavaScript extraction and bounded browser interactions. Evaluate Shadow DOM and iframe extraction after the core work is reliable. | P2 | [#52](https://github.com/sajaddp/sonjoo-seo-audit/issues/52) |
| 11 | `feat/crawl-network-config` | Support configured proxies, scoped headers and cookies, and authorized authenticated crawling. | P2 | [#56](https://github.com/sajaddp/sonjoo-seo-audit/issues/56), [#59](https://github.com/sajaddp/sonjoo-seo-audit/issues/59) |
| 12 | `feat/robots-simulation` | Allow local inspection, editing, and testing of simulated `robots.txt` policies. | P2 | [#60](https://github.com/sajaddp/sonjoo-seo-audit/issues/60) |
| 13 | `feat/mcp-configuration` | Expose full audit configuration and reusable site profiles through MCP using shared validation. | P1 | [#45](https://github.com/sajaddp/sonjoo-seo-audit/issues/45) |
| 14 | `feat/inventory-segments` | Add reusable URL segments, anchor text inventory and aggregation, and optional Dashboard view preferences. | P2–P4 | [#67](https://github.com/sajaddp/sonjoo-seo-audit/issues/67), [#64](https://github.com/sajaddp/sonjoo-seo-audit/issues/64), [#77](https://github.com/sajaddp/sonjoo-seo-audit/issues/77) |
| 15 | `feat/architecture-visualization` | Extend crawl trees and directory views, and add bounded link network views. | P2 | [#68](https://github.com/sajaddp/sonjoo-seo-audit/issues/68) |
| 16 | `feat/ngram-analysis` | Measure phrase frequency in page content, titles, headings, and anchor text. | P2 | [#55](https://github.com/sajaddp/sonjoo-seo-audit/issues/55) |
| 17 | `feat/semantic-content-analysis` | Add optional local embeddings, semantic similarity, topic clustering, and evidence of content relevance. | P2 | [#58](https://github.com/sajaddp/sonjoo-seo-audit/issues/58) |
| 18 | `feat/browser-evidence-capture` | Capture original HTML, rendered DOM, and screenshots. Extend mobile usability checks to selected pages or bounded crawls. | P2 | [#63](https://github.com/sajaddp/sonjoo-seo-audit/issues/63), [#65](https://github.com/sajaddp/sonjoo-seo-audit/issues/65) |
| 19 | `feat/warc-capture` | Stream observed HTTP responses and page resources into an optional WARC archive. | P2 | [#57](https://github.com/sajaddp/sonjoo-seo-audit/issues/57) |
| 20 | `feat/regression-monitoring` | Compare saved audits and authorized staging and production inventories, then surface local regression alerts. | P2 | [#53](https://github.com/sajaddp/sonjoo-seo-audit/issues/53) |
| 21 | `perf/pdf-rendering` | Measure Sonjoo's memory use when preparing, receiving and writing PDF exports. Optimize where justified by evidence. | P2 | [#69](https://github.com/sajaddp/sonjoo-seo-audit/issues/69) |
| 22 | `docs/reproducible-evidence` | Publish sanitized benchmark evidence and the instructions and artifacts needed to reproduce the measurements. | P2 | [#70](https://github.com/sajaddp/sonjoo-seo-audit/issues/70) |

Finish core extraction before extending it with custom JavaScript. Review the
JavaScript execution boundaries independently. Treat browser evidence capture
and WARC as separate changes with their own storage and validation needs.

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

### Phase 3 — Independent Log File Analyser module

| # | Proposed branch | Work that fits in one branch | Priority | Issues |
| ---: | --- | --- | --- | --- |
| 23 | `feat/log-ingestion` | Ingest Apache and Nginx logs, including compressed inputs, using streaming storage, explicit resource budgets, and recovery. | P1 | [#86](https://github.com/sajaddp/sonjoo-seo-audit/issues/86) |
| 24 | `feat/log-crawler-verification` | Verify crawler identity from provider IP ranges or DNS where applicable and report per-bot and per-IP activity. | P1 | [#87](https://github.com/sajaddp/sonjoo-seo-audit/issues/87) |
| 25 | `feat/log-analytics` | Add overview and crawl frequency, HTTP outcomes, crawl-budget diagnostics, and response size and duration analysis. | P2 | [#88](https://github.com/sajaddp/sonjoo-seo-audit/issues/88), [#89](https://github.com/sajaddp/sonjoo-seo-audit/issues/89), [#90](https://github.com/sajaddp/sonjoo-seo-audit/issues/90), [#91](https://github.com/sajaddp/sonjoo-seo-audit/issues/91) |
| 26 | `feat/log-evidence-correlation` | Join logs to audit inventories and external URL data to identify unobserved URLs and potential orphans. | P2 | [#92](https://github.com/sajaddp/sonjoo-seo-audit/issues/92) |
| 27 | `feat/log-analyser-workspace` | Complete the dedicated Dashboard, CLI, HTTP API, MCP, filters, charts, and reports. Verify results against independent fixtures. | P2 | [#93](https://github.com/sajaddp/sonjoo-seo-audit/issues/93) |

Build this as a separate local-first module with its own Dashboard entry,
import workflow, saved projects, results, exports, CLI commands, HTTP API
routes, and MCP tools. Support offline analysis without requiring a website
audit. Reuse shared storage, resource controls, and safe URL matching where
appropriate. Keep log data and analysis separate from saved crawl results.
Let users explicitly join log evidence to saved audit inventories and keep
that evidence outside built-in SEO, AEO/GEO, and audit-health scores.

Each branch should deliver the user-facing and programmatic interfaces for
its own capability. The workspace branch completes the integration and
end-to-end verification.

### Phase 4 — Distribution and platform support

| # | Proposed branch | Work that fits in one branch | Priority | Issues |
| ---: | --- | --- | --- | --- |
| 28 | `feat/windows-arm64` | Build the native Windows ARM64 release and MSI and verify them on native Windows ARM64. | P2 | [#94](https://github.com/sajaddp/sonjoo-seo-audit/issues/94) |
| 29 | `feat/linux-arm64` | Build native Linux ARM64 TAR.GZ and DEB packages and verify them on supported native distributions. | P2 | [#95](https://github.com/sajaddp/sonjoo-seo-audit/issues/95) |

Keep the two ARM64 changes in separate pull requests so each can be verified
on its target platform.

### Phase 5 — Service integrations and optional capabilities

| # | Proposed branch | Work that fits in one branch | Priority | Issues |
| ---: | --- | --- | --- | --- |
| 30 | `feat/search-console` | Add Search Console Search Analytics, then build URL Inspection on that connection. | P3 | [#71](https://github.com/sajaddp/sonjoo-seo-audit/issues/71), [#72](https://github.com/sajaddp/sonjoo-seo-audit/issues/72) |
| 31 | `feat/performance-integrations` | Add Chrome UX Report field measurements and optional PageSpeed Insights lab measurements with clear provenance. | P3 | [#73](https://github.com/sajaddp/sonjoo-seo-audit/issues/73), [#74](https://github.com/sajaddp/sonjoo-seo-audit/issues/74) |
| 32 | `feat/ga4-integration` | Join authorized GA4 organic landing-page evidence to crawled URLs. | P3 | [#75](https://github.com/sajaddp/sonjoo-seo-audit/issues/75) |
| 33 | `feat/external-link-metrics` | Import optional backlinks and link metrics using a provider-neutral interface. | P3 | [#76](https://github.com/sajaddp/sonjoo-seo-audit/issues/76) |
| 34 | `feat/report-notifications` | Add opt-in webhook and email delivery for alerts and scheduled reports. | P4 | [#78](https://github.com/sajaddp/sonjoo-seo-audit/issues/78), [#85](https://github.com/sajaddp/sonjoo-seo-audit/issues/85) |
| 35 | `feat/external-reporting` | Improve CSV, Excel, and local API interoperability and add the scoped Looker Studio reporting workflow. | P4 | [#79](https://github.com/sajaddp/sonjoo-seo-audit/issues/79), [#80](https://github.com/sajaddp/sonjoo-seo-audit/issues/80) |
| 36 | `feat/additional-browser-engines` | Evaluate optional Firefox and WebKit rendering while keeping existing audit contracts. | P4 | [#81](https://github.com/sajaddp/sonjoo-seo-audit/issues/81) |
| 37 | `feat/multilingual-editorial` | Add optional multilingual spelling and grammar diagnostics. | P4 | [#82](https://github.com/sajaddp/sonjoo-seo-audit/issues/82) |
| 38 | `feat/amp-validation` | Add official AMP validation for observed AMP pages. | P4 | [#83](https://github.com/sajaddp/sonjoo-seo-audit/issues/83) |
| 39 | `feat/per-page-ai-prompts` | Support optional per-page prompts using local models or explicitly authorized external services. | P4 | [#84](https://github.com/sajaddp/sonjoo-seo-audit/issues/84) |

Keep external evidence integrations opt-in, read-only by default, and
independent of core audits. Require explicit property and destination
selection, use least-privilege authorization, store credentials securely
and locally, and support revocation. Bound requests, label cache freshness,
and handle quotas and provider failures without delaying or changing the
core audit result. Keep secrets out of logs and exports and require consent
before sending audit data. External AI answer evaluation and citation tracking
belong to a separately scoped product.

Start optional P4 work when there is a concrete user need.

### Key dependencies

| Finish first | Enables |
| --- | --- |
| Independently accepted large-audit architecture ([#96](https://github.com/sajaddp/sonjoo-seo-audit/issues/96)) | Start Phase 1 on the accepted audit pipeline. |
| Shared configurable page-budget policy ([#42](https://github.com/sajaddp/sonjoo-seo-audit/issues/42)) | Reuse the same validation and defaults in MCP configuration ([#45](https://github.com/sajaddp/sonjoo-seo-audit/issues/45)). |
| Core custom extraction ([#43](https://github.com/sajaddp/sonjoo-seo-audit/issues/43)) | Add isolated JavaScript extraction and browser interactions ([#52](https://github.com/sajaddp/sonjoo-seo-audit/issues/52)). |
| Local URL evidence import ([#49](https://github.com/sajaddp/sonjoo-seo-audit/issues/49)) and log ingestion ([#86](https://github.com/sajaddp/sonjoo-seo-audit/issues/86)) | Correlate saved inventories and log events ([#92](https://github.com/sajaddp/sonjoo-seo-audit/issues/92)). |
| Local URL matching ([#49](https://github.com/sajaddp/sonjoo-seo-audit/issues/49)) | Integrate external evidence ([#71](https://github.com/sajaddp/sonjoo-seo-audit/issues/71), [#72](https://github.com/sajaddp/sonjoo-seo-audit/issues/72), [#73](https://github.com/sajaddp/sonjoo-seo-audit/issues/73), [#74](https://github.com/sajaddp/sonjoo-seo-audit/issues/74), [#75](https://github.com/sajaddp/sonjoo-seo-audit/issues/75), [#76](https://github.com/sajaddp/sonjoo-seo-audit/issues/76)). |
| URL segments ([#67](https://github.com/sajaddp/sonjoo-seo-audit/issues/67)) | Filter architecture views by segment where supported ([#68](https://github.com/sajaddp/sonjoo-seo-audit/issues/68)). |
| Browser evidence provenance ([#63](https://github.com/sajaddp/sonjoo-seo-audit/issues/63)) | Reuse the provenance model when implementing WARC capture ([#57](https://github.com/sajaddp/sonjoo-seo-audit/issues/57)). |
| Saved-audit comparisons and local alerts ([#53](https://github.com/sajaddp/sonjoo-seo-audit/issues/53)) | Add webhook and email delivery ([#78](https://github.com/sajaddp/sonjoo-seo-audit/issues/78), [#85](https://github.com/sajaddp/sonjoo-seo-audit/issues/85)). |

### Plan summary

| Measure | Count |
| --- | ---: |
| Open development issues | 56 |
| Proposed branches | 40 |
| Independent release checks | 3 |

**Where to start** Complete Phase 0 ([#96](https://github.com/sajaddp/sonjoo-seo-audit/issues/96)), then move to the first
branch in Phase 1, `feat/evidence-validation`
([#47](https://github.com/sajaddp/sonjoo-seo-audit/issues/47) and [#48](https://github.com/sajaddp/sonjoo-seo-audit/issues/48)).
Confirm each branch's code scope and verification before implementation.

## Release and distribution verification

- [ ] Verify the published Windows x64 MSI checksum, installation, launch
  and removal on Windows 11. Reuse existing native installer evidence.
  Release CI exercises Windows Server 2022.
- [ ] Verify that the Sonjoo audit skill runs an audit in a signed-in
  **Claude Code** session.
- [ ] Verify that the Sonjoo audit skill runs an audit in a live
  **Google Antigravity** workspace with an eligible account.

[Release verification instructions](RELEASING.md)
