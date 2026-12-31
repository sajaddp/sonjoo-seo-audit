---
title: Technical SEO and indexability checks
description: Inspect crawl directives, canonicals, robots.txt, XML sitemaps, language variants, redirects, and HTTP behavior with Sonjoo.
---

Sonjoo uses the observed response, HTML, and relevant site resources to identify technical SEO issues. These checks help explain why a URL may be hard to discover or ineligible for indexing. Actual indexing and search-engine canonical selection need verification with the relevant search engine.

Run an audit from **New audit** in the dashboard or use the CLI to select specific categories.

~~~sh
sonjoo audit 'https://example.com/' --categories core,technical,crawl,redirect,i18n,url \
  --no-save --format json
~~~

Choose a [linked crawl](../crawling/) when you need to compare pages, redirects, and URL relationships. Category selection limits the audit to those checks. Inspect individual rule results for what was measured.

## Indexability and canonical URLs

| Capability | What it measures | Rule examples |
| --- | --- | --- |
| Robots directives | Reads robots meta tags and `X-Robots-Tag` directives, identifies conflicts and obsolete directives, and reports signals such as `noindex`, `nosnippet`, or `unavailable_after` when present. | [Robots meta](../rules/core/#core-robots-meta), [directive mismatch](../rules/core/#core-robots-directive-mismatch) |
| Canonical declarations | Reads canonical links in HTML and response `Link` headers. Highlights conflicts, duplicate or misplaced declarations, fragments and unusual targets. | [Header canonical](../rules/core/#core-canonical-header), [conflicting canonicals](../rules/core/#core-canonical-conflicting) |
| Canonical target health | Checks evidence that the target redirects, is disallowed or noindexed, or forms part of a chain or loop. Grouping related URLs in a crawl provides more evidence of competing URL forms. | [Canonical to redirect](../rules/crawl/#crawl-canonical-redirect), [canonical chain](../rules/crawl/#crawl-canonical-chain) |
| Conflicting indexing signals | Surfaces combinations such as non-indexable pages in sitemaps, structured data on noindexed pages, or indexability and canonical disagreements. | [Indexability conflict](../rules/crawl/#crawl-indexability-conflict), [noindex in sitemap](../rules/crawl/#crawl-noindex-in-sitemap) |

The dashboard's **Crawl Explorer** shows observed indexability states and their underlying URL evidence, including blocking, redirects, non-200 status, noindex, and canonicalization. Use the [crawl inventory API](../../api/reference/#routes) to query the same records. A URL reported as indexable passed the observed eligibility checks; this does not establish that it appears in search.

## Robots.txt and XML sitemaps

**Crawler diagnostics** shows the matched robots.txt group and the directive and line that determined the observed page or root decision, when available. Named groups take precedence over the wildcard fallback, and Allow wins equally specific path conflicts. Check whether a site-wide restriction is intentional before narrowing it. A possible token typo is a suggestion, and extensions such as `Crawl-delay` can behave differently across crawlers. Google ignores `Noindex:` in robots.txt. Use the [crawler response comparison](../../cli/configuration/#compare-crawler-responses) to investigate what the server actually returns for simulated User-Agents.

Sonjoo checks `robots.txt` and XML sitemaps even when sitemap URLs are excluded from the crawl frontier. It follows sitemap declarations, tries `/sitemap.xml` as a fallback, and may recover a relative declaration within the audited origin. Relative declarations still need to be corrected to absolute URLs. Sonjoo can read gzip-compressed input and follows one level of children from sitemap indexes. The inventory shares a budget of 10 child documents and 50,000 retained URL entries across top-level sitemap declarations. Each sitemap document is limited to 50 MiB of decoded XML. Unread, oversized, or unreachable documents can leave gaps.

Sitemap rules examine URL counts and sizes, duplicate entries within and across documents, host mismatches, and `lastmod` evidence. Cross-checks look for sitemap URLs that are redirected, blocked, noindexed, noncanonical, or isolated from links, and for measured indexable URLs absent from the collected sitemap. Findings backed by observed documents remain available when another sitemap fails. Check the reported gaps before interpreting an orphan or absence result. Review [site infrastructure rules](../rules/technical/) and [discovery and indexing rules](../rules/crawl/).

## HTTP status, redirects, and URL consistency

- **HTTP and infrastructure.** Check server errors, non-404 client errors, timeouts, wrong content types, empty HTML, and successful responses that appear to serve a missing-page template. Sonjoo checks for soft 404s in 12 languages. A soft 404 requires a missing-page message in the title or main heading and supporting text in the page body. A repeated heading or a bare 404 is insufficient. Built-in and configured phrases can supply evidence. Unverified language coverage can leave the result unmeasured. Surface `www` and trailing-slash behavior, AMP pairing, and selected analytics or consent markup problems. [Soft 404](../rules/technical/#technical-soft-404) · [Site infrastructure](../rules/technical/)
- **Redirects.** The [navigation chain check](../rules/redirect/#redirect-navigation-chain) warns when a requested URL takes two or more redirects to reach a successful destination, even for permanent moves or URLs found only in a sitemap. It records each status and Location. Check the destination before updating the source redirect. Other checks detect loops and broken chains, inspect redirect status or suspected case normalization, and check redirects declared in HTTP Refresh, HTML meta refresh, or JavaScript. Browser resource redirects require observed requests. See [redirect rules](../rules/redirect/) and [resource redirect chains](../rules/redirect/#redirect-resource-chain).
- **URL construction.** Find patterns such as uppercase paths, underscores, spaces, excessive length, session IDs, tracking parameters, and internal search URLs. Valid UTF-8 percent-encoded paths are supported. Check potential HTTP/HTTPS duplicate forms when evidence is available. [URL rules](../rules/url/)
- **Pagination.** Inspect pagination relationships for invalid destinations, self-references, inconsistent sequence, noindex, canonical mismatches, or isolated series. The destination syntax check does not establish whether a target is reachable. See [pagination sequence](../rules/crawl/#crawl-pagination-sequence) and [pagination noindex](../rules/crawl/#crawl-pagination-noindex).
- **Page language.** [Content language](../rules/i18n/#i18n-content-language) compares a valid root `lang` with the original HTML main text for English, Persian and Arabic. Regional variants share the same primary language. The local sample excludes navigation, code, hidden markup and passages marked in another language. It stops at 8,192 characters or 1,000 tokens. A decision needs at least 50 words, 90% script agreement, five distinct marker words, one marker per eight words and a fourfold lead over competing markers. Sparse, ambiguous and unsupported text stays unmeasured. Verify a warning with a fluent reader, especially on translated or JavaScript-driven pages. It has no score penalty.
- **Internationalization.** Verify language declarations and inspect hreflang targets for broken responses, redirects, conflicting annotations, language mismatches, lack of reciprocal links, and `x-default`. Some relationships require a crawl or a successful target probe. See [language and locale rules](../rules/i18n/) and [hreflang reciprocity](../rules/crawl/#crawl-hreflang-reciprocity).

### Compare trailing slash variants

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

### Validate AMP documents locally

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

## Connection and policy signals

The audited website's [connection and security rules](../rules/security/) report visible evidence such as HTTPS behavior, TLS certificate and protocol details where available, selected response headers, mixed content, cookie flags and lifetimes, and insecure form targets. The [policy signals category](../rules/legal/) checks for recognizable cookie-consent evidence. Review findings with the relevant security or policy owner; a technical audit does not establish security assurance or legal compliance.

The [security.txt check](../rules/security/#security-security-txt) inspects the disclosure file at `/.well-known/security.txt` once per observed HTTPS origin within the audit's network policies. It reports missing, invalid, expired, and inaccessible files separately. The finding is advisory and has no effect on scores or audit gates. [RFC 9116](https://www.rfc-editor.org/rfc/rfc9116)

To interpret per-page and crawl-level findings, see [reports and coverage](../../guides/reports-and-coverage/). For initial setup, see [your first audit](../../start/first-audit/).
