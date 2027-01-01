---
title: Website crawling and crawl management
description: Choose a page audit, a bounded linked crawl, a fixed URL list, or a resumable snapshot. Understand crawl scope, pacing, and coverage.
---

Sonjoo can measure one HTTP(S) page, discover linked pages on a site, or audit a list you supply. Choose the input based on which URLs you need to verify and whether you need to resume fetching later. Run crawls only where you have authorization.

## Choose the crawl input

| Mode | What Sonjoo measures | How to use it |
| --- | --- | --- |
| Single page | The entry page, with the network evidence required by enabled rules. Use this to check a known URL or a representative template. | Select **Single page** in the dashboard, or run `sonjoo audit https://example.com/` in the CLI. |
| Linked website crawl | Eligible pages discovered from the entry page, up to the crawl limits. Use this for internal links, duplicate content, and other site-wide checks. | Select **Website crawl** in the dashboard, or pass `--crawl` with `sonjoo audit`. |
| XML sitemap | Only eligible URLs in the supplied XML document or its indexed sitemaps. | Select **XML sitemap** or run `sonjoo audit https://example.com/products.xml --sitemap --max-pages 100`. |
| Fixed URL list | Only the supplied page candidates. Use it for release test URLs, a migration sample, or a prepared inventory. | Select **URL list** in the dashboard and paste URLs or import a CSV. With the HTTP API, send `urlList` and optionally `listFormat: "csv"` to `POST /api/runs`. |
| Stored crawl | Fetched snapshots that can be resumed or analyzed in a separate run. Use this when collection can be interrupted or the same content needs to be evaluated again. | Run `sonjoo crawl <url>`; then use `sonjoo crawl --resume <crawl-id>` or `sonjoo analyze <crawl-id>`. |

List mode accepts up to 1,000 input rows. In plain text, put one URL on each nonblank line. In CSV, supply a column titled `url` or put URLs in the first column. Sonjoo reports invalid rows, strips URL fragments, and deduplicates inputs. The crawler can also merge seeds that differ only by dropped query parameters. The first valid URL is the entry URL. For a list spanning multiple origins, the default crawl policy checks `robots.txt` for each submitted origin, and sitemap evidence is collected for the entry origin. Only successful HTML pages are eligible for rules in list mode. HTTP errors and non-HTML responses can still appear in the [crawl inventory](../../api/runs-and-findings/). The run returns an error if none of the supplied URLs yields an eligible HTML page. In website mode, the entry URL needs to return usable HTML before a report can be scored.

## Audit a sitemap

Enter one absolute sitemap URL without a fragment. Sonjoo follows the usual origin, robots, pacing, URL identity and page limits. It uses this document even when robots.txt advertises another sitemap. Links and rendered links do not add pages. Redirects and enabled checks can still make supporting requests.

In **Sitemap audit**, a direct 404 or 410 counts as missing. Redirects, non-indexable pages and unknown outcomes have separate counts. Review the XML issues, entries outside crawl scope, blocked URLs and unmeasured pages before drawing conclusions. A complete XML fetch does not imply every page was measured. Use a linked crawl to assess reachability and possible orphans.

## Generate local sitemaps

Open **Pages** in a report, filter the inventory and optionally exclude paths such as `/private/**`, one pattern per line. Download **XML sitemap ZIP** or **Image sitemap ZIP**. For a saved audit, use its ID in the CLI.

```sh
sonjoo sitemap AUDIT_ID --output pages.zip --exclude '/private/**'
sonjoo sitemap AUDIT_ID --images --output images.zip
```

- Only measured, directly successful HTTP 200 HTML pages with recorded indexable evidence on the entry origin qualify. Redirects, staging audits, other canonicals and pages without recorded eligibility are excluded. A valid past HTTP Last-Modified header supplies UTC `lastmod`. Missing or invalid dates are omitted.
- The image export needs the broken-image check. It uses recorded HTTP 200 image responses with an image media type on the same origin. The check samples up to 20 images per page. Exclusions apply to both page and image paths. Only pages with verified images appear.
- Inspect `coverage.json` for selected and included counts, incomplete collection and image sampling. An empty selection produces only the manifest. Run a new audit to collect missing evidence. Coverage refers to the recorded scope.
- Each file contains at most 50,000 URLs and 50 MiB of uncompressed XML. Split exports include an index whose URLs assume the files will live at the origin root. Review the files and placement yourself. Sonjoo never uploads them.

## Choose a memory budget

On **New audit**, open **Checks and collection → Advanced settings → Sonjoo memory**.
Leave **Automatic** selected to let Sonjoo adjust to available RAM throughout the audit.
To leave room for other work, choose **Custom** and enter a maximum in GiB.
The minimum is 2.5 GiB. You can enter a fraction such as 3.5.

The limit applies to managed reservations for this audit. Sonjoo may use less
under pressure. Allow extra RAM for the browser, operating system and file cache.
A saved audit keeps the choice for **Audit again**. Switch back to **Automatic**
to clear it without editing your site profile.

## Control link discovery and URL scope

A linked crawl queues eligible internal links and same-host HTML canonical targets. Discovery uses the effective entry hostname after a successful entry redirect. Sonjoo records crawl depth, link, canonical, and redirect discovery where available. It does not queue links marked `nofollow` or URLs excluded by the crawl policy. Sonjoo skips common images, documents, archives, scripts and stylesheets when queuing pages. This includes Markdown copies (`.md` and `.markdown`), so they do not consume the HTML page budget. Individual rules can still inspect linked resources.

Linked crawls discover eligible XML sitemap URLs by default. Clear **Discover URLs from XML sitemaps** in the dashboard or pass `--no-discover-sitemaps` to skip this expansion. Sonjoo uses the [sitemap checks](../technical-seo/#robotstxt-and-xml-sitemaps) to collect XML URL sets and sitemap indexes, including gzip-compressed files. Discovery is limited to the effective site's origin, up to 10 root documents, 10 child documents, and 50,000 sitemap entries. Sitemap seeds start at scheduling depth 0. With discovery off, the audit still checks sitemaps without adding their URLs to the crawl.

Rendering uses a supported local Chromium installation to discover additional HTML anchors after JavaScript runs. Clear **Render with Chromium** or pass `--no-render` for HTTP-only collection. Sonjoo compares normalized URLs from the original response and rendered document, resolves relative links against the document base, and admits newly available links to the same crawl queue. Links obey the robots and path policy and stay within the effective origin. A render failure leaves original link discovery available. Browser actions such as clicking, scrolling or submitting a form are outside link discovery.

Both options are enabled by default for linked website crawls. Page and URL-list audits keep their fixed scope. In Crawl Explorer, filter by **Sitemap** or **JavaScript link** to see evidence for each URL. An eligible URL can have both sources. A crawl limit or a failed fetch can leave a discovered URL unmeasured, and missing sitemap documents or failed render captures can leave discovery coverage incomplete.

## Limit link following

Set **Crawl depth limit** in **New audit** or a profile, pass `--max-depth` on the CLI, or set `crawler.max_depth` in TOML. The entry and any enabled sitemap seeds start at scheduling depth 0. Discovered links and canonical targets advance one tier when the limit is enabled. Redirects that are allowed within a fetch use the same tier. With a limit of zero, the crawler fetches the entry and any eligible sitemap seeds without following links from them. The page budget and access policy still apply. A resumed crawl keeps its saved limit. An imported URL list has a fixed scope.

**Shortest observed link distance** counts actual internal links from the entry page in the recorded graph. The crawler can schedule a page through a sitemap, canonical tag, or explicit list even when the recorded graph has no link path from the entry. **Directory depth** counts levels in the URL path. A partial crawl may leave relationships unknown. [Interpret site architecture](../dashboard-reports/#explore-site-architecture) · [Google's guidance on crawlable links](https://developers.google.com/search/docs/crawling-indexing/links-crawlable)

Set CLI discovery options in the `[crawler]` block of `sonjoo.toml`.

- Set `include` and `exclude` to restrict newly discovered paths. Use a suitable starting URL because path filters govern discovery from that URL. Excludes take precedence over includes.
- Use `*` to match within a path segment and `**` to match across segments. `?` matches a single character. For example, `/docs/**` matches `/docs` and paths below it.
- Configure `allow_query_params` to retain only the named query parameters, or `drop_query_prefixes` to remove tracking parameters without an allowlist. Crawl URL normalization also removes fragments and sorts query parameters by name. Preserve any parameters that select genuinely different content.

### Exclude individual links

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

## Set budgets and respect site directives

For example, set a limit of 50 pages and a 120-second collection budget.

~~~sh
sonjoo audit 'https://example.com/' --crawl --max-pages 50 --max-duration 120 \
  --concurrency 2 --no-save --format json --output audit.json
~~~

The default page budget is 50. For example, to request a budget of five million pages in `sonjoo.toml`, use

```toml
[crawler]
max_pages = 5000000
```

Budgets must be positive whole numbers that fit the platform. Profiles, schedules and reruns preserve explicit budgets. The Dashboard accepts safe JavaScript integers. Actual coverage depends on discovery, host policy, deadlines, memory and disk space. URL list input limits are separate. Check **Collection details** in Dashboard activity for coverage gaps and suggested next steps.

When the relevant checks are enabled, Sonjoo can sample up to 16 links from `llms.txt` and 16 Schema.org `sameAs` references per page using the shared external link checks. Inspect the source, declared property, status and redirect evidence. Unverified destinations remain uncertain. Possible staging links, self-serving reviews and differences between visible and structured business details need human review.

Use the crawl controls to adjust scope. Use `--max-pages` or `crawler.max_pages` to set the budget for a CLI crawl or audit. Dashboard and API options, including page budget and duration, follow the [HTTP limits](../../api/reference/#start-request-options). The CLI also supports explicit request timeouts and a crawl collection time budget. A collection deadline can leave URLs unfetched, and reporting work can continue afterward. Additional requests can occur for robots files, redirects, link probes, or assets during a page audit.

By default, the crawler follows its user agent's `robots.txt` rules for discovered URLs and fixed list seeds. A single-page audit or the explicit entry URL of a linked crawl is fetched for analysis even if a robots rule would block crawl discovery. Project configuration controls the user agent, global and per-host pacing, and per-host concurrency. HTTP 429 and 503 responses can pause requests to the affected host and can trigger up to three retries, subject to the crawl deadline and `Retry-After` policy. The inventory and coverage distinguish measured pages from errors, rate limits, and URLs that were not fetched.

Internal link checks respect the same robots policy on the audited origin, including redirect hops and retries. If a destination is blocked, Sonjoo keeps the referring link and any observed redirects. The destination remains unverified.

For rendered audits, `crawler.concurrency` is an upper limit. Sonjoo also checks the available CPU count and the remaining memory budget. It can run up to two jobs on a single CPU to overlap network waits, subject to your settings and available memory. Under memory pressure, it lets active captures finish before starting more work.

When a page finishes loading, Sonjoo can start another page during the settling period. A healthy host can overlap up to one settling page per request slot. A per-host limit of one disables overlap. Late browser requests and new page fetches share the per-host request limit. The default limits remain three pages globally and two requests per host.

The crawler limits a host to one new request at a time after a 429 or 503, or after two consecutive slow or overloaded responses. It uses recent successful response times to detect a sustained slowdown. Three healthy responses restore the configured concurrency ceiling. Global, per-host and robots delays still apply. Open **Collection details** in Activity to see the latest change and its reason.

For an authorized staging crawl, `--staging` disables robots-based crawl exclusions and the robots crawl delay, and treats intentionally restricted pages as outside public eligibility. `--ignore-crawl-delay` bypasses the delay specified by robots policy and keeps the normal crawl exclusions and configured pacing. See [health and coverage](../dashboard-reports/#understand-audit-health-and-coverage).

## Resume collection or reevaluate a snapshot

`sonjoo crawl` stores a crawl ID, fetched snapshots, and the discovered queue. Resume using that ID from the original directory or supply the same output directory. A resumed run keeps the original start URL and saved crawl settings, including discovery sources and rendering. You may keep or increase the page limit. Completed fetches are reused, so a resumed crawl can contain pages fetched at different times.

Run `sonjoo analyze <crawl-id>` or `sonjoo analyze --latest` from the storage directory to reevaluate saved pages using the current analysis configuration. Analysis reuses the saved HTML and does not run Chromium. Enabled rules can still make auxiliary requests, such as external link probes. Some crawl-wide evidence is specific to a live audit. Use a fresh `sonjoo audit` for new page content, rendering, or a new crawl graph. `analyze --no-save` controls history for the generated audit and leaves the stored crawl available.

When evaluating a crawl, check attempted and measured pages, completion state, and rule coverage before calling a pattern site-wide. Inspect [findings and coverage](../../guides/reports-and-coverage/) and follow the [resumable crawl walkthrough](../../guides/audit-and-crawl/#resume-a-crawl) for an end-to-end example.
