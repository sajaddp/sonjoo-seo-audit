---
title: Local HTTP API reference
description: Look up Sonjoo HTTP API routes, request options, limits, status codes, and error responses for local audit integrations.
---

The local HTTP API serves `/api` on the Sonjoo dashboard's loopback listener. Send [the local token header](../authentication/) with each API request. `GET /api` lists the routes in the running build. `GET /api/info` reports the version, category IDs, and capabilities available on that machine.

## Routes

Path parameters begin with `:`. Substitute a URL-encoded value when making a request.

| Method | Path | Use |
| --- | --- | --- |
| `GET` | `/api` | List API methods, paths and [inventory column names](#match-inventory-columns-across-json-csv-and-excel). |
| `GET` | `/api/info` | Read version, rule count, category IDs and weights, runtime capabilities, and built-in `auditDefaults` (`maxPages`, `discoverSitemaps`, `measureCwv`). |
| `GET` | `/api/rules` | List rule identifiers and names for profile configuration. |
| `POST` | `/api/runs` | Start an audit. Returns `202` with `runId`, the initial `run` state, and `Location: /api/runs/current`. |
| `GET` | `/api/runs/current` | Get the active run, or `{ "run": null }` when idle. |
| `DELETE` | `/api/runs/current` | Request cancellation. Returns `202` if active or `204` if idle. An optional `runId` guards against cancelling another run (`409` on mismatch). |
| `GET` | `/api/runs/:runId` | Read the state of the current or most recent run. |
| `GET` | `/api/runs/:runId/result` | Read the report envelope for a retained run. Findings are aggregated per rule. |
| `GET` | `/api/runs/:runId/rules/:ruleId/pages` | Page through per-URL evidence for one rule on a retained run. |
| `GET` | `/api/runs/:runId/export` | Download a retained report or an individual issue. |
| `POST` | `/api/runs/:runId/export` | Download a branded PDF or preview a retained report for Google Sheets. |
| `GET` | `/api/runs/:runId/crawl` | Browse a retained crawl's URLs or export its inventory. |
| `POST` | `/api/runs/:runId/save` | Save a retained result that is still unsaved and return its `auditId`. |
| `GET` | `/api/events` | Stream progress via server-sent events. |
| `GET` | `/api/audits` | Return an array of saved audit summaries, newest first. Supports `domain`, `status`, `limit`, `offset`, and `includeValidation=false`. |
| `GET` | `/api/audits/:id` | Read a saved report envelope by `auditId`. Findings are aggregated per rule. |
| `DELETE` | `/api/audits/:id` | Delete a saved audit and its stored report. Returns `204`. |
| `POST` | `/api/database/clear` | Clear all saved audits, comparisons, crawl schedules, and the retained report. Send `{"confirm":true}` as JSON. Returns `204` on success or `409` while an audit is running. |
| `GET` | `/api/audits/:id/rules/:ruleId/pages` | Page through per-URL evidence for one rule on a saved audit. |
| `GET` | `/api/audits/:id/export` | Download a saved report or an individual issue. |
| `POST` | `/api/audits/:id/export` | Download a branded PDF or preview a saved report for Google Sheets. |
| `GET` | `/api/audits/:id/captures` | List private artifacts for an exact `url`, read an `item`, download it with `download=1` or stream the archive with `export=warc`. |
| `DELETE` | `/api/audits/:id/captures` | Delete all private captures for this audit. |
| `POST` | `/api/search-console` | [Manage the Google Search Console session](#google-search-console). |
| `GET` | `/api/runs/:runId/search-console` | Read Search Console results for a retained run. |
| `GET` | `/api/audits/:id/search-console` | Read Search Console results for a saved audit. |
| `POST` | `/api/audits/:id/search-console` | [Save Search Analytics or URL Inspection evidence](#google-search-console). |
| `POST` | `/api/audits/:id/evidence` | Attach a local CSV or URL list to a saved inventory. |
| `GET` | `/api/audits/:id/evidence` | [Filter, compare and export URL observations](#local-url-evidence). |
| `GET` | `/api/audits/:id/crawl` | Browse or export a saved crawl's URLs, or compare saved crawls. |
| `GET` | `/api/audits/:id/validation` | Preview a scoped fix recheck or list recent validations for the original audit. |
| `POST` | `/api/audits/:id/validation` | Start a fix validation with a recorded `ruleId`, `url`, or both. |
| `GET` | `/api/audits/:id/compare` | Compare reports. Use `against=<auditId>` to choose the baseline. |
| `GET` | `/api/domains` | List audited domains with current scores and recent movement. |
| `GET` | `/api/domains/:domain/trend` | Read the domain's score history in chronological order. |
| `GET` | `/api/profiles` | List named crawl profiles. Use `url` to select one exact website origin. |
| `POST` | `/api/profiles` | Create a named crawl profile. |
| `GET` | `/api/profiles/:id` | Read a saved crawl profile. |
| `PATCH` | `/api/profiles/:id` | Update a saved crawl profile. |
| `DELETE` | `/api/profiles/:id` | Remove a saved crawl profile. |
| `POST` | `/api/sheets` | Manage Google Sheets access and confirm uploads from audit or log previews. |
| `POST` | `/api/logs` | [Import local access logs](../../features/log-import/), poll status, cancel, inspect [crawler activity](../../features/log-import/#crawler-activity), manage [URL datasets and coverage](../../features/log-import/#url-datasets-and-coverage) or delete a log project. |
| `POST` | `/api/robots/compare` | [Compare two local robots.txt policies](#local-robotstxt-comparison) for a URL without fetching it. |
| `POST` | `/api/extraction/preview` | Test one rule on sample HTML or an authorized same-origin URL. |
| `GET` | `/api/schedules` | List local crawl schedules and recent outcomes. |
| `POST` | `/api/schedules` | Schedule from a saved completed website report. Send `auditId` and `intervalHours` of `24` or `168`. Returns `201` with `{ "created": true }`. |
| `PATCH` | `/api/schedules/:scheduleId` | Update `enabled`, `intervalHours` or the crawl profile binding. |

The rule-pages routes return `{ "total": number, "pages": [...] }`. Each row includes `pageUrl`, `status`, `score`, `message`, `details`, `advisory`, and `notMeasured`. Rows also include `scoringRole` and `reason` when recorded. Pagination defaults to `limit=100` and `offset=0`. Use `status=issues` to select recorded warnings and failures outside the advisory results. Omitting that filter includes diagnostic, advisory and unmeasured rows. Other `status` values leave the results unfiltered, and the HTTP routes ignore `url`. For an exact URL filter on per-rule evidence, use [MCP `get_rule_pages`](../../features/mcp-agent-skills/#mcp-tool-capabilities).

## Scoring model fields

Use the scoring model recorded with the report. The field path depends on the route and whether the response is a report view or a download.

| Response | Scoring model field |
| --- | --- |
| Retained report view (`GET /api/runs/:runId/result`) | `audit.scoringVersion` and `result.run.scoringVersion` |
| Saved report view (`GET /api/audits/:id`) | `audit.scoringVersion`, `audit.run.scoringVersion`, and `result.scoringVersion` |
| Retained JSON download | `run.scoringVersion` |
| Saved JSON download | `result.run.scoringVersion` |
| Saved audit list and domain trend | `scoringVersion` on each row |
| Domain list | `latest.scoringVersion` on each row |
| Comparison | `current.scoringVersion` and `previous.scoringVersion` |

On per-URL evidence rows, `scoringRole` can be `measured`, `diagnostic`, `advisory`, `unmeasured`, `not-applicable` or `unknown-applicability`. Rule-page rows expose `advisory` and a numeric or null `score` without a weight field. In current report views, `result.categoryResults[].scoreCoverage` records nominal, applicable and measured weights, observation counts, and numeric or null bounds. Category `scoreState` can be `measured`, `incomplete`, `unavailable` or `not-applicable`. `scoringRulesSelected` indicates whether the selected scope contains an eligible scoring construct. It can be true even when the score is unavailable. Saved views can expose the selection under `result` and `audit.run`. Historical reports retain their recorded scores. A trend's `score` is `null` when the saved coverage shows that no score was measured. [Overall score fields](../runs-and-findings/#read-findings-and-url-evidence) · [Score calculation and history](../../guides/scoring-methodology/)

Crawl inventory routes default to `limit=25` and `offset=0`. Filter rows with `status`, `indexability`, `canonical`, `path`, `source` or `orphans=true`. Additional filters include `statusClass`, `canonicalState`, `measurement`, `titleState`, `descriptionState`, `h1State`, `contentType`, `maxDepth` and `minInlinks`. Use `q` to search, `sort` and `order` to change the order, or `url` to read one URL and its links. Add `view=detail` to its request for captured evidence and paginated findings and links. Set `export` to `inventory`, `urls` or `broken-inlinks` for a CSV download. Compare saved crawls with `against=<auditId>`. [Inventory query examples](../runs-and-findings/#query-the-page-inventory) · [URL detail options](../runs-and-findings/#inspect-one-url)

For a saved audit or retained run, add `export=sitemap` or `export=image-sitemap` to the crawl inventory route to download a ZIP of [verified URLs and coverage](../../features/crawling/#generate-local-sitemaps). Filters select rows across pages. Repeat `exclude` to omit additional paths, for example `?export=sitemap&exclude=/private/**`.

Use `source=sitemap` for sitemap discoveries and `source=javascript` for links made crawlable by rendering. `coverage.discovery` reports eligible, measured, and unmeasured URL counts overall and by discovery source. A URL may appear in multiple source counts.

Add `view=architecture` to get a bounded view of the recorded internal link graph, including folder and depth groups, structural issue counts, and the incoming and outgoing links of an optional focused URL. [Architecture queries](../runs-and-findings/#explore-site-architecture)

The saved-audit list defaults to `limit=50` and `offset=0`. The audit list, crawl inventory and rule-pages routes accept limit values from 1–200 and offsets from 0–1,000,000. The domain trend route returns the most recent scores in chronological order and accepts `limit` from 1–100, with a default of 10. For report shapes and retained results, see [runs and findings](../runs-and-findings/).

## Local URL evidence

Send JSON to `POST /api/audits/:id/evidence` using `format` set to `csv` or `list`. Supply a source label of up to 120 bytes and the observation date in YYYY-MM-DD format. A successful response returns the numeric `batch` ID. Each request creates a separate import. [Input limits and matching](../../features/dashboard-reports/#import-local-url-evidence)

```json
{"source":"Local analytics","date":"2026-03-01","format":"csv","input":"url,visits\nhttps://example.com/,42"}
```

`GET /api/audits/:id/evidence` lists `imports` newest first and returns the selected import's `columns`, `rows` and unfiltered `counts`. Each row follows the column order. Values preserve source text. The following query parameters are optional.

| Parameter | Meaning |
| --- | --- |
| `batch` | Import ID from this report. Defaults to the latest import. |
| `against` | Another import ID from this report. Specify both IDs for a comparison. |
| `outcome` | `matched`, `duplicate`, `invalid`, `ambiguous`, `unmatched`, `missing` or `previous-only`. |
| `q` | Case-insensitive substring in any result cell. |
| `export=csv` | Download the filtered selection with provenance. Formula-like cells receive a leading apostrophe. |

## Google Search Console

To include search performance in a single page or crawl, add a top-level `searchConsole` object to `POST /api/runs`. Omit it to skip Search Console. It is excluded from replay options, profiles and exported reports.

```json
{"url":"https://example.com/","searchConsole":{"method":"csv","input":"Top pages,Clicks,Impressions,CTR,Position\nhttps://example.com/,5,100,5%,2.4"}}
```

For a connected account, load verified properties first. Use one covering the target URL.

```json
{"url":"https://example.com/","searchConsole":{"method":"google","property":"sc-domain:example.com","start":"2026-03-01","end":"2026-03-31"}}
```

The server validates the file or requests the selected period before starting the audit. Read the latest available `performance` and `inspection` from `GET /api/audits/:id/search-console` or `GET /api/runs/:runId/search-console`. Each includes the source, coverage note, field names and URL evidence rows. Missing results are omitted.

To import a local [Pages.csv export](../../features/dashboard-reports/#google-search-console), send its UTF-8 text to `POST /api/audits/:id/evidence`. No Google credentials are needed. Sonjoo records the import date in UTC.

```json
{"format":"search-console","input":"Top pages,Clicks,Impressions,CTR,Position\nhttps://example.com/,5,100,5%,2.4"}
```

Use the [dashboard connection](../../features/dashboard-reports/#google-search-console) or send JSON to `POST /api/search-console`. For `action` set to `connect`, include the Desktop app JSON's `installed` object. Open the returned `authorizationUrl` in the local browser within five minutes. Never log the request or the authorization URL. The read-only session is shared across this dashboard's saved reports.

Use `status` to check the local session, `properties` to load verified properties from Google and `disconnect` to clear access and request revocation. Use a returned property exactly as listed. To add data to an existing saved crawl, send the following actions to `POST /api/audits/:id/search-console`. A successful import returns a `batch` ID for the [evidence endpoint](#local-url-evidence).

```json
{"action":"analytics","property":"sc-domain:example.com","start":"2026-03-01","end":"2026-03-31"}
```

To request the indexed version of one saved inventory URL, submit its exact address. Google receives the full address, including any query string. The result is a saved snapshot with its own lookup time. The operation does not run a live test.

```json
{"action":"inspect","property":"sc-domain:example.com","url":"https://example.com/products"}
```

## Match inventory columns across JSON, CSV and Excel

Read `inventoryExport` from `GET /api` to import the same fields into a dashboard from any of the three formats. Its `sheet` names the Excel worksheet. Each entry in `columns` pairs a JSON row key and CSV header (`key`) with its Excel heading (`xlsxHeader`) in export order. For example, `wordCount` appears as **Word count** in Excel.

With the [Node.js request helper](../quickstart/#nodejs), map Excel headers back to the field names your dashboard uses.

```js
const { inventoryExport } = await request('/api');
const keyByHeader = new Map(inventoryExport.columns.map(({ key, xlsxHeader }) => [xlsxHeader, key]));
console.log(inventoryExport.sheet, keyByHeader.get('Word count')); // Page inventory, wordCount
```

Apply the same filters and sort to the saved or retained crawl route. Page through JSON `rows` with `offset` and `limit`. Both `?export=inventory` (CSV) and `?export=inventory&format=xlsx` (Excel) include all matching rows.

Treat missing measurements as unknown. JSON can omit fields or return null. Spreadsheets use blank cells and join lists such as discovery sources with commas. CSV protects formula-like text with a leading apostrophe, and Excel redacts recognized secrets. Custom extractions follow the standard columns in CSV and use a separate **Custom extraction** sheet in Excel.

## Professional downloads

- Use `GET /api/audits/:id/export?format=xlsx` or `format=pdf` for the whole report. For a retained report use `/api/runs/:runId/export` with the same query. The same routes also support `html`, `markdown`, `json`, `json.gz` and `llm`. The `json.gz` response is gzip-compressed JSON.
- To preview a full report for Google Sheets, send `POST` to the saved or retained export route with `format=sheets` and `{"title":"Site audit"}` (1–120 characters). The response includes the target, audit time, tabs, row counts and a single-use `id`. Only the latest preview across audits and logs is valid for up to five minutes.
- Use `POST /api/sheets` with `{"action":"status"}` to check the connection. [Connect in the dashboard](../../features/dashboard-reports/#send-an-audit-to-google-sheets) or send `action: connect` with the Desktop client’s `installed` object and open the returned `authorizationUrl`. After reviewing the preview, send `{"action":"upload","id":"<preview-id>","confirm":true}`. The response includes the new spreadsheet’s `url`. Use `{"action":"disconnect"}` to revoke access.
- Add `&ruleId=core-title-present` to an XLSX or PDF export to download an individual issue. Use the same parameter with an advisory rule ID to download its recorded observations, including measured and unmeasured rows. Scored issue exports list affected URLs and suggested fixes. Exports label sampled evidence when individual page results are unavailable.
- Use `GET /api/audits/:id/crawl?export=inventory&format=xlsx&statusClass=2xx`, or the retained crawl route, to export the current selection. The same filters, search and sort apply to all matching rows regardless of pagination. Use `format=pdf` for a printable inventory with the primary page columns.
- Send `POST` to the report export route with `format=pdf` and an `application/json` body for optional report branding. `agency` and `client` are plain text names of up to 100 characters. `logo` is a base64-encoded static PNG of up to 256 KiB and 2048 × 2048 pixels. The body applies to this download only.

Downloads use recorded data and are generated locally. PDFs require supported local Chromium. The server returns `503` if Chromium is unavailable and `429` if two professional downloads are already active or another PDF is being rendered. The new formats omit private configuration and redact recognized secrets in recorded evidence. Use the existing JSON export for raw analysis inside a trusted environment. [Dashboard reporting formats](../../features/dashboard-reports/#choose-a-report-format)

## Start request options

Send a JSON object of up to 2 MiB using `Content-Type: application/json`. The simplest body is `{ "url": "https://example.com", "save": false }`. To nest options, use `{ "url": "https://example.com", "options": { "save": false } }`. When `options` is an object, the server reads run options from that object. The `url` stays at the top level unless a URL list provides the entry.

| JSON field | Meaning and default |
| --- | --- |
| `url` | Absolute HTTP(S) URL without credentials, up to 2,048 bytes. Required unless using `urlList`. |
| `urlList`, `listFormat` | Up to 1,000 input rows of URL list text with `listFormat: "text"` by default or `"csv"`. Each seed must be an absolute HTTP(S) URL without credentials and at most 2,048 bytes. List mode enables crawl and uses the valid, distinct seeds as its page budget. |
| `crawl` | Browse linked pages. Defaults to `false`. |
| `sitemapOnly` | With `crawl: true`, use `url` as a sitemap or sitemap index. Omit `urlList`, `maxDepth` and `discoverSitemaps`. |
| `discoverSitemaps` | Add eligible URLs from XML sitemaps. Enabled by default for linked website crawls. Set `false` to disable discovery. |
| `memoryGiB` | Optional per-run maximum for managed memory. Use a number of at least 2.5 GiB, such as `4.25`. The server checks the 2.5 minimum before rounding, then converts the binary64 value to whole bytes, dropping fractional bytes. The byte count must fit the platform. New runs default to Automatic. Replays inherit the saved setting unless you send `null` to return to Automatic. |
| `maxPages` | Positive whole number representable as a native page count, default `50`. For example, `5000000`. Use a safe integer in JavaScript. |
| `maxDepth` | Optional link-following limit. Integer `0–10000`. Use `0` to follow no links or `null` to clear an inherited limit. Applies to a linked crawl. |
| `concurrency` | Parallel crawl fetch limit. Integer `1–20`, default `3`. |
| `timeout` | Request timeout in milliseconds. Integer `1000–120000`, default `30000`. |
| `maxDuration` | Optional crawl collection budget in seconds. Integer `10–3600`. Report processing can continue after collection stops. |
| `categories` | Array of category IDs. Omitting it or supplying an empty array selects all categories. |
| `question` | Optional question of 1–500 characters for matching a passage on the entry page. |
| `measureCwv` | Enable supported browser rendering and lab measurements. A website crawl also follows eligible links found through rendering. Defaults to `true`. Explicit `false` disables browser capture. |
| `mobile`, `simulateInteraction` | Mobile emulation covers up to 25 pages per rendered crawl. Interaction simulation is single-page only. Both default to `false`. |
| `captureMiB`, `warc` | Set a per-run budget of 1–256 MiB for [private captures](../../features/dashboard-reports/#keep-private-captures). Optionally add `warc: true`. Both are off by default. |
| `save` | Save the report in history. Defaults to `true`. |
| `staging` | Mark the run as a staging audit. Defaults to `false`. |
| `refresh` | Request refresh where supported. Defaults to `false`. |
| `ignoreCrawlDelay` | Ignore a declared crawl delay. Defaults to `false`. |

Request values override the selected site profile. A profile overrides the engine's application defaults for the local workspace. The limits here apply to HTTP and can differ from the CLI limits. See [the API quickstart](../quickstart/) for runnable examples.

## Crawl profile requests

Create a profile with `url` and `name`. Set `isDefault: true` to use it automatically for the same website origin. Put crawl settings such as `crawl`, `maxPages`, `maxDepth`, `concurrency`, `timeout`, `measureCwv`, and `categories` in `options`. Store a plain-text same-origin URL list in `options.urlList`. Put supported crawl filters and request settings in `config.crawler`, rule selection in `config.rules`, rule-specific settings in `config.rule_options`, and external-link settings in `config.external_links`. Set `config.rules.override.<rule-id>.priority` to `high`, `normal`, `low`, or `ignore` to change how the queue presents that rule. Its measurements and score remain available. Setting a new default replaces the previous default for that origin. With PATCH, omitted fields are preserved, and a supplied `options` or `config` replaces its previous object.

Use `config.ci.fail_under` and `config.ci.min_coverage` for thresholds from 0 to 100. Set `config.rules.override.<rule-id>.fail_ci` to a boolean to require or release a rule. The same fields work in a run request. A rule required in CI cannot be excluded. The evidence-only security.txt rule cannot be required. Read `result.gate.exitCode` separately from run completion.

Store extraction definitions in `config.custom.extract`. Definitions use the same fields as [project configuration](../../features/ai-search-extraction/#configure-extraction-and-search-in-the-cli). A profile supports 100 uniquely named rules and up to 256 KiB of configuration. An explicit empty array clears inherited extraction rules.

Use `config.crawler.rendering` for [bounded Chromium capture controls](../../cli/configuration/#look-up-crawler-link-and-output-settings). The same object is accepted on a run request.

Set `config.crawler.compare_crawler_responses` to `true` in a saved profile or a one-off run request to enable [simulated crawler response comparisons](../../cli/configuration/#compare-crawler-responses). Set it to `false` to override an enabled profile.

In `POST /api/runs`, set a top-level `profileId` to select a named profile, or `useSiteProfile: false` to opt out. Without either field, the server uses the default matching the target origin. One-off configuration goes in top-level `config`, and run options may be flat or nested under `options`. A `sourceAuditId` selects the immutable options and configuration from a saved audit of the same website. Saved dashboard reports expose these values as `audit.run.effectiveOptions` and `audit.run.effectiveConfig`.

Schedule create and update requests accept `profileMode: "default"`, `"named"` or `"frozen"`. Supply `profileId` in named mode. Linked profiles resolve on each due run. Frozen schedules reuse captured settings from their source report. [Crawl profiles and scheduling guide](../../features/history-scheduling/#save-crawl-profiles-for-a-site)

## Local robots.txt comparison

Send `POST /api/robots/compare` with `url`, `original`, `simulated` and an optional `agent` string. Both policies are supplied as text. No network request is made. The response includes each decision, matched group, directive, delay and whether the permission changed. An authorized [simulation during a crawl](../../cli/configuration/#test-a-local-robotstxt-policy) requires separate profile settings.

## Extraction preview

Send a JSON body with `rule` and `html`. The latter contains a sample of the rule’s selected HTML source. The preview runs locally, without fetching or rendering a URL.

```json
{
  "rule": {
    "name": "Page heading",
    "method": "css",
    "expression": "main h1",
    "source": "original"
  },
  "html": "<main><h1>Sample product</h1></main>"
}
```

For an explicit network preview, send `site` and `url` in place of `html`. Use absolute HTTP(S) URLs without credentials. Both URLs must have the same origin. The preview checks robots.txt, restricts redirects and browser requests to that origin, and skips link and sitemap discovery. Set `source` to `rendered` to request Chromium. To use a configured local route, include the `networkProfile` name with the URL. Keep credentials on the server. Nothing is added to saved reports.

```json
{
  "site": "https://example.com",
  "url": "https://example.com/products",
  "rule": {
    "name": "SKU",
    "method": "json",
    "expression": "/products/*/sku",
    "multiple": true,
    "max_matches": 30
  }
}
```

The result includes the rule name, source, status, and recorded values. Status is `matched`, `missing`, `invalid`, `failed`, or `unavailable`. A result may include a diagnostic message or a truncation flag.

## Errors

An API error response has an `error` object with `code` and `message`. It may also contain `hint` or `details`. Check both the HTTP status and the error code before handling a failure.

```json
{
  "error": {
    "code": "invalid-option",
    "message": "A \"url\" is required.",
    "hint": "POST { \"url\": \"https://example.com\" }",
    "details": { "option": "url" }
  }
}
```

| HTTP status | Typical cause |
| --- | --- |
| `400` | Request JSON, ID, query, or an option is invalid. |
| `401` | Token missing or invalid. |
| `403` | Request fails the local host or origin check. |
| `404` | Route, report, run, or crawl data unavailable. A newer run can replace the retained result. |
| `405` | Method does not match the route. Inspect the `Allow` header. |
| `409` | Audit already running or a schedule for that domain already exists. |
| `413` | Start request body exceeds 2 MiB. |
| `415` | Start request content type is not JSON. |
| `422` | A schedule request contains well-formed JSON that does not match the expected fields or types. |
| `429` | Too many open progress streams. |
| `500` | Internal processing, persistence, or export failed. |

## Local monitoring

For `POST /api/schedules` or `PATCH /api/schedules/:scheduleId`, include `"alerts":{"scoreDrop":5,"affectedPages":3}` to enable either trigger. Send `"alerts":{}` to turn both off. Omitting the field on update preserves the setting. The schedule list returns each triggered run's `alert`, with thresholds, affected page count and examples, alongside `auditId` and `baselineId`.

For a saved crawl comparison with `against`, pass `urlMap` as a URL-encoded JSON array of up to 16 pairs (4,096 bytes). For example, `[["https://stage.example.org/shop/","https://example.org/catalog/"]]`. See [mapping and alert semantics](../../features/history-scheduling/#map-a-staging-crawl-to-production).
