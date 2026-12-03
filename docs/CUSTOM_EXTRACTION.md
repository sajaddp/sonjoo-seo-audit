# Advanced custom extraction — requirements and reference recipes

Status: planned roadmap work. See the [roadmap](todo.md).

## Purpose

Extract user-defined observations from authorized pages during an audit.
These are custom extraction configurations, not built-in SEO rules, default
checks, ranking factors or a new score category. The target is **up to 100
independently configurable extractors per profile**, not a requirement to
enable 100 extractors on every crawl.

The following 100 original reference recipes cover typical technical,
editorial, commerce and migration use cases. They are illustrative
configurations for implementation and verification, not a claim that all
100 can already run together in the current release.

## Current foundation

The existing implementation supports CSS selectors, XPath 1.0, ECMAScript
regular expressions, text/attribute/HTML output, multiple matches, original
or rendered HTML, local sample preview, saved profiles, inventory columns and
CSV/Excel/JSON results. The current documented advanced extraction limits
are 16 rules per profile, 2 MiB per HTML source, 20 matches per rule and URL,
2 KiB per value, 4 KiB per rule/URL and 16 MiB per audit in recorded
extraction views. See the
[current extraction guide](site/src/content/docs/features/ai-search-extraction.md#custom-search-and-extraction).

## Planned improvements and acceptance

- Support up to 100 configured rules consistently in the Dashboard, CLI,
  HTTP API, MCP and Rust library wherever their extraction contracts apply.
  Keep configuration validation, saved profiles, schedules, imports and
  exports consistent. Preserve existing behavior for smaller profiles.
- Reuse the same collected page and parsed document across rules whenever
  possible. Keep bounded memory, CPU, execution time, DOM size and scratch
  budgets; avoid repeated browser navigation, whole-report materialization
  and duplicate extraction engines. Select limits using measured results,
  not by disabling safeguards.
- Preserve deterministic multi-value order and correct column/URL
  association. Keep values separate until presentation; offer explicit
  formatting or transformations without lossy implicit flattening.
  Do not silently truncate or discard values; report the actual limits and
  distinguish missing, unavailable, invalid, failed and truncated results.
- Improve structured JSON and JSON-LD extraction using bounded parsing and
  explicit paths. Do not execute data or treat a raw script as trusted code.
  Do not assume that DOM text normalization preserves JSON string values.
- Provide direct URL preview as an opt-in fetch through existing network and
  robots/scope protections. Show the selected original/rendered source and
  the resulting values; preserve existing local sample preview.
- Consider a later opt-in custom JavaScript stage with strict isolation,
  bounded CPU/memory/output and no unintended host or network access.
  Evaluate demand for chained transformations, visual selection, iframe and
  Shadow DOM support only after core reliability is established.
- Keep extraction observational: it must not change built-in SEO scores,
  silently broaden crawl scope, bypass authorization or persist credentials.
  Display and export extracted content safely; guard spreadsheet formulas
  and HTML rendering against untrusted page values.
- Validate representative combinations, including 100 configured rules on
  supported crawl workloads, malformed expressions, missing inputs, large
  pages, multi-value results, rendered-only content, cancellation, storage
  failures and output consistency. Reuse existing fixtures and focused tests.
  Record resource costs and limits; do not promise unlimited output.

## 100 reference recipes

Use these as a compact reference for sample fixtures, configurable profiles
and future documentation examples. Adapt selectors to the actual website
markup. Most examples use the current CSS/XPath/regex methods; specialized
JSON parsing and arbitrary JavaScript are separate planned extensions.

`@name` means attribute output with that attribute name; `text` and
`html` mean the corresponding output mode. `group 1` means regex capture
group 1. Set `multiple = true` for "all" within the configured resource
limits, and leave it off for "first". Use original HTML unless a rule needs
rendered content; a rendered rule requires an available browser capture.
These examples are site-dependent and should be tested against a local
sample before use. They do not imply that paired attribute lists are
automatically joined into records.

### Page metadata and indexing

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 1 | Page title | CSS | `title` | `text` | first |
| 2 | Meta description | CSS | `meta[name="description"]` | `@content` | first |
| 3 | Robots directives | CSS | `meta[name="robots"]` | `@content` | all |
| 4 | Googlebot directives | CSS | `meta[name="googlebot"]` | `@content` | all |
| 5 | Canonical target | CSS | `link[rel~="canonical"]` | `@href` | all |
| 6 | Document language | CSS | `html[lang]` | `@lang` | first |
| 7 | Viewport declaration | CSS | `meta[name="viewport"]` | `@content` | all |
| 8 | Character encoding | CSS | `meta[charset]` | `@charset` | all |
| 9 | Base URL | CSS | `base[href]` | `@href` | first |
| 10 | Favicon URLs | CSS | `link[rel~="icon"]` | `@href` | all |

### Links and navigation

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 11 | Main navigation targets | CSS | `nav a[href]` | `@href` | all |
| 12 | Header navigation labels | CSS | `header nav a` | `text` | all |
| 13 | Main-content link targets | CSS | `main a[href]` | `@href` | all |
| 14 | Main-content anchor labels | CSS | `main a[href]` | `text` | all |
| 15 | Footer link targets | CSS | `footer a[href]` | `@href` | all |
| 16 | Breadcrumb labels | CSS | `nav[aria-label="Breadcrumb"] a` | `text` | all |
| 17 | Breadcrumb destinations | CSS | `[itemtype$="/BreadcrumbList"] a[href]` | `@href` | all |
| 18 | Nofollow destinations | CSS | `a[rel~="nofollow"][href]` | `@href` | all |
| 19 | Sponsored destinations | CSS | `a[rel~="sponsored"][href]` | `@href` | all |
| 20 | Main-content link count | XPath | `count(//main//a[@href])` | `text` | first |

### Articles and editorial content

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 21 | Main H1 headings | CSS | `main h1` | `text` | all |
| 22 | Article H2 headings | CSS | `article h2` | `text` | all |
| 23 | Article H3 headings | CSS | `article h3` | `text` | all |
| 24 | Article paragraphs | CSS | `article p` | `text` | all |
| 25 | Article body markup | CSS | `[itemprop="articleBody"]` | `html` | first |
| 26 | Visible publication date | CSS | `article time[datetime]` | `@datetime` | all |
| 27 | Machine-readable publication date | CSS | `meta[property="article:published_time"]` | `@content` | first |
| 28 | Machine-readable modification date | CSS | `meta[property="article:modified_time"]` | `@content` | first |
| 29 | Public author display name | CSS | `[itemprop="author"] [itemprop="name"]` | `text` | all |
| 30 | Editorial category labels | CSS | `article [rel~="tag"]` | `text` | all |

### Commerce and product catalogs

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 31 | Product display name | CSS | `[itemtype$="/Product"] [itemprop="name"]` | `text` | first |
| 32 | Product SKU attribute | CSS | `[data-sku]` | `@data-sku` | all |
| 33 | Product identifier | CSS | `meta[itemprop="productID"]` | `@content` | first |
| 34 | Displayed product price | CSS | `[itemprop="price"]` | `text` | all |
| 35 | Machine-readable price | CSS | `meta[itemprop="price"]` | `@content` | all |
| 36 | Price currency | CSS | `meta[itemprop="priceCurrency"]` | `@content` | all |
| 37 | Availability URL | CSS | `link[itemprop="availability"]` | `@href` | all |
| 38 | Product brand label | CSS | `[itemprop="brand"] [itemprop="name"]` | `text` | all |
| 39 | Aggregate rating value | CSS | `meta[itemprop="ratingValue"]` | `@content` | all |
| 40 | Variant IDs | CSS | `[data-variant-id]` | `@data-variant-id` | all |

### Images and media

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 41 | Main image URLs | CSS | `main img[src]` | `@src` | all |
| 42 | Main image alt text | CSS | `main img[alt]` | `@alt` | all |
| 43 | Responsive image candidates | CSS | `img[srcset]` | `@srcset` | all |
| 44 | Picture source candidates | CSS | `picture source[srcset]` | `@srcset` | all |
| 45 | Image sizes hints | CSS | `img[sizes]` | `@sizes` | all |
| 46 | Lazy-loaded image URLs | CSS | `img[loading="lazy"][src]` | `@src` | all |
| 47 | Image width attributes | CSS | `img[width]` | `@width` | all |
| 48 | Figure captions | CSS | `figure figcaption` | `text` | all |
| 49 | Video poster URLs | CSS | `video[poster]` | `@poster` | all |
| 50 | Media caption track URLs | CSS | `video track[kind="captions"][src]` | `@src` | all |

### Social and preview metadata

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 51 | Open Graph title | CSS | `meta[property="og:title"]` | `@content` | first |
| 52 | Open Graph description | CSS | `meta[property="og:description"]` | `@content` | first |
| 53 | Open Graph images | CSS | `meta[property="og:image"]` | `@content` | all |
| 54 | Open Graph URL | CSS | `meta[property="og:url"]` | `@content` | first |
| 55 | Open Graph type | CSS | `meta[property="og:type"]` | `@content` | first |
| 56 | Open Graph site name | CSS | `meta[property="og:site_name"]` | `@content` | first |
| 57 | Open Graph locale | CSS | `meta[property="og:locale"]` | `@content` | first |
| 58 | Card type | CSS | `meta[name="twitter:card"]` | `@content` | first |
| 59 | Card title | CSS | `meta[name="twitter:title"]` | `@content` | first |
| 60 | Card image | CSS | `meta[name="twitter:image"]` | `@content` | all |

### Structured markup and organization

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 61 | JSON-LD script blocks | CSS | `script[type="application/ld+json"]` | `html` | all |
| 62 | Microdata type declarations | CSS | `[itemscope][itemtype]` | `@itemtype` | all |
| 63 | Microdata identifiers | CSS | `[itemid]` | `@itemid` | all |
| 64 | Microdata property declarations | CSS | `[itemprop]` | `@itemprop` | all |
| 65 | RDFa type declarations | CSS | `[typeof]` | `@typeof` | all |
| 66 | RDFa resource identifiers | CSS | `[resource]` | `@resource` | all |
| 67 | Organization display name | CSS | `[itemtype$="/Organization"] [itemprop="name"]` | `text` | all |
| 68 | Public organization logo URL | CSS | `[itemtype$="/Organization"] img[itemprop="logo"]` | `@src` | all |
| 69 | Organization location locality | CSS | `[itemprop="addressLocality"]` | `text` | all |
| 70 | Organization profile URLs | CSS | `link[itemprop="sameAs"]` | `@href` | all |

### International and alternate representations

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 71 | Hreflang codes | CSS | `link[rel~="alternate"][hreflang]` | `@hreflang` | all |
| 72 | Hreflang targets | CSS | `link[rel~="alternate"][hreflang]` | `@href` | all |
| 73 | Default-language target | CSS | `link[hreflang="x-default"]` | `@href` | all |
| 74 | Content-language meta value | CSS | `meta[http-equiv="content-language"]` | `@content` | all |
| 75 | Text direction | CSS | `html[dir]` | `@dir` | first |
| 76 | Language switcher links | CSS | `nav[aria-label="Language"] a[href]` | `@href` | all |
| 77 | RSS feed links | CSS | `link[type="application/rss+xml"]` | `@href` | all |
| 78 | Atom feed links | CSS | `link[type="application/atom+xml"]` | `@href` | all |
| 79 | AMP alternate | CSS | `link[rel~="amphtml"]` | `@href` | all |
| 80 | Print stylesheet URL | CSS | `link[rel~="stylesheet"][media="print"]` | `@href` | all |

### Page structure and public interface

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 81 | Main landmark markup | CSS | `main` | `html` | first |
| 82 | Landmark role declarations | CSS | `[role]` | `@role` | all |
| 83 | ARIA label values | CSS | `[aria-label]` | `@aria-label` | all |
| 84 | Visible button labels | CSS | `main button` | `text` | all |
| 85 | Form action targets | CSS | `form[action]` | `@action` | all |
| 86 | Form methods | CSS | `form[method]` | `@method` | all |
| 87 | Input autocomplete hints | CSS | `input[autocomplete]` | `@autocomplete` | all |
| 88 | Table header labels | CSS | `main table th` | `text` | all |
| 89 | Table captions | CSS | `main table caption` | `text` | all |
| 90 | Iframe titles | CSS | `iframe[title]` | `@title` | all |

### Project-specific templates and migration checks

| # | Field | Method | Example expression | Output | Matches |
| ---: | --- | --- | --- | --- | --- |
| 91 | First article heading | XPath | `(//article//h1)[1]` | `text` | first |
| 92 | Article heading count | XPath | `count(//article//h2)` | `text` | first |
| 93 | Main paragraph count | XPath | `count(//main//p)` | `text` | first |
| 94 | Image count in article | XPath | `count(//article//img)` | `text` | first |
| 95 | Explicit page template | CSS | `[data-template]` | `@data-template` | first |
| 96 | Content ID | CSS | `[data-content-id]` | `@data-content-id` | all |
| 97 | Public release version | Regex | `Version: ([0-9]+[.][0-9]+[.][0-9]+)` | `group 1` | first |
| 98 | Public catalog reference | Regex | `SKU: ([A-Z0-9-]+)` | `group 1` | all |
| 99 | Documentation version notice | CSS | `main .version-notice` | `text` | all |
| 100 | Migration source marker | CSS | `[data-migration-source]` | `@data-migration-source` | all |

## References

- [CSS selectors](https://www.w3.org/TR/selectors-4/)
- [XPath 1.0](https://www.w3.org/TR/1999/REC-xpath-19991116/)
- [HTML Living Standard](https://html.spec.whatwg.org/)
- [JSON-LD 1.1](https://www.w3.org/TR/json-ld11/)
- [Structured data vocabulary](https://schema.org/)
- [Existing extraction implementation](../src/custom/extraction.rs)
