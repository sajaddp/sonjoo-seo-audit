---
title: On-page SEO, links, and structured data
description: Audit page metadata, copy, images, social previews, navigation, and structured data. Use crawl evidence to find cross-page issues.
---

Sonjoo inspects the page and the links it exposes to report issues in metadata, content, site architecture, and structured data. Start with one page to inspect a template, then crawl a representative section to find patterns across pages. Run the dashboard audit or choose the relevant categories in the CLI.

~~~sh
sonjoo audit 'https://example.com/' --crawl --max-pages 30 \
  --categories core,content,htmlval,images,social,links,schema --no-save --format json
~~~

## Page metadata, content, and HTML

| Capability | What it can reveal | Rule examples |
| --- | --- | --- |
| Titles, descriptions, and headings | Missing or multiple title and description tags, rough length and pixel-width issues, headings that are absent, duplicated, too long, or out of sequence, and metadata patterns across pages. | [Title presence](../rules/core/#core-title-present), [title pixel width](../rules/content/#content-title-pixel-width), [heading hierarchy](../rules/content/#content-heading-hierarchy) |
| Content quality signals | Main-content word counts, frequent terms, text-to-HTML ratio, stale copyright years, conflicting content dates, placeholder text, and hidden text or unrendered markup indicators. | [Word count](../rules/content/#content-word-count), [repeated terms](../rules/content/#content-keyword-stuffing), [date agreement](../rules/content/#content-date-agreement) |
| Readability | Flesch Reading Ease for an English main-content sample with a matching language declaration and at least 50 words. Review the reading level against the intended audience. | [Reading level](../rules/content/#content-reading-level) |
| Cross-page content | Exact and near-duplicate content, duplicate H1s or metadata, and content that is short relative to other crawled pages. A useful comparison needs enough representative pages. | [Exact duplicates](../rules/content/#content-duplicate-exact), [near duplicates](../rules/content/#content-duplicate-near), [thin content relative to site](../rules/content/#content-thin-vs-site) |
| HTML structure | Selected document-level problems including doctype, charset, invalid head content, placement of metadata, a malformed base URL, and basic body structure. | [HTML structure rules](../rules/htmlval/), [base URL](../rules/htmlval/#htmlval-base-url) |

Use these signals to choose pages for editorial or template review. Estimated snippet width does not predict exactly how a search engine will display a title or description. Repetition heuristics do not measure search demand or establish intent.

Title and heading checks preserve the original characters and compare canonically equivalent spellings where relevant. The built-in snippet-width estimate applies to ASCII text. English length guidance requires an applicable English sample. Text that needs dictionary-based word segmentation can leave word counts, word-based similarity, and local answer matching unmeasured. Structural findings remain available. [Unicode text segmentation](https://www.unicode.org/reports/tr29/)

## Persian content

Use `lang="fa"` or a regional tag such as `fa-IR`. Processing is local. For Persian readability and density, Sonjoo requires a single Arabic-script sample up to 128 KiB and skips text with strong competing Arabic evidence. Mixed and unsupported samples can still show observed counts.

- **Word count** uses Unicode word boundaries. Each of `می‌روم` and `کتاب‌ها` counts once. Numbers count, punctuation does not. English length thresholds do not apply.
- **Reading level** shows the average number of alphabetic words per Unicode sentence from 50 words onward. A 55-word passage with 10 sentences averages 5.5. Punctuation and abbreviations can affect sentence boundaries. The grade stays unmeasured because Sonjoo has no validated Persian grade model.
- **Keyword repetition** compares words of at least three graphemes after excluding URLs, email addresses and common words such as `برای`, `این` and `است`. The check needs 200 content words. Review a term at 10% or three repeated terms at 4% (8% for the primary topic), each seen at least five times. A repeated name may be legitimate. The evidence includes the first spelling of each flagged Persian term.
- **URL stop words** use the decoded path, excluding a leading `/fa/` or `/fa-IR/`. At least two Persian words are required. More than 40% prompts review, for example `/fa/برای-یک-کتاب`. Keep the URL if the words help readers.

The last two checks compare Arabic and Persian yeh and kaf together and ignore vocalization marks, tatweel and half-spaces for matching. Original URL evidence is preserved.

## Link health and site architecture

Sonjoo checks internal links for invalid URLs, broken targets or fragments, redirect chains, empty or vague anchors, unsuitable nofollow, and suspicious target protocols. It also reports link counts and dead ends. For a [linked crawl](../crawling/), it can measure depth and incoming links in the observed graph, identify URLs with no or weak inbound links, and distinguish body links from links confined to navigation, headers, or footers. These findings cover the audited pages and link evidence, so an orphan finding can change when you crawl a broader portion of the website.

Use **Crawl Explorer** to filter URLs, open a URL's incoming and outgoing links, or download **HTTP error inlinks CSV** for destinations with a recorded 4xx or 5xx status in the inventory. Rule probes can separately confirm failures on targets that the crawl did not fetch as pages. Check the [broken internal links rule](../rules/links/#links-broken-internal) and its affected-page evidence as well as the [filtered CSV](../history-scheduling/#filter-and-compare-crawl-inventories). Other relevant checks include [link depth](../rules/links/#links-depth) and [orphan pages](../rules/links/#links-orphan-pages).

Live crawl JSON can also include `extras.linkScores` and `extras.linkScoreSummary`. The internal link score estimates relative prominence from observed links between collected pages. The summary gives leading pages and eligible lower-scoring pages when available. Use this evidence to investigate the captured graph. It carries no audit score weight and does not measure a search engine's link signals. [JSON reports](../../cli/exports/)

The [external link rule](../rules/links/#links-external-valid) checks distinct outbound HTTP(S) targets within a request budget. It distinguishes broken targets from unverified results such as access restrictions or timeouts. For CLI audits, tune `[external_links]` and the rule's options in `sonjoo.toml`. Use `--refresh` to bypass cached link-status evidence where supported. Backlinks from other websites are outside this check's scope.

## Structured data

Open **Structured data presence** for the diagnostic evidence in `details.structuredData`. These diagnostics do not change scores. They distinguish JSON parsing, [Schema.org 30.1](https://schema.org/version/30.1/) type and property names, and a subset of Google Search Central requirements.

**Coverage matrix v2** · All six profiles reviewed on 2026-12-27.

| Feature | Required checks | Recommendations shown when absent |
| --- | --- | --- |
| [Article](https://developers.google.com/search/docs/appearance/structured-data/article), NewsArticle, BlogPosting | No required fields in this guide | Headline, author, image, publication and modification dates |
| [Product snippet](https://developers.google.com/search/docs/appearance/structured-data/product-snippet) | Name and an offer with price, aggregate offer with low price and currency, aggregate rating with count, or named review with rating | Offers, offer currency, aggregate rating, review |
| [Breadcrumbs](https://developers.google.com/search/docs/appearance/structured-data/breadcrumb) | At least two ListItem nodes with name and positive position. All except the final item need a URL. | None checked |
| [Video](https://developers.google.com/search/docs/appearance/structured-data/video) | Name, thumbnail URL, ISO upload date | Description, duration, content and embed URLs |
| [Recipe](https://developers.google.com/search/docs/appearance/structured-data/recipe) | Name, image URL or ImageObject with URL, positive integer yield when calories are supplied | Author, ingredients, instructions, and paired preparation and cooking times |
| [Profile page](https://developers.google.com/search/docs/appearance/structured-data/profile-page) | A named Person or Organization as mainEntity | Creation and modification dates |

Schema.org guidance covers [headline](https://schema.org/headline), [author](https://schema.org/author), [mainEntity](https://schema.org/mainEntity), [image](https://schema.org/image), [recipeIngredient](https://schema.org/recipeIngredient) and [datePublished](https://schema.org/datePublished). Each path shows the observed value type and expected domains (entity types) and ranges (value types). These are advisory. A type outside the supported families may still be valid.

Sonjoo checks multiple types, common CreativeWork and Organization subtypes, AggregateRating and BreadcrumbList. It resolves direct JSON-LD references to unique typed definitions on the same page (up to 128 identifiers). Ambiguous or missing definitions leave gaps. No external graph is fetched.

The check reads inline JSON-LD with a Schema.org context, scoped Microdata and RDFa with a Schema.org vocabulary. It reports up to 32 typed items and 64 property names and up to 32 advisory checks per item. Complex contexts, external references, `itemref`, unsupported types and extraction limits can leave gaps. It does not validate HTML syntax, all domain and range constraints, or search policy compliance. Meeting the checked requirements cannot establish that a feature appeared in search.

- **Identify markup formats.** [Structured data presence](../rules/schema/#schema-present) detects JSON-LD, Microdata, and RDFa. Checks of JSON-LD syntax, type, and fields require JSON-LD markup.
- **Check supported entities and properties.** Review fields and identifiers for supported types including articles, breadcrumbs, FAQs, local businesses, organizations, products, reviews, videos, and website search markup. Sonjoo can also flag some rating-scope and entity-ID issues. See [JSON-LD validity](../rules/schema/#schema-valid) and [required fields](../rules/schema/#schema-required-fields).
- **Find contradictions across pages.** Crawl-backed checks look for incompatible representations, dangling references, diverging entity types, or a logical entity split across identifiers. See [entity conflict](../rules/schema/#schema-entity-conflict) and [entity split](../rules/schema/#schema-entity-split).

Findings apply to Sonjoo's supported checks and captured evidence. Verify rich result eligibility separately with the relevant search engine. See [structured data rules](../rules/schema/).

## Images and social previews

[Image rules](../rules/images/) inspect alt text, dimensions, lazy loading, modern formats, responsive images, reachability, captions, file names, inline SVG size, and some CSS background images. Rendered evidence can identify oversized delivery relative to display size, which helps find templates that send needlessly large images.

[Social preview rules](../rules/social/) check Open Graph and Twitter card fields, image dimensions and reachability, canonical and sharing URL alignment, duplicate metadata, and social links or controls. Use [Open Graph image size](../rules/social/#social-og-image-size) and [social image reachability](../rules/social/#social-og-image-reachable) to debug missing previews. These checks inspect the page and assets directly. A social platform can still display a different result or use a cached preview.

## Privacy and terms links

Sonjoo checks each link for a privacy policy and terms of service separately. It reads visible names, image alternatives, accessible labels, titles, link relations and the final decoded path segment. A combined link can supply both signals. Link samples retain the authored URL, label and location. The findings describe link discovery and cannot establish legal compliance.

Supported names include Persian, Simplified and Traditional Chinese, Russian, Italian, Portuguese, Turkish and Arabic alongside English, German, French and Spanish. For example, `/pt-BR/politica-de-privacidade` and a footer link named `قوانین و مقررات` identify different documents. Query parameters, plain body text and longer article titles alone do not count.
