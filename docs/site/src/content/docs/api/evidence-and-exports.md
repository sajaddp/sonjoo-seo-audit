---
title: Audit evidence and exports via HTTP
description: Use the local Sonjoo API to read scores, add URL and Search Console data, and export reports, crawl inventories and sitemaps.
---

Use the [local API token](../authentication/) for every request. Choose the [route](../reference/#routes) for your report. A retained run uses its `runId` and a saved audit uses its `auditId`. The examples below use `:id` for the saved audit ID.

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

## Crawl inventory filters

Crawl inventory routes default to `limit=25` and `offset=0`. Filter rows with `status`, `indexability`, `canonical`, `path`, `source` or `orphans=true`. Additional filters include `statusClass`, `canonicalState`, `measurement`, `titleState`, `descriptionState`, `h1State`, `contentType`, `maxDepth` and `minInlinks`. Use `q` to search, `sort` and `order` to change the order, or `url` to read one URL and its links. Add `view=detail` to its request for captured evidence and paginated findings and links. Set `export` to `inventory`, `urls` or `broken-inlinks` for a CSV download. Compare saved crawls with `against=<auditId>`. [Inventory query examples](../runs-and-findings/#query-the-page-inventory) · [URL detail options](../runs-and-findings/#inspect-one-url)

For a saved audit or retained run, add `export=sitemap` or `export=image-sitemap` to the crawl inventory route to download a ZIP of [verified URLs and coverage](../../features/crawling/#generate-local-sitemaps). Filters select rows across pages. Repeat `exclude` to omit additional paths, for example `?export=sitemap&exclude=/private/**`.

Use `source=sitemap` for sitemap discoveries and `source=javascript` for links made crawlable by rendering. `coverage.discovery` reports eligible, measured, and unmeasured URL counts overall and by discovery source. A URL may appear in multiple source counts.

Add `view=architecture` to get a bounded view of the recorded internal link graph, including folder and depth groups, structural issue counts, and the incoming and outgoing links of an optional focused URL. A node can include `firstDiscovery.source` and `firstDiscovery.parent`. If a recorded parent falls outside the window, `outsideWindow` replaces its address. Missing discovery data means the parent is unknown. [Architecture queries](../runs-and-findings/#explore-site-architecture)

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

Set `"includeQueries": true` in the Google `searchConsole` object or the `analytics` action to request query and page pairs for the same verified property and period. The default is off. Requests use final Web data in batches of 1,000 up to 20,000 rows per dimension set. Set `requestLimit` (1–120, API default 120) to cap calls per attempt. A failed request saves no partial report. Retry with identical settings during the same OAuth session to reuse completed batches. Starting a different selection replaces that checkpoint.

With queries enabled, add `"includeDevices": true` to fetch separate query, page and device rows. The optional `"compare": {"start":"2025-12-01","end":"2025-12-31"}` must end before the selected period. It requests earlier query and page pairs plus separate query totals for both periods. Only query totals use property aggregation. All other requests use page aggregation.

Read `performance.queries` from the saved or retained Search Console endpoint. `byQuery` maps each query to distinct landing URLs with positive impressions and their `clicks`, `impressions`, `ctr` (ratio) and `position`. `titles` maps URLs to recorded audit titles or `null`. `truncated` indicates that the query row limit was reached. Google can omit queries even below the limit. Use the independent page rows for totals. Search terms are excluded from audit exports.

Optional `devices` groups pairs by device (empty key for unknown). Check `devicesTruncated` before comparing. Optional `comparison` contains `period`, property-level `totals` and `previousTotals` keyed by query, `previousRows` keyed by query and page, and `truncated`. Missing keys do not imply zero.

On the audit crawl endpoint, `view=search-repairs` adds `performance.repairs` when complete findings are available. Each rule maps to indices in the same response’s matched page rows. Count shared indices once per repair. For `view=search-content&url=...`, supply an exact URL to read its recorded visible text, headings and sampling flags. Without a recorded sample the response is an empty object.

For a local internal link search use `view=search-links`, `url` (the inventory destination) and `phrase` (up to 512 characters from the selected query). The response indicates whether the destination is `eligible` (recorded as indexable). For eligible destinations, `matches` maps up to 100 other indexable source URLs to a case-insensitive whole-phrase match with `before`, `anchor`, `after`, `partial` and `linked`. Check `truncated` and the number of pages sampled. An unrecorded link may still exist outside the crawl.

For a local preview, send the following to `POST /api/audits/:id/search-console` with a verified property and up to 100 URLs. The response includes `pages` keyed by eligible URL, the `excluded` list and the remaining `requests` count. Each page contains the latest saved inspection values for this property or `null` if pending. Google receives no preview requests.

```json
{"action":"inspectionPreview","property":"sc-domain:example.com","urls":["https://example.com/products"]}
```

To request the indexed version of one saved inventory URL, submit its exact address. Google receives the full address, including any query string. The result is a saved snapshot with its own lookup time. The operation does not run a live test.

```json
{"action":"inspect","property":"sc-domain:example.com","url":"https://example.com/products"}
```

A successful inspection returns the saved batch ID and `values` in this order — verdict, coverage, indexing state, Google-selected canonical, last crawl and lookup time. For a batch set `pendingOnly: true` to reuse completed snapshots, including unavailable index data. A reused response has `retained: true` and `values`. Stop on HTTP 429 and resume with a fresh preview after the quota resets.

## Match inventory columns across JSON, CSV and Excel

Read `inventoryExport` from `GET /api` to import the same fields into a dashboard from any of the three formats. Its `sheet` names the Excel worksheet. Each entry in `columns` pairs a JSON row key and CSV header (`key`) with its Excel heading (`xlsxHeader`) in export order. For example, `wordCount` appears as **Word count** in Excel.

To map an Excel column with the [Node.js request helper](../quickstart/#nodejs), read `inventoryExport` from `await request('/api')`. On the worksheet named by `inventoryExport.sheet`, look up the heading with `inventoryExport.columns.find(column => column.xlsxHeader === 'Word count')?.key`. The result is `wordCount`. An unknown heading returns `undefined`.

Apply the same filters and sort to the saved or retained crawl route. Page through JSON `rows` with `offset` and `limit`. Both `?export=inventory` (CSV) and `?export=inventory&format=xlsx` (Excel) include all matching rows.

Treat missing measurements as unknown. JSON can omit fields or return null. Spreadsheets use blank cells and join lists such as discovery sources with commas. CSV protects formula-like text with a leading apostrophe, and Excel redacts recognized secrets. Custom extractions follow the standard columns in CSV and use a separate **Custom extraction** sheet in Excel.

## Professional downloads

- Use `GET /api/audits/:id/export?format=repairs` or `GET /api/runs/:runId/export?format=repairs` for the editable Excel repair tracker. Workbook edits stay in the file. This format requires the full audit.
- Use `GET /api/audits/:id/export?format=xlsx`, `format=client-html` or `format=pdf` for the whole report. The client HTML download ends in `-client.html` and contains the standalone document Sonjoo prints for PDF. Use `format=html` for the detailed technical report. For a retained report use `/api/runs/:runId/export` with the same query. The same routes also support `markdown`, `json`, `json.gz` and `llm`. The `json.gz` response is gzip-compressed JSON.
- To preview a full report for Google Sheets, send `POST` to the saved or retained export route with `format=sheets` and `{"title":"Site audit"}` (1–120 characters). The response includes the target, audit time, tabs, row counts and a single-use `id`. Only the latest preview across audits and logs is valid for up to five minutes.
- Use `POST /api/sheets` with `{"action":"status"}` to check the connection. [Connect in the dashboard](../../features/dashboard-reports/#send-an-audit-to-google-sheets) or send `action: connect` with the Desktop client’s `installed` object and open the returned `authorizationUrl`. After reviewing the preview, send `{"action":"upload","id":"<preview-id>","confirm":true}`. The response includes the new spreadsheet’s `url`. Use `{"action":"disconnect"}` to revoke access.
- Add `&ruleId=core-title-present` to an XLSX or PDF export to download an individual issue. Use the same parameter with an advisory rule ID to download its recorded observations, including measured and unmeasured rows. Scored issue exports list affected URLs and suggested fixes. Exports label sampled evidence when individual page results are unavailable.
- Use `GET /api/audits/:id/crawl?export=inventory&format=xlsx&statusClass=2xx`, or the retained crawl route, to export the current selection. The same filters, search and sort apply to all matching rows regardless of pagination. Use `format=pdf` for a printable inventory with the primary page columns.
- Send `POST` to the report export route with `format=client-html` or `format=pdf` and an `application/json` body for optional report branding. `agency` and `client` are plain text names of up to 100 characters. `logo` is a base64-encoded static PNG of up to 256 KiB and 2048 × 2048 pixels. Set `whiteLabel` to `true` to omit product branding from the report. The optional `sections` array accepts `findings`, `categories`, `advisory`, `coverageChart`, `coverageTable`, `outcomesChart`, `outcomesTable`, `httpChart`, `httpTable`, `indexabilityChart`, `indexabilityTable`, `incomingChart`, `incomingTable`, `referrersChart` and `referrersTable`. Pass Pages filters in the query string (for example `&statusClass=2xx`) to limit HTTP status, indexability, followed incoming occurrences and distinct referring pages. These sections include all matching URLs regardless of pagination. The remaining sections keep the full audit scope. Omitting the array keeps the original findings, categories and advisory sections. Charts and their tables are opt-in. An empty array is invalid. Summary, scope and coverage remain in the report. The optional `narrative` field accepts up to 3,000 characters of plain text for the author notes. The dashboard checks citation values and effort estimates locally. Direct API callers must verify their own claims. The body applies to this download only.

Downloads use recorded data and are generated locally. PDFs require supported local Chromium. The server returns `503` if Chromium is unavailable and `429` if two professional downloads are already active or another PDF is being rendered. The new formats omit private configuration and redact recognized secrets in recorded evidence. Use the existing JSON export for raw analysis inside a trusted environment. [Dashboard reporting formats](../../features/dashboard-reports/#choose-a-report-format)

## Google access

Core audits, local Lighthouse and Search Console CSV imports need no Google account. In the [Google Cloud API Library](https://console.cloud.google.com/apis/library), select the project that owns your credentials and enable only the services you use.

| Task | Enable in Google Cloud | Give Sonjoo |
| --- | --- | --- |
| [Search performance and URL Inspection](../../features/dashboard-reports/#google-search-console) | Google Search Console API | Desktop OAuth JSON and read-only access to the site |
| [Organic landing pages](../../features/dashboard-reports/#google-analytics-4) | Google Analytics Data API | Desktop OAuth JSON, read-only access and the numeric GA4 property ID |
| [Create an audit workbook](../../features/dashboard-reports/#send-an-audit-to-google-sheets) or [export logs](../../features/log-import/#optional-google-sheets-export) | Google Drive API | Desktop OAuth JSON and permission for files the app creates (`drive.file`) |
| [Append scheduled results](#scheduled-looker-studio-delivery) | Google Sheets API | Separate offline authorization and a destination spreadsheet ID |
| [Remote lab test](../../features/accessibility-performance-rendering/#choose-a-performance-source) | PageSpeed Insights API | `SONJOO_PSI_API_KEY` |
| [Real-user performance](../../features/accessibility-performance-rendering/#choose-a-performance-source) | Chrome UX Report API | `SONJOO_CRUX_API_KEY` |

For interactive connections, choose **Google Auth Platform → Clients → Create client → Desktop app** or reuse a Desktop client JSON from the same project. Sign in separately for each permission. If the external app is in testing, add the account under **Audience → Test users**. Google can revoke multiple grants for the same project when you disconnect.

For PageSpeed and CrUX, create a key under [Credentials](https://console.cloud.google.com/apis/credentials). Restrict it to the APIs you use. One key restricted to both APIs can supply both variables. Set them in the process that launches Sonjoo and restart it. Keep the JSON, keys and tokens outside your repository and readable only by your user.

## Optional measurements

Only request external data for URLs you can share with the provider. These lookups are independent of audit scores. For providers that require environment variables, configure them before starting Sonjoo. AI review also accepts a session key in Settings. Never put secrets in report links, CSV files or the repository.

Use authenticated `POST /api/measurements` with a JSON body. Run one action per request. A provider error or a missing measurement does not mean zero.

| Action | Setup and scope |
| --- | --- |
| `connect`, `status`, `disconnect`, `analytics` | Enable the Google Analytics Data API. Choose a Desktop OAuth client in **Pages → Performance, Google data and local files → Google Analytics 4** and authorize read-only access. Specify the numeric `property` and inclusive `start` and `end` dates in YYYY-MM-DD format. Google receives the property and period. Use `offset` in steps of 1,000 from 0 to 19,000. The session is separate from Search Console. |
| `prompt-connect` | Supply `provider` (`ollama`, `lmstudio`, `openai`, `gemini` or `anthropic`) and an optional `apiKey` in the request body. Retrieves model names without submitting samples. External providers use a server key if the field is blank. Returns a `connectionId` and `models`. |
| `prompt-accounts`, `prompt-connect` with `provider: "chatgpt"` | The first action returns the number of registered ChatGPT accounts. To connect, pass a zero-based `account` or `null` for a new registration. Open the returned `authorizationUrl` in the browser. After loopback sign-in, read `prompt-status` for the connection and model list. No API key is used. |
| `prompt-connect` with `provider: "chatgpt"` and `accessToken` | Send a short-lived OAuth access token in the request body instead of `account`. Sonjoo verifies the OpenAI signature, issuer, audience, expiry and plan scopes before listing models. No refresh token is accepted. Use `provider: "openai"` with `apiKey` for separate API billing. |
| `prompt-select` | Supply `connectionId`, a listed `model` and, for API key providers, `ratePerMillion` in whole US dollars. |
| `prompt-status`, `prompt-disconnect` | Read or clear the in-memory connection shared by this running server. The key is never returned. |
| `prompt` | Include `connectionId` to use the selected provider, model and rate. [Optional content review](../../ai/review-reports/#review-page-text-in-sonjoo) requires explicit enablement, selected page samples and a bounded plan. External models require per-batch consent. ChatGPT requires its active connection ID. Set `ratePerMillion` and `costCents` to zero for ChatGPT and local providers. Preview without model access by adding `promptSource=body&limit=10` or `promptSource=extract:NAME&limit=10` to the filtered crawl inventory route. |
| `backlinks` | Set `SONJOO_MAJESTIC_KEY`. Majestic Fresh receives up to 50 reviewed public `urls` and charges API units. Review the returned URL metrics before importing. You can also import provider CSV files offline. |
| `rank` | Set `SONJOO_SERPAPI_KEY`. Each check sends a `keyword`, `location` and `device` to SerpApi. Sonjoo matches the host of `url` against the first organic results page. A site outside that range has no known position. |
| `psi` | Enable PageSpeed Insights and set `SONJOO_PSI_API_KEY`. Google receives the full public URL, including its query. Requests consume quota. |
| `local-check`, `local` | Check the local runtime, then run Lighthouse on a selected page. See setup below. |
| `reporting` | Select a scheduled audit and configure the Google Sheets destination below. |

For lab runs, supply the saved `audit` ID, a measured `url` from its inventory and `device` set to `mobile` or `desktop`. The dashboard runs up to five local URLs or 50 confirmed PageSpeed URLs sequentially. Results are cached for one hour in this tab, up to 50 entries. Use **Clear cached results** to remove them. CrUX uses the separate `/api/crux` route and `SONJOO_CRUX_API_KEY`. Its field data excludes queries and can fall back to origin data. URL details and Performance share a separate in-memory cache for up to 100 CrUX requests per tab for one hour. **Clear cached results** also empties this cache.

### Local Lighthouse

Install Chromium and Node.js 24. Install the optional packages in a trusted directory outside the site being audited. For example, on macOS or Linux, start Sonjoo from the same shell after running these commands.

```sh
export SONJOO_LIGHTHOUSE_ROOT="$HOME/.sonjoo-lighthouse"
npm install --prefix "$SONJOO_LIGHTHOUSE_ROOT" --ignore-scripts lighthouse@13 puppeteer-core@26
```

Open **Pages → Performance, Google data and local files → Performance lab and field data**, choose **Local Lighthouse** and click **Check local runner**. Choose measured public pages on the audit origin. Document navigation is limited to the selected URL and its recorded, unredacted redirect hops. Only same-origin GET requests are served through Sonjoo's restricted fetcher. A run allows up to 200 requests and 90 seconds per URL. Blocked requests, including third-party assets, can change timings and scores. Inspect the evidence before comparing with remote results.

### Scheduled Looker Studio delivery

A [manual export](../../features/dashboard-reports/#send-an-audit-to-google-sheets) creates a new file through Drive. Scheduled delivery uses the Sheets API to append rows to an existing spreadsheet you can edit. The Desktop JSON does not contain a refresh token.

1. Enable the Google Sheets API. Use a dedicated account with access only to the destination spreadsheet. Use the [offline OAuth flow for desktop apps](https://developers.google.com/identity/protocols/oauth2/native-app) with the `https://www.googleapis.com/auth/spreadsheets` scope. The refresh token must belong to the same client ID and secret. Set `SONJOO_LOOKER_CLIENT_ID`, `SONJOO_LOOKER_CLIENT_SECRET` and `SONJOO_LOOKER_REFRESH_TOKEN` on the machine that runs the dashboard.
2. Create a tab named `Sonjoo` with these headers in columns A through J, in order. Connect Looker Studio to this tab using the Google Sheets connector.

   ```text
   auditId,date,scope,measured,attempted,completionState,scoringVersion,score,failed,warnings
   ```

3. [Schedule a saved crawl](../../features/history-scheduling/#schedule-a-recurring-website-crawl). In **Schedule this crawl → Looker Studio · scheduled delivery**, enter the spreadsheet ID, select score or issue counts or both, and choose **Authorize scheduled uploads**. The first seven fields always accompany a delivery. Unselected fields and unavailable comparable scores stay blank.
4. Keep Sonjoo running for scheduled crawls. Each successful scheduled save triggers a row append. **Check delivery** shows the last status. Delivery errors leave the audit intact. Looker Studio refreshes according to its own data freshness settings. Use **Stop uploads** to disable future deliveries and revoke the OAuth grant at Google if no longer needed.
