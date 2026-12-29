# First-visit review

The eight scripted journeys below passed 84 checks in Chromium. They exercise a
local storefront with five measured pages, one blocked URL, missing metadata
and broken links. The first two start with an empty workspace. The others start
with a saved crawl. The model endpoint is simulated. No live AI account or
customer data is required.

| Journey | What to verify after the review | Checks passed |
| --- | --- | ---: |
| Correct a single-page audit | Enter an FTP address. The error stays until the address is corrected. Run the audit and identify the broken image repair. | 7 |
| Try a crawl before saving | Limit the crawl to three pages, turn off saving and check the expiry notice. Save the result and reload it. | 6 |
| Investigate the first repair | Distinguish partial coverage from health. Trace two broken targets to three referring pages and inspect the HTTP evidence. | 10 |
| Inspect a page on a phone | At 390 px, filter for `/coffee`, open the URL and close it. The filter, row and keyboard focus survive. | 9 |
| Return by keyboard | Bookmark a report, reload and find it by site in Bookmarks. Escape returns focus to the opener. Reopen the same report. | 9 |
| Search in Persian | Switch to dark mode and Persian, search locally, try disconnected AI and return to the results. Read the passing, missing and HTTP 410 evidence in RTL. | 18 |
| Export for an assistant | Check the privacy notice, download the current audit and copy the suggested prompt. No model connection or upload occurs. | 10 |
| Ask a follow-up | Connect a simulated LM Studio model, open a saved report, verify the cited link, ask a second question and clear the conversation. | 15 |

Focused regressions in `workspace.mjs`, `dashboard.mjs` and `actionable.mjs`
also cover invalid limits, bookmark removal, stale filters, browser history,
external consent, safe citation links and unsent drafts. Keep local queries
out of shared URLs and model requests.
