# Crawl investigation

## Exclude individual links

Set `crawler.exclude_link_selectors = ["nav", "footer", "a.filter"]` in TOML or
enter one CSS selector per line in the profile's URL filters. A match on the
anchor itself or any ancestor skips that occurrence before deduplication in
HTTP and rendered discovery. Other occurrences, canonical links, seeds and
sitemaps remain eligible under the normal URL and robots rules. This does
not change the HTML inspected for SEO checks. Use up to 32 selectors of 512
bytes each. The report's `extras.linkExclusions` retains the active rules,
occurrence count and up to 25 examples across documents. Reanalysis uses
the selectors recorded during collection. A nonzero `missingRenderedPages`
means that some rendered HTML was unavailable and the count is partial.

## Trailing slash variants

Enable `crawler.check_slash_variants = true` to compare the first eight
extensionless, non-root paths without query strings. The report reuses
observations before trying one same-origin request per missing form under
the public crawl policy (12 seconds total, no redirect following). Staging,
explicit lists, simulated robots policies, network profiles and saved
analysis use observations only. Redirect and canonical query strings are
compared before redaction. Invalid or conflicting canonical targets cannot
establish agreement. See `extras.slashVariants` for
statuses, redirect targets, canonicals and primary text fingerprints. An
exact match of at least 80 characters suggests duplication. A detected
challenge makes the comparison unverified. The existing
link consistency rule still describes only links.

## Optional official AMP diagnostics

Install Node.js and download a trusted copy of the [official validator bundle](https://cdn.ampproject.org/v0/validator_wasm.js).
Set the process environment variable `SONJOO_AMP_VALIDATOR` to its absolute
path. This file is executable code. Keep it outside untrusted projects.
The AMP pairing rule validates observed AMP HTML locally without running
page scripts or sending HTML elsewhere. Diagnostics include the validator
and spec revisions, URL, line, column and the first 25 messages. A missing
runtime, timeout or document larger than 4 MiB leaves validation unavailable.
These advisory results never change scoring. **Official AMP validation** in
the report shows up to 25 observations across paired and standalone AMP
documents. Failures take priority over passing samples. The count and
sample are also available under `extras.ampValidation` in JSON.

## Crawler response simulations

Set `crawler.compare_crawler_responses = true` and optionally
`crawler.comparison_agents = ["Googlebot", "Applebot"]`. An empty list
selects all registered profiles. The browser baseline and crawler requests
share limits of two pages, 24 requests and 12 seconds. Inspect Crawler
diagnostics for timestamped HTTP hops. Query values are omitted from
displayed URLs. A changed User-Agent header cannot verify a bot's identity.
A simulated robots policy disables additional diagnostic requests. A redirect carrying
Retry-After stops the comparison and further probes on the host. When the
crawl exhausts a host's retries or abandons a host, both crawler comparisons
and additional slash requests are skipped.

Challenge signals distinguish shared, browser-only, crawler-only and
inconclusive observations. No challenge is solved. Initial HTML comparisons
skip redirect chains and incomplete observations, filter common timestamp
and rotating banner markup, and show up to five examples in each direction.
Differences are evidence to investigate, not proof of intent.

## Pick an extraction rule

In a profile, add a CSS or XPath rule and open **Test rule**. Choose **Pick
from sample** or **Pick from URL**. URL previews use the original or rendered
source selected in Advanced options. The preview shows up to 300 selectable
text elements, without running page scripts in the dashboard. Select one to
populate the expression and preview up to 100 matches. The first test uses
the same document you saw. The local dashboard holds up to four URL samples
in memory, each for one selection or two minutes. If a sample expires, choose
**Pick from URL** again. Edit the expression and choose **Preview URL** for
a fresh fetch. Choose whether to retain multiple matches and save the profile.

## Explore and share directories

In Site Architecture, choose **Sunburst** to explore the current filtered
window (36 URLs per page). Each URL has equal weight. Select a folder or use
the equivalent list, then browse the matching table. Reset returns to the
window root. SVG and standalone HTML exports include the selected map,
focus, scope and filters. HTML supports offline zoom and keyboard inspection.
Use **Fit map** after zooming. Expand the URL and link list to see full
addresses and recorded links within the export scope.
These files contain URLs and may include private search terms.

## Archive a crawl

Enable private page evidence and HTTP responses for WARC export on a saved
crawl. Under URL details → Private captures, choose **Export crawl WACZ**.
The package includes independent gzip WARC records, a sorted CDX index,
a page list, times and SHA-256 integrity metadata. It contains only retained
HTTP captures. Treat exports as sensitive and disable networking and scripts
in external viewers. Deleting a capture does not delete downloaded copies.

## Replay an archived crawl

Choose **Replay crawl** in Reports or Private captures. **All pages** lists
each captured URL once, including URLs with only a rendered DOM or
screenshot. The preview prefers a saved desktop DOM. When several versions
are available, use **Page source** to switch between the desktop DOM,
mobile DOM and original HTML. Follow links inside the archive or return
with **Back**. If a link points to a redirect destination, replay can open
the page retained under its earlier address. Site scripts and styles are
disabled. Open **Desktop screenshot** or **Mobile screenshot** to check
the captured appearance.
The preview uses the first 100 capture records for a URL. Expand **Captured
files and gaps** to page through other resources and see missing records.
No live request fills a missing capture.

### Optional Chrome UX Report

Enable the Chrome UX Report API for your project and set `SONJOO_CRUX_API_KEY` in the environment before launching Sonjoo. In Pages, inspect a public URL and open **CrUX · real-user p75**. Requesting data sends the displayed URL (without query or fragment) and device to Google. Leave origin fallback off to restrict results to that URL. The period describes field data, not a local Chromium run. Responses stay in the current tab cache for up to one hour. Missing data does not affect scores.

### Detailed JSON size check

Run `python3 tests/fixtures/sites.py --port 19875`, then `sonjoo audit http://127.0.0.1:19875/inventory --crawl -m 5 --no-discover-sitemaps --no-save --no-render --format json -o inventory.json`. Results vary with timestamps, timings and rule revisions.

For one four-page capture, the indented file used 874,705 bytes. Removing only formatting whitespace from that same document gave 550,403 bytes (37.1% smaller). Parsing both produced identical values, including all 1,608 rule results with page URLs. In compact JSON the categories accounted for 499,025 bytes, the summary for 26,371 and extras for 22,794. Repeated rule IDs link evidence to individual pages. The two queue projections serve distinct report consumers. Keeping both avoids requiring a lookup table or changing report fields. The JSON writers now omit indentation. This measures serialization size only.
