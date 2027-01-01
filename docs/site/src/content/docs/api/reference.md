---
title: Local HTTP API reference
description: Look up Sonjoo HTTP API routes, request options, limits, status codes, and error responses for local audit integrations.
---

The local HTTP API serves `/api` on the Sonjoo dashboard's loopback listener. Send [the local token header](../authentication/) with each API request. `GET /api` lists the routes in the running build. `GET /api/info` reports the version, category IDs, and capabilities available on that machine.

## Routes

Path parameters begin with `:`. Substitute a URL-encoded value when making a request.

| Method | Path | Use |
| --- | --- | --- |
| `GET` | `/api` | List API methods, paths and [inventory column names](../evidence-and-exports/#match-inventory-columns-across-json-csv-and-excel). |
| `GET` | `/api/info` | Read version, rule count, category IDs and weights, runtime capabilities, and built-in `auditDefaults` (`maxPages`, `discoverSitemaps`, `measureCwv`). |
| `GET` | `/api/rules` | List rule identifiers and names for profile configuration. |
| `POST` | `/api/runs` | Start an audit. Returns `202` with `runId`, the initial `run` state, and `Location: /api/runs/current`. |
| `GET` | `/api/runs/current` | Get the active run, or `{ "run": null }` when idle. |
| `DELETE` | `/api/runs/current` | Request cancellation. Returns `202` if active or `204` if idle. An optional `runId` guards against cancelling another run (`409` on mismatch). |
| `GET` | `/api/runs/:runId` | Read the state of the current or most recent run. |
| `GET` | `/api/runs/:runId/result` | Read the report envelope for a retained run. Findings are aggregated per rule. |
| `GET` | `/api/runs/:runId/rules/:ruleId/pages` | Page through per-URL evidence for one rule on a retained run. |
| `GET` | `/api/runs/:runId/export` | Download a retained report or an individual issue. |
| `POST` | `/api/runs/:runId/export` | Download a branded HTML or PDF report or preview a retained report for Google Sheets. |
| `GET` | `/api/runs/:runId/crawl` | Browse a retained crawl's URLs or export its inventory. |
| `POST` | `/api/runs/:runId/crawl` | Review text with a site dictionary and editorial exclusions. |
| `POST` | `/api/runs/:runId/save` | Save a retained result that is still unsaved and return its `auditId`. |
| `GET` | `/api/events` | Stream progress via server-sent events. |
| `GET` | `/api/audits` | Return an array of saved audit summaries, newest first. Supports `domain`, `status`, `limit`, `offset`, and `includeValidation=false`. |
| `GET` | `/api/audits/:id` | Read a saved report envelope by `auditId`. Findings are aggregated per rule. |
| `DELETE` | `/api/audits/:id` | Delete a saved audit and its stored report. Returns `204`. |
| `POST` | `/api/database/clear` | Clear all saved audits, comparisons, crawl schedules, and the retained report. Send `{"confirm":true}` as JSON. Returns `204` on success or `409` while an audit is running. |
| `GET` | `/api/audits/:id/rules/:ruleId/pages` | Page through per-URL evidence for one rule on a saved audit. |
| `GET` | `/api/audits/:id/export` | Download a saved report or an individual issue. |
| `POST` | `/api/audits/:id/export` | Download a branded HTML or PDF report or preview a saved report for Google Sheets. |
| `GET` | `/api/audits/:id/captures` | List private artifacts for an exact `url`, read an `item`, download it with `download=1` or stream the archive with `export=warc` or `export=wacz`. Use `replay=1` for saved pages, optionally with `url` for page resources and `offset` for pagination. Read a WARC resource by `resource` ID. |
| `DELETE` | `/api/audits/:id/captures` | Delete all private captures for this audit. |
| `POST` | `/api/search-console` | [Manage the Google Search Console session](../evidence-and-exports/#google-search-console). |
| `GET` | `/api/runs/:runId/search-console` | Read Search Console results for a retained run. |
| `GET` | `/api/audits/:id/search-console` | Read Search Console results for a saved audit. |
| `POST` | `/api/audits/:id/search-console` | [Save Search Analytics or URL Inspection evidence](../evidence-and-exports/#google-search-console). |
| `POST` | `/api/audits/:id/evidence` | Attach a local CSV or URL list to a saved inventory. |
| `GET` | `/api/audits/:id/evidence` | [Filter, compare and export URL observations](../evidence-and-exports/#local-url-evidence). |
| `GET` | `/api/audits/:id/crawl` | Browse or export a saved crawl's URLs, or compare saved crawls. Use `view=link-ideas` for internal link suggestions. Add `queries=1` for saved Search Console evidence or `export=csv` for the ranked selection. |
| `POST` | `/api/audits/:id/crawl` | Review text with a site dictionary and editorial exclusions. |
| `GET` | `/api/audits/:id/crawl-metrics` | Read [crawl metrics](../runs-and-findings/#compare-saved-evidence-by-url) for up to ten same-site audits ending at this saved audit, oldest first. |
| `GET` | `/api/audits/:id/validation` | Preview a scoped fix recheck or list recent validations for the original audit. |
| `POST` | `/api/audits/:id/validation` | Start a fix validation with a recorded `ruleId`, `url`, or both. |
| `GET` | `/api/audits/:id/compare` | Compare reports. Use `against=<auditId>` to choose the baseline. |
| `GET` | `/api/domains` | List audited domains with current scores and recent movement. |
| `GET` | `/api/domains/:domain/trend` | Read failed checks, warnings, pages audited and score history in chronological order. |
| `GET` | `/api/profiles` | List named crawl profiles. Use `url` to select one exact website origin. |
| `POST` | `/api/profiles` | Create a named crawl profile. |
| `GET` | `/api/profiles/:id` | Read a saved crawl profile. |
| `PATCH` | `/api/profiles/:id` | Update a saved crawl profile. |
| `DELETE` | `/api/profiles/:id` | Remove a saved crawl profile. |
| `POST` | `/api/sheets` | Manage Google Sheets access and confirm uploads from audit or log previews. |
| `POST` | `/api/logs` | [Import local access logs](../../features/log-import/), poll status, cancel, inspect [crawler activity](../../features/log-activity/#crawler-activity), manage [URL datasets and coverage](../../features/log-activity/#url-datasets-and-coverage) or delete a log project. |
| `POST` | `/api/robots/compare` | [Compare two local robots.txt policies](#local-robotstxt-comparison) for a URL without fetching it. |
| `POST` | `/api/project-notes` | Read a checklist with `domain` and an empty `url`, or a target with the page URL. To save, include the returned `revision` and `data` (up to 500 tasks or a 180-character phrase). A stale revision cannot overwrite a newer edit. |
| `POST` | `/api/measurements` | Request optional measurements. Explicit actions only. See [measurement options](../evidence-and-exports/#optional-measurements). |
| `POST` | `/api/landing-pages/preview` | Provide `url`, `sourceAuditId` and up to 500 `urls`. Returns normalized addresses in order, or `null` for excluded entries. No network requests. Robots checks run during the crawl. |
| `POST` | `/api/markup` | Check required and recommended fields on one proposed Schema.org JSON-LD entity locally. |
| `POST` | `/api/draft` | Analyze unsaved `text` locally with `language` set to `en`, `fa` or `und`. Returns word counts, phrase groups and applicable checks. |
| `POST` | `/api/crux` | Send a public page `url` without its query or fragment and a `device` (`PHONE`, `DESKTOP` or `TABLET`) to Google using `SONJOO_CRUX_API_KEY`. Returns field data at p75 or `scope: no-data`. Only `fallback: true` permits a second lookup for the origin when page data is absent. |
| `POST` | `/api/extraction/preview` | Test one rule on sample HTML or an authorized same-origin URL. |
| `GET` | `/api/schedules` | List local crawl schedules and recent outcomes. |
| `POST` | `/api/schedules` | Schedule from a saved completed website report. Send `auditId` and `intervalHours` of `24` or `168`. For a [single-page monitor](../../features/history-scheduling/#monitor-a-single-page), add `monitorMinutes` (15–720). Returns `201` with `{ "created": true }`. |
| `PATCH` | `/api/schedules/:scheduleId` | Update `enabled`, `intervalHours`, `monitorMinutes` or the crawl profile binding. |

The rule-pages routes return `{ "total": number, "pages": [...] }`. Each row includes `pageUrl`, `status`, `score`, `message`, `details`, `advisory`, and `notMeasured`. Rows also include `scoringRole` and `reason` when recorded. Pagination defaults to `limit=100` and `offset=0`. Use `status=issues` to select recorded warnings and failures outside the advisory results. Omitting that filter includes diagnostic, advisory and unmeasured rows. Other `status` values leave the results unfiltered, and the HTTP routes ignore `url`. For an exact URL filter on per-rule evidence, use [MCP `get_rule_pages`](../../features/mcp-agent-skills/#mcp-tool-capabilities).

## Scoring model fields

Check which scoring model produced a result before comparing reports. [Find the version field for each response](../evidence-and-exports/#scoring-model-fields) or [filter the crawl inventory](../evidence-and-exports/#crawl-inventory-filters).

## Local URL evidence

Attach a URL list or CSV to a saved audit. [Import URL evidence and compare matched rows](../evidence-and-exports/#local-url-evidence).

## Google Search Console

Use a local CSV or a verified property to add search data. [See the request bodies for Search Analytics and URL Inspection](../evidence-and-exports/#google-search-console).

## Match inventory columns across JSON, CSV and Excel

Use the field mapping returned by `GET /api` to [match spreadsheet headers to JSON keys](../evidence-and-exports/#match-inventory-columns-across-json-csv-and-excel).

## Professional downloads

Choose the saved or retained report route to [download client HTML, a PDF or a workbook, or preview a Google Sheets export](../evidence-and-exports/#professional-downloads).

## Start request options

Send a JSON object of up to 2 MiB using `Content-Type: application/json`. The simplest body is `{ "url": "https://example.com", "save": false }`. To nest options, use `{ "url": "https://example.com", "options": { "save": false } }`. When `options` is an object, the server reads run options from that object. The `url` stays at the top level unless a URL list provides the entry.

| JSON field | Meaning and default |
| --- | --- |
| `url` | Absolute HTTP(S) URL without credentials, up to 2,048 bytes. Required unless using `urlList`. |
| `landingPages` | Optional map of up to 1,000 same-origin URLs to source arrays, e.g. `{"https://example.org/page":["gsc","ga4"]}`. Linked crawls only. These URLs share the page budget and require robots checks. |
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
| `mobile`, `simulateInteraction` | Mobile parity compares desktop and mobile renders. Interaction simulation is single-page only. Both default to `false`. |
| `mobileBudget` | A positive integer (default `25`, maximum `4294967295`) or `"all"`. Applies to mobile-enabled crawls. See `coverage.mobile` for attempts, usable captures, failures and skipped pages. |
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
| 400 | Request JSON, ID, query, or an option is invalid. |
| 401 | Token missing or invalid. |
| 403 | Request fails the local host or origin check. |
| 404 | Route, report, run, or crawl data unavailable. A newer run can replace the retained result. |
| 405 | Method does not match the route. Inspect the `Allow` header. |
| 409 | Audit already running or a schedule for that domain already exists. |
| 413 | Start request body exceeds 2 MiB. |
| 415 | Start request content type is not JSON. |
| 422 | A schedule request contains well-formed JSON that does not match the expected fields or types. |
| 429 | Too many open progress streams. |
| 500 | Internal processing, persistence, or export failed. |

## Local monitoring

For `POST /api/schedules` or `PATCH /api/schedules/:scheduleId`, include `"alerts":{"scoreDrop":5,"affectedPages":3}` to enable either trigger. Send `"alerts":{}` to turn both off. Omitting the field on update preserves the setting. The schedule list returns each triggered run's `alert`, with thresholds, affected page count and examples, alongside `auditId` and `baselineId`.

For a saved crawl comparison with `against`, pass `urlMap` as a URL-encoded JSON array of up to 16 pairs (4,096 bytes). For example, `[["https://stage.example.org/shop/","https://example.org/catalog/"]]`. See [mapping and alert semantics](../../features/history-scheduling/#map-a-staging-crawl-to-production).
