---
title: Read audit runs, findings, and coverage
description: Follow Sonjoo audit runs through the local API, distinguish runId from auditId, and retrieve per-URL evidence and saved reports.
---

A run tracks one execution. Its `runId` is available as soon as the server accepts the request. A saved report gets a separate `auditId` for history and exports.

## Follow a run to completion

1. Send `POST /api/runs`. HTTP `202` accepts the run and supplies `runId`. The `Location` header points to `/api/runs/current`.
2. Poll `GET /api/runs/:runId` while `status` is `running`. Give the polling loop a deadline.
3. When `status` is `complete`, fetch `GET /api/runs/:runId/result`. For `cancelled` or `error`, stop polling and inspect the returned state.
4. If the state includes `auditId`, it can be used for a durable lookup at `GET /api/audits/:id`.

Sonjoo runs one audit at a time. A second start request returns HTTP `409` while a run is active. `DELETE /api/runs/current` requests cancellation. Pass the displayed run ID in `DELETE /api/runs/current?runId=<id>` to avoid cancelling a different run. A mismatch returns HTTP `409` with `run-changed` and leaves the active run untouched. The run status records when cancellation completes.

During an audit, `resources` contains the latest local sample, normally updated once a second. In `cpu`, read `intervalMs` with `sonjooPercent`, `browserPercent` and `combinedPercent`. Each logical CPU counts as 100%. Very short intervals and unavailable counters have null values. On Linux, macOS and Windows, browser CPU covers the registered browser and its descendants. A missing or decreasing counter can leave a sample empty when a process exits.

In `resources.memory`, `policy` is `automatic` or `custom`. The custom `maximumBytes` is a ceiling. Compare `targetBytes`, `effectiveBytes` and `reservedBytes` to see why a reduction is pending. While reservations exceed the target, `reductionPending` stays true. `processBytes` and `peakSampledBytes` measure Sonjoo resident memory (RSS on Linux and macOS, working set on Windows) including in-process workers, buffers and evidence. Both exclude external browsers. The peak covers samples during this run. Samples do not enter the audit evidence or score.

Check `diagnostics.pacing` for the latest host concurrency change and reason.

## Read findings and URL evidence

For the dashboard preview, `GET /api/audits/:id?view=priorities` returns the first three entries of the saved repair queue in order. Each entry contains `ruleId`, `ruleName`, `status` and an optional shared cause in `relationship`. An empty array means no prioritized repairs were recorded.

Both `GET /api/runs/:runId/result` and `GET /api/audits/:id` return a report envelope with `audit`, `result`, `ruleMetadata`, and `categoryWeights`. The envelope can include `saveFailed` for a retained run. `audit` contains summary metadata such as `overallScore` and `scoringVersion`. Find category scores, coverage, and `categoryResults[].results[]` under `result`. For a retained run, the result includes its `run` profile. The saved report view exposes the profile under `audit.run` and the model under `result.scoringVersion`. [Scoring model field paths](../reference/#routes) · [Quickstart example](../quickstart/#expected-evidence)

Report detail routes aggregate results by rule for both single-page and crawl audits and include a bounded `samplePages` array. `result.coverage.detail` is `aggregated` on these routes. Use `/api/audits/:id/rules/:ruleId/pages` for exact stored evidence in a saved report or `/api/runs/:runId/rules/:ruleId/pages` for a retained run. Paginate to collect all recorded rows. The example below shows the response for an ordinary HTTP 200 page when only one page was checked by `geo-pay-per-crawl`.

```json title="evidence-rule-pages.json"
{
  "total": 1,
  "pages": [
    {
      "pageUrl": "https://example.com/",
      "status": "not-measured",
      "score": null,
      "message": "The response did not use HTTP 402",
      "details": {
        "statusCode": 200,
        "terms": false,
        "observedHeaders": [],
        "paymentLink": false,
        "pageUrl": "https://example.com/"
      },
      "advisory": true,
      "notMeasured": true,
      "scoringRole": "advisory",
      "reason": "not-applicable"
    }
  ]
}
```

Check `result.completionState`, `result.coverage`, and `result.ruleCoverage` before drawing conclusions. A complete run can contain partial measurement, warnings, or failed rules. If saving fails, the run can complete with a retained report and `error.code: "save-failed"` in the run state.

`result.scoreReliability.crawlScopeLimited: true` indicates that coverage is limited to the recorded crawl. A limited crawl can complete the requested scope. Use `completionState` for execution gaps and `scoreReliability.state` for measurement reliability.

The dashboard reads `result.auditHealth` (severity and reach) and `result.auditCoverage` (completeness). The terminal and human-readable exports use the same assessment. For numeric automation, `result.scoreHeadline` retains these states.

| `state` | `value` | `reason` |
| --- | --- | --- |
| `measured` | Recorded integer | `measured` |
| `provisional` | Minimum audit score, rounded down to two decimal places | `lower-bound` |
| `withheld` | `null` (insufficient evidence) | `selected-checks`, `wide-range` or `insufficient-evidence` |
| `unavailable` | `null` (no score) | `no-score` |

Never substitute `overallScore` for a null headline. For example, the sample crawl scored 85 on measured checks, but the possible range is 0–100. Run all checks or retry missing measurements before comparing scores. Older reports can omit `scoreHeadline`.

Read `result.scoreReliability.state` before using `result.overallScoreExact`. The current result has an exact number for a `measured` or `incomplete` score and `null` for `unavailable`. With `incomplete`, the number describes the provisional measured subset. `lowerBound` and `upperBound` in `scoreReliability` are numbers or `null`. For a provisional report with valid bounds, present the conservative lower bound first and keep the measured-subset number secondary. Round the lower bound downward at presentation. If `result.scoreHeadlineAvailable` is explicitly `false`, retain the insufficient-evidence state. A recorded interval with neither a scored observation nor a verified blocker supplies no numerical indicator. A missing flag does not establish that the score was measured. [Scoring methodology](../../guides/scoring-methodology/)

New reports include `result.reportSummary.repairQueue` with prioritized actionable findings. When exact counts are available, `failedPages` and `warningPages` give the distinct URL counts at each severity. An action can include `sharedCause` when the recorded evidence identifies a broken destination shared by multiple sources. Use the per-rule pages endpoint to check individual URL evidence and each row's `scoringRole`. [Scoring fields](../reference/#routes) · [Dashboard repair workflow](../../features/dashboard-reports/#prioritize-and-investigate-findings)

Grouped repairs include `affectedRuleIds` and up to five `affectedUrlExamples`. For verified groups, `sharedCause` records the observed target and its HTTP error or final URL. A `hypothesis` identifies an unverified relationship. For example, response security headers with consistent failures on one origin and matching priority settings may share a server policy. Inspect each ID in `affectedRuleIds` to verify its evidence. Across rules, `affectedUrls` counts distinct sources and `estimatedPoints` is null.

## Query the page inventory

Use `GET /api/audits/:id/crawl` for saved reports or `GET /api/runs/:runId/crawl` for retained results. Rows include URL, status and indexability alongside captured evidence such as title, meta description, headings, link counts and available lab timings. Read a single URL and its links with the `url` parameter.

Use `q` for a case-insensitive substring search across URL, title, meta description, first H1, canonical, and final URL. Combine search with `statusClass`, `canonicalState`, `measurement`, `titleState`, `descriptionState`, `h1State`, `contentType`, `maxDepth`, `minInlinks`, or the existing [crawl filters](../reference/#routes). `statusClass` uses the initial HTTP response. Metadata state filters accept `present`, `missing`, and `unmeasured`. New row fields may be null or absent when the evidence is unavailable. The robots column reports observed unscoped and Googlebot-scoped directives.

When present, `crawlDepth` is the scheduling depth and `linkDistance` is the shortest observed internal-link path from the entry. `reachability` differentiates observed paths, unreachable linked groups, orphan candidates, excluded URLs, and unknown relationships. A depth-limited crawl records the number of skipped URLs in `coverage.discovery.depthLimited`. [Crawl depth and discovery](../../features/crawling/#limit-link-following)

For example, `?q=products&statusClass=2xx&titleState=missing&sort=url&order=asc&limit=50&offset=0` finds successful product URLs whose titles were checked and missing. `sort` uses a row field and `order` accepts `asc` or `desc`. Unavailable sort values come last, with the URL breaking ties. `limit` defaults to 25 and accepts up to 200 rows per request. Use `export=inventory` with the same search, filters, and sort to download the whole matching set as CSV.

### Query segments and link evidence

Use `urlRegex` for a Rust regular expression over the full URL (512 bytes maximum). Pair `extractionName` and `extractionValue` to match any exact recorded value for the named field. These conditions combine with the other filters for inventory pages, exports and saved crawl comparisons using `against`. The inventory returns `population`, filtered `total` and selected `measured` counts. Filtered comparisons include `coverage.before.segment` and `coverage.after.segment` with membership and population counts.

Use `view=social` to compare social tags for selected URLs. Optional `platform` values are `og` and `twitter`. Filter `problem` by `missing`, `duplicate`, `conflict`, `relative`, `invalid`, `fallback` or `unmeasured`. `export=csv` includes all matching rows. The combined and Open Graph views include an `Open Graph markup` column. The same assessment appears as `openGraph` in the URL detail overview. New captures retain up to eight Open Graph images. Clipped evidence is flagged.

Use `?view=reach&ruleId=core-title-present` for the distinct source pages affected by a rule. The denominator (`coverage.measured`) includes pages with a measured pass, warning or failure in the selected inventory. The optional `reachGroup` filter (`all`, `indexable`, `non-indexable` or `unknown`) narrows the evidence and CSV without changing the denominator. Blocked or missing observations stay unknown. Site-wide targets and grouped fixes have a different scope. In the report, expand **Affected pages by indexability** to inspect a group or download its CSV.

Set `view=anchors` for totals, `view=links` for occurrences or `view=findings` for exact page findings. Each response includes `columns`, `rows`, `total` and `coverage`. Use `limit` (1–100, default 25) and `offset` or `export=csv` for all matching rows. The link views accept `anchorSearch` (text or either URL), `quality` (`empty`, `generic`, `other`, `unassessed`) and `linkType` (`follow`, `nofollow`). Use `linkScope` (`internal` or `external`) and `linkRegion` (`Header`, `Navigation`, `Main content`, `Footer`, `Other` or `Unknown`) to narrow the link evidence. For example, `?view=links&path=/shop/&quality=empty` lists empty anchors on matching source pages.

Use `view=phrases` with `n=1` through `5` and `textSource=body`, `title`, `headings` or `anchors`. The default is two words from body text. Set `config.crawler.record_text` to true before crawling to save body, heading and JSON-LD samples. For [local embeddings](../../features/content-links-schema/#analyze-content-in-a-segment), use `view=semantic`, an optional selected `reference` URL and a cosine `threshold` between 0 and 1 (default 0.7). Both views support the inventory filters and `export=csv`.

For semantic analysis choose `embedding=word` (default) or `embedding=sentence` (local MiniLM). Use GET and pass the returned `coverage.space` as `space` on subsequent pages, topic filters and CSV exports. A mismatch rejects the request. Each request recomputes the selection. Poll the same crawl with `view=semantic&progress=1` for the latest phase and page count. Close the analysis request to cancel. Only one text analysis runs at a time. Check `coverage.preprocessing`, `measured`, `missing`, `unsupported`, `unmatched`, `limited` (capture) and `truncated` (model) before interpreting results.

Use `view=editorial` with `textSource=body` (default) or `headings` and optional comma-separated `terms` to ignore. The response includes source URLs, excerpts, possible corrections and coverage counts for missing, unsupported, mixed-script and truncated samples. Inventory filters and `export=csv` apply. Keep private terms out of query strings.

For private terminology use `POST` on the same crawl route with `view=editorial` and a JSON body up to 64 KiB. For example, `{"host":"example.org","words":{"en":["Sonjoo"]},"rules":["Repeated word"],"terms":"brand"}` skips the repeated-word rule and accepts Sonjoo on English pages of that hostname. Use `ignored` for up to 100 occurrence keys formatted as `URL|part|start byte|rule`. Parts start at 1. Byte offsets refer to the original UTF-8 sample within that part, starting at zero and excluding the end byte. Coverage lists the languages and active rules.

### Compare saved evidence by URL

Use `GET /api/audits/:id/crawl-metrics` for up to ten same-site saved audits ending at the chosen report, oldest first. Targeted validations are excluded. Only adjacent `observed` measurements support a delta. Missing data, changed settings and limited coverage leave gaps.

The saved audit comparison includes `ruleChanges` for page-level rules. Each row has distinct affected counts (`previous`, `current`), measured counts, a change label, signed `delta` and relative `percent`. Missing measurements remain null. Zero baselines have no percentage. Scope changes or incomplete measurements suppress both deltas. Site-wide checks stay in the rule summary.

Use `GET /api/audits/:id/compare?against=:baseline&view=findings` with optional `change` set to `new`, `persistent`, `resolved`, `unverified` or `unconfirmed`. The last two groups distinguish previous issues without a comparable recheck from current issues without a comparable baseline. Reports without individual indexed observations return `available: false`.

Use `GET /api/audits/:id/crawl?against=:baseline&view=content` for [matched content](../../features/history-scheduling/#compare-content-by-url). It respects the same inventory filters and URL mapping as the crawl comparison. Set `contentSort` to `url`, `gain`, `loss` or `text` and optionally set `contentFilter` to `gained`, `lost`, `unmeasured` (word counts), `text`, `incomplete` (body text), `schema` or `unverified` (JSON-LD). Both comparison views return `total` and up to 25 `rows`. Use `offset` to page.

## Explore site architecture

Add `overview=1` to include up to 40 ordered clusters covering the entire filtered selection. Use `cluster=0` through `cluster=39` with the same filters to page through one cluster. A null section combines the remaining paths. Cluster totals stay fixed while `matches` counts the selected cluster.

Use `GET /api/audits/:id/crawl?view=architecture` for a saved crawl or `GET /api/runs/:runId/crawl?view=architecture` for a retained one. The response provides scope and coverage, structural counts, folder and depth groups, and a bounded set of URL nodes and recorded directed edges.

Prefix inventory filters with `segment.` to combine a selection such as `segment.path=/shop/` with the graph filters. Use `q`, `group`, `depth`, `linkDistance`, `statusClass`, `indexability` and `issue` to narrow the inventory. `depth` filters scheduling depth. `linkDistance` filters the recorded shortest internal-link path from the entry. The `issue` values include `broken`, `orphan`, `unmeasured`, `deep`, `deep-links` and `weak`. `deep` selects scheduling depths of four or greater, and `deep-links` applies that threshold to observed link distance. `weak` uses the audit’s recorded lowest indexable link scores. Use `limit` and `offset` to page through matches. The default node limit is 36 and the maximum is 80. Pass `focus` with an exact inventory URL to get its recorded neighborhood, which can include URLs outside the current filters. Edge counts and coverage are reported separately from the visible nodes.

An edge’s `broken` field uses a recorded page response or a recorded check of that specific link. `brokenLinkStatus`, when present, reports the latter separately. A broken link can point to a destination whose page measurements are still unavailable.

## Inspect one URL

Add `url=<encoded inventory URL>&view=detail` to a saved or retained crawl route to read the inventory row together with captured evidence, page findings, and internal link views. Findings are associated with the exact URL recorded in the audit. Evidence sections identify readings that were measured, unavailable, or left unmeasured. The explorer uses stored observations and never starts a crawl or browser capture.

The response contains `row`, `evidence`, `findings`, `inlinks`, and `outlinks`. `evidence` can be `null` when a row has no recorded measurement. When a redirect supplied the destination document, `evidence.documentSourceUrl` points to the request that captured it. Sections report their `state`, `total`, and page of `items`. Findings are ordered by failures, warnings, and advisories.

Use `section=findings`, `section=inlinks`, or `section=outlinks` with `offset` and `limit` to page through one section. The default is 25 rows and the maximum is 100. Request `url` by itself for the original row and links response.

## Validate a fix

Use `GET /api/audits/:id/validation?ruleId=core-title-present` to preview a recheck against a saved audit. Supply `url` to choose one exact recorded URL, with or without a rule ID. A URL-only recheck selects scored rules. To target a diagnostic or advisory finding recorded in the audit, supply its `ruleId`. The preview includes `scope`, `ruleIds`, `urlCount`, a bounded URL preview, and any coverage limitation known before the recheck. With neither selector, the route returns recent saved validations for that original audit.

Send `POST /api/audits/:id/validation` with a JSON object containing `ruleId`, `url`, or both. The response is the standard accepted run. Poll its `runId` as for any audit. The original audit is preserved. A completed validation report carries `result.extras.fixValidation`, including `baselineAuditId`, `plan`, and `outcome`. The outcome includes status counts and a bounded set of before-and-after observations. When the run cannot collect usable evidence, its state reports an inconclusive validation and the underlying audit error. Reports without exact per-page evidence and MCP reports without retained network policy require a fresh dashboard baseline.

## Retain, export, and compare

If `GET /api/runs/current` returns `temporaryRunId`, confirm replacement before starting a new audit. Send that ID in `X-Sonjoo-Temporary`, or send `none` when no temporary report was present. A different temporary report causes HTTP `409` so you can review it before retrying. The header is optional for API clients.

API audits save by default. Use `save: false` for a temporary result. The current or most recent result can be retrieved for up to 15 minutes or until another run starts. Use the saved audit ID when an integration needs a durable result.

- Export with `GET /api/audits/:id/export?format=json` for the saved report envelope. The retained download at `GET /api/runs/:runId/export?format=json` puts the report result directly at the top level and uses `application/octet-stream`. These downloads preserve the recorded detail level, which is `per-page` for new audit results. Both routes default to HTML and also accept `json.gz`, `markdown` and `llm`.
- Use `POST /api/runs/:runId/save` to save an available unsaved result. Capture the returned `auditId`.
- Use `GET /api/audits/:id/compare?against=<id>` for a saved report comparison. Omit `against` to use the prior audit chosen by Sonjoo. `current` and `previous` are audit summaries. The top-level `scoreDelta` and each `categoryDeltas[].delta` can be `null` when the scores cannot be compared. `scoringModelChanged` identifies a model boundary and `comparisonCoverage` describes comparability. `rules` contains scored outcome changes. When present, `evidenceChanges` contains changes in advisory E-E-A-T and GEO observations between comparable evidence reports.
- Use the `crawl` routes for a crawl's URL inventory, filters, link views, and CSV output. The [route reference](../reference/#routes) lists both forms.
- `DELETE /api/audits/:id` removes the saved history item. If its run is still retained, the report can remain available temporarily through that run ID.

## Stream progress

`GET /api/events` opens an authenticated server-sent event stream. It sends an initial `snapshot`, then `state` updates and periodic `heartbeat` events. The server allows up to eight simultaneous streams. Polling by `runId` works well for terminal scripts and CI.
