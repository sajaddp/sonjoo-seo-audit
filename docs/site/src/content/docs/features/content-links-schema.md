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

Title and heading checks preserve the original characters and compare canonically equivalent spellings where relevant. The built-in snippet-width estimate applies to ASCII text. English word targets require an English sample.

### Is this the full article?

If a short article appears in the report, check whether readers can see the full text. A brief answer may be complete. Neither length check affects the audit score.

- **Site comparison** (`content-thin-vs-site`) needs at least four pages of the same kind and language with usable word counts. It flags pages below half the median.
- **Possible excerpt** (`content-word-count`) applies when that comparison is unavailable. An article of 160 characters or fewer fits Sonjoo’s default description budget. This is a local review cue. The report records the character count, threshold and any available word count separately.

Sonjoo counts visible characters as [Unicode grapheme clusters](https://www.unicode.org/reports/tr29/). An article needs article markup, article structured data or a recognized editorial path such as `/blog/`. Missing language evidence, conflicting scripts and samples without letters leave the excerpt check unmeasured.

| Declared HTML language | Required script | Word counting |
| --- | --- | --- |
| Persian, Arabic | Arabic | Unicode word boundaries |
| Hebrew, Russian | Hebrew or Cyrillic, respectively | Unicode word boundaries |
| German, French, Spanish, Portuguese, Turkish | Latin | Unicode word boundaries |
| Simplified Chinese (`zh-Hans`, `zh-CN`, `zh-SG`) | Han | Characters only |
| Japanese | Han, hiragana or katakana | Characters only |

Sonjoo has no dictionary segmentation for Chinese or Japanese. Word-based similarity and local answer matching may also be unavailable.

## Persian content

Use `lang="fa"` or a regional tag such as `fa-IR`. Processing is local. For Persian readability and density, Sonjoo requires a single Arabic-script sample up to 128 KiB and skips text with strong competing Arabic evidence. Mixed and unsupported samples can still show observed counts.

- **Word count** uses Unicode word boundaries. Each of `می‌روم` and `کتاب‌ها` counts once. Numbers count, punctuation does not. English length thresholds do not apply.
- **Reading level** shows the average number of alphabetic words per Unicode sentence from 50 words onward. A 55-word passage with 10 sentences averages 5.5. Punctuation and abbreviations can affect sentence boundaries. The grade stays unmeasured because Sonjoo has no validated Persian grade model.
- **Keyword repetition** compares words of at least three graphemes after excluding URLs, email addresses and common words such as `برای`, `این` and `است`. The check needs 200 content words. Review a term at 10% or three repeated terms at 4% (8% for the primary topic), each seen at least five times. A repeated name may be legitimate. The evidence includes the first spelling of each flagged Persian term.
- **URL stop words** use the decoded path, excluding a leading `/fa/` or `/fa-IR/`. At least two Persian words are required. More than 40% prompts review, for example `/fa/برای-یک-کتاب`. Keep the URL if the words help readers.

The last two checks compare Arabic and Persian yeh and kaf together and ignore vocalization marks, tatweel and half-spaces for matching. Original URL evidence is preserved.

## Link health and site architecture

Sonjoo checks internal links for invalid URLs, broken targets or fragments, redirect chains, empty or vague anchors, unsuitable nofollow, and suspicious target protocols. It also reports link counts and dead ends. For a [linked crawl](../crawling/), it can measure depth and incoming links in the observed graph, identify URLs with no or weak inbound links, and distinguish body links from links confined to navigation, headers, or footers. These findings cover the audited pages and link evidence, so an orphan finding can change when you crawl a broader portion of the website.

A link such as `/help#refunds` can open the right page but miss the intended section. The [fragment check](../rules/links/#links-broken-fragment) uses captured HTML, including rendered targets when available. It makes no extra requests. If the destination was skipped or returned no usable HTML, the link stays unverified.

Use **Crawl Explorer** to filter URLs, open a URL's incoming and outgoing links, or download **HTTP error inlinks CSV** for destinations with a recorded 4xx or 5xx status in the inventory. Rule probes can separately confirm failures on targets that the crawl did not fetch as pages. Check the [broken internal links rule](../rules/links/#links-broken-internal) and its affected-page evidence as well as the [filtered CSV](../history-scheduling/#filter-and-compare-crawl-inventories). Other relevant checks include [link depth](../rules/links/#links-depth) and [orphan pages](../rules/links/#links-orphan-pages).

Live crawl JSON can also include `extras.linkScores` and `extras.linkScoreSummary`. The internal link score estimates relative prominence from observed links between collected pages. The summary gives leading pages and eligible lower-scoring pages when available. Use this evidence to investigate the captured graph. It carries no audit score weight and does not measure a search engine's link signals. [JSON reports](../../cli/exports/)

The [external link rule](../rules/links/#links-external-valid) checks distinct outbound HTTP(S) targets within a request budget. It distinguishes broken targets from unverified results such as access restrictions or timeouts. For CLI audits, tune `[external_links]` and the rule's options in `sonjoo.toml`. Use `--refresh` to bypass cached link-status evidence where supported. Backlinks from other websites are outside this check's scope.

### Review anchor text and findings

Expand **Content, links and segment findings**. **Anchor totals** groups recorded text by assessment and counts occurrences, distinct sources, destinations and nofollow links. **Link occurrences** includes the source URL, destination, relationship, scope and discovery method. Filter by text, URL, assessment or link type. Download the matching rows as CSV.

In **Link occurrences**, select a region to inspect its internal or external links and download matching occurrences. Each distinct inventory destination counts once in each region where it occurs. Do not sum those counts for a site-wide unique total.

The closest ancestor wins. Sonjoo recognizes `header`, `nav`, `main` and `footer`. On the same element, the first role token takes priority when it is `banner`, `navigation`, `main` or `contentinfo`. Presentational elements are skipped. **Other area** means no recognized landmark. **Unknown** means placement evidence was unavailable, including in older reports.

HTML occurrences include links inside crawl exclusions. When a rendered document is available, Sonjoo matches the resolved URL, anchor excerpt, relationship and region one occurrence at a time. Only additional or changed placements appear as rendered additions. This measures observations across snapshots, not the size of the final DOM.

The segment selects source pages. A destination can be outside the segment or the site. Counts cover recorded HTTP(S) anchors and any recorded JavaScript links. Earlier reports may lack external links or language evidence. Text includes image alternatives when used as labels and is limited to 200 characters. The generic-label check uses the existing English rule. Empty text is reported for all languages.

**Findings by rule** counts distinct selected URLs with each recorded warning or failure, separating advisory evidence. Aggregate reports without exact page results cannot supply these counts.

### Find internal link suggestions

Enable **Save text for content analysis** before crawling. In **Pages**, filter the inventory if needed. Under **Content, links and segment findings**, choose **Internal link suggestions**. Optionally include saved Search Console queries, then select **Find link suggestions**.

Sonjoo looks for short titles, keyphrases and selected query evidence in other indexable pages in the same selection and origin. It checks up to six words per phrase. Matches backed by saved queries rank first, followed by longer anchors. It excludes recorded links, including nofollow links. Check the passage and live page before editing. Clipped text, missing samples and incomplete link capture can hide matches or existing links.

Use **Download evidence CSV** for the ranked list. The comparison runs locally, makes no edits and does not affect scores. Narrow the selection if it exceeds 10,000 eligible pages, 20,000 query associations, 100,000 candidate comparisons or three minutes.

### Analyze content in a segment

**Phrase frequencies** counts one to five consecutive words in stored titles (300 characters), internal link labels (200 characters), body text or headings. A phrase cannot cross two headings or links. The CSV gives total occurrences and distinct source URLs. Missing input and recorded samples with zero matches are separate. Unicode word boundaries and lowercase matching can split compounds and perform poorly in languages without spaces. There is no stemming or language-specific tokenizer.

For body or heading analysis, enable **Save text for content analysis** before crawling. This adds the first 16 KiB of extracted visible body text, up to 64 headings of 256 characters each and up to 16 KiB of JSON-LD (32 entities, 24 levels) to the report for [content comparisons](../history-scheduling/#compare-content-by-url). New samples exclude hidden and ARIA-hidden subtrees. Earlier samples may include them. CSS visibility and dynamically inserted text can differ from this HTTP sample. Treat exported reports as sensitive. Deleting separate private captures leaves these report samples intact.

**Spelling and grammar** reviews the selected pages locally. Choose the visible body sample or headings, enter any words to ignore (up to 50 comma-separated words, 512 characters), and select **Review selection**. Open a source URL to check the excerpt before using a suggestion. The CSV contains excerpts, so treat it as site content.

Open **Site dictionary** to accept names or variants on this exact host. Choose a language and type individual words or import a UTF-8 text file. Review the list, then choose **Save words**. The browser keeps up to 200 words per language and 32 KiB per site in local storage. **Export words** downloads the list as text. **Remove dictionary** clears only the selected language. Use **Ignore once** to hide an occurrence in the current selection, or skip a check before reviewing. The CSV respects these choices.

The built-in checks look for common misspellings, repeated words and selected pronoun–verb agreement patterns. They use the primary HTML language tag for English, Persian, Portuguese, Arabic, Spanish, Turkish and Russian. Matching folds case and Unicode composition, handles Persian and Arabic letter variants and preserves Persian half-spaces. Excerpts keep the original spelling. The review skips recognizable code, URLs and internal capitals. It cannot reliably identify proper names or reconstruct code boundaries from plain text. Unsupported or missing language tags and samples with no reviewable words are counted separately. Script changes can indicate mixed content, but a second language using the same script may go undetected. Zero suggestions does not guarantee correct writing. Review up to 1,000 URLs, 2 MiB of text and 5,000 suggestions at a time. Narrow the segment for larger sites. Suggestions do not affect scoring.

Under **Content, links and segment findings**, choose **Semantic similarity**. Pick a model, optionally enter a reference URL in the selection and select **Analyze selection**. Use **Cancel analysis** to stop. Open **Model and coverage** to see how text was processed. Missing samples, unsupported languages, capture limits and model truncation are reported separately.

**Word vectors** are the default. Prepare a trusted UTF-8 word2vec text file with a vocabulary-size and dimension header, lowercase words and up to 512 dimensions. Index it once and start the dashboard with the index path.

```sh
python3 scripts/index_embeddings.py model.vec model.db --languages en
SONJOO_EMBEDDINGS="$PWD/model.db" sonjoo serve
```

Declare only languages sharing the model’s vector space. Sonjoo matches the primary HTML language tag, sums matched word vectors and normalizes the result. A sample passage is chosen from the 40-word blocks closest to the page vector. The results show vocabulary coverage, language gaps, the model SHA-256 and the cosine threshold. A reference URL sorts results by similarity.

**Sentence embeddings · MiniLM** is optional. [Set up the local model and Python environment](https://github.com/sajaddp/sonjoo-seo-audit/blob/main/docs/sentence-embeddings.md) before starting Sonjoo. Select up to 4,096 English, Persian or Portuguese URLs. Sonjoo processes up to 1,008 subword tokens per page on the CPU. It never downloads a model or sends text to a service. Compare scores only within the same model and preprocessing settings.

Topics use the nearest qualifying seed in URL order across all batches. You can cancel during loading, embedding or grouping. A page below the threshold starts a new topic. Focus compares each page with the normalized mean of the selected page vectors. It needs at least two usable vectors and a nonzero mean. Narrow the selection when it exceeds 4,096 topics, two million input words for embeddings or two million phrase occurrences. Frequency, topic and focus results are diagnostics. They do not establish duplication or affect the score.

## Structured data

Open **Structured data presence** for the diagnostic evidence in `details.structuredData`. These diagnostics do not change scores. They distinguish JSON parsing, [Schema.org 30.1](https://schema.org/version/30.1/) type and property names, and a subset of Google Search Central requirements.

**Coverage matrix v2** · All six profiles reviewed on 2026-12-27.

| Feature | Required checks | Recommendations shown when absent |
| --- | --- | --- |
| [Article](https://developers.google.com/search/docs/appearance/structured-data/article), NewsArticle, BlogPosting | No required fields in this guide | Headline, author, image, publication and modification dates |
| [Product snippet](https://developers.google.com/search/docs/appearance/structured-data/product-snippet) | Name and an offer with price, aggregate offer with low price and currency, aggregate rating with count, or named review with rating | Offers, offer currency, aggregate rating, review |
| [Breadcrumbs](https://developers.google.com/search/docs/appearance/structured-data/breadcrumb) | At least two ListItem nodes with name and positive position. All except the final item need a URL. | None checked |
| [Video](https://developers.google.com/search/docs/appearance/structured-data/video) | Name, thumbnail URL, ISO upload date | Description, duration, content and embed URLs |
| [Recipe](https://developers.google.com/search/docs/appearance/structured-data/recipe) | Name, image URL or ImageObject with URL, serving count (for example, 4 or “4 servings”) when calories are supplied | Author, ingredients, instructions, and paired preparation and cooking times |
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

### Compare social meta tags

Open **Pages → Social meta tags** on a crawl. Filter by platform or tag status. Select a URL to inspect its evidence, or choose **Download all matching tags CSV** for the full filtered selection across pages.

Each column identifies the tag and its source. An absent X title, description or image can fall back to Open Graph. Repeated Open Graph images may be alternatives. Relative URLs show the recorded value and its resolution. The table reads saved tags without loading images. Missing means no usable value was found in the captured head. Not measured means the capture is unavailable, for example on private responses.

**Open Graph markup** checks the recorded title, type, image and URL together. A description is recommended. This summary adds no score penalty and does not test whether an image can be downloaded.

Choose **Preview & edit** beside a URL to estimate how Facebook, LinkedIn and X might crop the image and clip the text. Previews use supported images saved in this crawl and show a placeholder when none is available. Sonjoo never requests a preview image from the live site. Change a field or switch platforms to compare drafts. **Reset edits** restores the starting values. Closing the preview discards edits.

In a single-page report, expand **Open Graph markup** in **Summary** and choose **Preview & edit**. Check the title, type, image and URL. The description is recommended. Markup completeness does not confirm image reachability.

Select the groups to include in **HTML preview**, then choose **Copy HTML** or **Download HTML**. You can include page metadata, Open Graph, X Card and mobile app tags. Use one image URL per line to keep multiple Open Graph images. Replace matching tags in the page head instead of appending duplicates. Review canonical and robots settings yourself. They start blank, as do conflicting single values. Fallbacks appear in the preview only. The draft stays in this tab and the CSV always contains recorded evidence.

## Privacy and terms links

Sonjoo checks each link for a privacy policy and terms of service separately. It reads visible names, image alternatives, accessible labels, titles, link relations and the final decoded path segment. A combined link can supply both signals. Link samples retain the authored URL, label and location. The findings describe link discovery and cannot establish legal compliance.

Supported names include Persian, Simplified and Traditional Chinese, Russian, Italian, Portuguese, Turkish and Arabic alongside English, German, French and Spanish. For example, `/pt-BR/politica-de-privacidade` and a footer link named `قوانین و مقررات` identify different documents. Query parameters, plain body text and longer article titles alone do not count.

## Compare a page with organic results

In **SEO tools → Competitor keyword gaps**, expand **Compare content with organic results** and download the example. Supply the query, engine, location, language, device, search intent and date. List the target and up to 20 organic results with their URLs, positions and intents. Check the selection before comparing.

Include an `html` string for each page to stay offline (1 MiB per page, 4 MiB file). Otherwise, after confirmation, Sonjoo requests robots.txt and static HTML on the selected public sites. Sonjoo attempts one live URL per host and respects crawl delays up to five seconds. For longer delays, import HTML. It does not follow redirects or contact a ranking provider. Review the declared language and intent yourself. Sonjoo excludes mismatches, blocked pages, duplicate hosts and duplicate samples. A sample covers up to 32,000 bytes of primary text and needs ten words.

With at least two comparable competitors, Sonjoo lists up to 30 words and adjacent word pairs used on two or more sites. It divides occurrences by each page’s word count and multiplies by `1 + ln((1 + pages) / (1 + pages containing the term))`, including the target in that corpus. A positive difference means the competitor average exceeds the target. Open a term to review the URLs, excerpts and editorial question. These observations do not change scores or prescribe keyword densities.
