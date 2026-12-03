# Rule evidence and scoring eligibility

This review covers all 398 catalogued rules across 20 categories. Each row groups checks that measure related constructs or use similar inputs. Its classification concerns scientific eligibility for general technical SEO scoring. The active model and its exact implementation policy are documented separately. Google publishes technical requirements and practice guidance. Sonjoo’s weights express audit priorities. [Google Search Essentials](https://developers.google.com/search/docs/essentials) · [Google ranking systems guide](https://developers.google.com/search/docs/ranking/ranking-systems-guide) · [OECD/JRC composite indicator handbook](https://doi.org/10.1787/9789264043466-en)

## How to read the matrix

- **F** documents a foundational eligibility construct. Severity follows a verified loss of access or indexable content for an intended public URL. Represent related symptoms as one construct and retain the affected-page prevalence. An unknown intent or an unavailable input needs its own measurement state.
- **R** describes a measured recommended practice. Give a clear independent defect a limited contribution relative to eligibility. The rule must verify the construct it names.
- **C** describes a conditional requirement or practice. It is eligible only inside its documented scope with sufficient measured evidence. Where the observation duplicates another check, use one scoring contribution and keep both findings. Warnings can denote suboptimal but operational configurations.
- **D** describes a diagnostic or editorial heuristic with zero recommended general SEO weight. Severity can still convey strength of evidence or engineering priority. Sonjoo-specific thresholds belong in this group when a source supports the construct but supplies a different measurement or scope.
- **I** describes independent evidence with zero recommended general SEO weight. Its own severity may reflect accessibility, security, feature, performance or compliance context. E-E-A-T and GEO remain evidence-only.

The per-rule contracts in the linked fixture files provide the exact behavior, input prerequisites, page types, source URL and basis, and test evidence. Eight explicitly local-policy rules have no external source in their contracts. The governing rationale for those cases is the stated Sonjoo heuristic, which carries zero recommended general SEO weight. Category and rule IDs match the catalog. See [the catalog](../assets/audit/checks.tsv) and [fixture conventions](../tests/fixtures/rule_validation/README.md).

Applicability precedes scoring. Intended exclusions, declared optional features and alternate delivery modes can remove a criterion from scope. An observed applicable pass, warning or failure is different from an unavailable measurement or unknown applicability. Lab measurements and bounded crawl graphs describe the exercised conditions. Comparisons across devices, URLs or pages need comparable inputs.

## Evidence matrix

### core

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/core.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `core-title-present`, `core-title-unique` | R | Page title, with a successfully parsed document and a rendered view where the application supplies it. Explicit title is an authoring requirement and a recommended source of a title link. | Give this construct one contribution. Uniqueness needs eligible peers and can expose template duplication. Avoid double counting with title structure and length. | [HTML][HTML], [Title][Title] |
| `core-title-length`, `core-description-present`, `core-description-length`, `core-h1-present`, `core-h1-single`, `core-favicon-present` | D | Editorial title, description and heading conventions, plus an optional favicon. Compare only supplied text. The length ranges and one-H1 convention are local editorial policies. | Keep page-purpose context. Cross-format width, duplicate headings, and multiple snippet checks overlap. | [Title][Title], [Snip][Snip], [Starter][Starter] |
| `core-viewport-present` | I | Viewport declaration on a parsed HTML page. The declaration is a device-fit input. | Group with mobile viewport observations. Use actual view behavior to assess usability. | [Mobile][Mobile], [HTML][HTML] |
| `core-canonical-present`, `core-canonical-valid`, `core-canonical-http-mismatch`, `core-canonical-external`, `core-canonical-to-homepage`, `core-canonical-loop`, `core-canonical-to-noindex` | D | Missing declaration, preferred absolute URL, target protocol, external authority, homepage target, unverified non-self reference, or interaction with source noindex. Compare actual declarations. Use editorial intent for target choices. | Canonical hints are optional and relative references are supported. Verify loops through the observed graph and inspect target indexing policy directly. | [Canon][Canon] |
| `core-canonical-header`, `core-canonical-conflicting`, `core-canonical-multiple`, `core-canonical-outside-head`, `core-canonical-attributes`, `core-canonical-fragment` | C | Conflicting, duplicate, or excluded canonical declarations on an indexable-intended page. Compare HTML head and HTTP Link only when observed. Check effective destinations and attributes. | One canonical correctness contribution. Header and conflict rules examine the same pair. Identical duplicates have lower severity than contradictory targets. | [Canon][Canon] |
| `core-nosnippet`, `core-robots-meta`, `core-robots-directive-mismatch`, `core-unavailable-after`, `core-obsolete-robots-directives` | D | Record applicable crawler-specific snippet, index and expiry directives on inspected HTML and responses. | A restriction can express intent. Optional directives and deliberate exclusions remain advisory. Preserve mismatch or stale-policy evidence. | [Policy][Policy], [Snip][Snip], [Robots][Robots] |

### technical

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/technical.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `technical-robots-txt-exists`, `technical-sitemap-exists` | D | Policy and sitemap existence at known or declared URLs. Use verified status. Absence can be intentional. | Files are optional. A transport failure leaves file presence unknown. | [Policy][Policy], [Map][Map], [Robots][Robots] |
| `technical-robots-txt-valid`, `technical-sitemap-valid` | C | Syntax of an authored robots file or sitemap with collected bytes. Map XML screening has limited depth. | Use only verified operational syntax defects in a declared mechanism. Share a budget with sitemap structure and policy checks. | [Policy][Policy], [Map][Map], [Robots][Robots] |
| `technical-url-structure`, `technical-trailing-slash`, `technical-www-redirect` | D | URL readability and slash/host variants. Compare equivalent observed representations and host responses when available. | Review redirects and variants in context. Independently named hosts and paths may be legitimate. Fixed path lengths are local policy. | [Starter][Starter], [Canon][Canon], [HTTP][HTTP] |
| `technical-server-error`, `technical-4xx-non-404`, `technical-empty-html` | F | Successful response and an inspectable body for verified public-intended HTML. HTTP status and delivered bytes are direct evidence. Rate limiting, authentication, absence and temporary failures need scope context. | Use a single eligibility construct. Avoid separate pass credit for absence of 5xx or non-404 4xx. A non-200 is outside an empty-200 test. Classify an HTTP client or decoding failure as a measurement issue. | [Ess][Ess], [HTTP][HTTP] |
| `technical-bad-content-type` | C | Declared media type on an intended HTML representation with a verified response. Recognize actual non-HTML resource types. | Share a contribution with content-mime-type and eligibility. Transport charset and HTML applicability matter. | [Ess][Ess], [HTTP][HTTP], [HTML][HTML] |
| `technical-404-page`, `technical-soft-404`, `technical-timeout` | D | Measured response latency, a deliberately missing path, and short-page error-phrase cues. Use a completed response or report uncertainty. | A missing test route is intentional. Phrase matches and local timing thresholds supply review evidence for soft-404s and slow responses. | [Ess][Ess], [HTTP][HTTP], [Starter][Starter], [CWV][CWV] |
| `technical-form-get-method`, `technical-duplicate-gtm`, `technical-duplicate-ga`, `technical-consent-mode` | D | GET form intent, distinct measurement IDs and tag consent signals. Use authored markup and observable configuration. | GET can be appropriate. Confirm actual events separately. Evaluate consent with observed user flows and applicable requirements. | [HTML][HTML], [Consent][Consent] |
| `technical-amp-pairing` | I | A declared AMP alternate with observed target and return relation. | Relevant only where AMP is published. Preserve reachability and pairing evidence independently from general SEO health. | [Canon][Canon], [AMP][AMP] |

### perf

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/perf.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `cwv-lcp`, `cwv-cls`, `cwv-inp`, `cwv-ttfb`, `cwv-fcp` | I | Local lab LCP, CLS and INP with relevant render and interactions. TTFB and FCP are supporting measurements. | Preserve measurement labels. Field CWV uses the 75th percentile of real visits. Single-run or unavailable interaction evidence has no field-health weight. | [CWV][CWV], [Exp][Exp] |
| `perf-dom-size`, `perf-css-file-size`, `perf-font-loading`, `perf-preconnect`, `perf-render-blocking`, `perf-lazy-above-fold`, `perf-lcp-hints`, `perf-text-compression`, `perf-brotli`, `perf-asset-compression`, `perf-cache-policy`, `perf-asset-cache-policy`, `perf-minify-css`, `perf-minify-js`, `perf-response-time`, `perf-http2`, `perf-page-weight`, `perf-js-file-size`, `perf-video-for-animations`, `perf-legacy-javascript`, `perf-image-encoding`, `perf-duplicate-js`, `perf-source-maps`, `perf-unused-js`, `perf-unused-css` | I | DOM, code, payload, transport, cache, loading and sampled coverage diagnostics. Use actual response/assets or the stated source proxy. | Useful engineering guidance with separate severity. Many predict the same loading outcomes. Local sizes, image order and sampled runtime coverage are engineering diagnostics. | [CWV][CWV], [Exp][Exp], [HTML][HTML], [HTTP][HTTP] |

### links

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/links.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `links-broken-internal`, `links-invalid`, `links-localhost`, `links-local-file`, `links-onclick` | R | Crawlable internal anchors and observed target failures. Require actual intended navigation, relevant link scope, an exact target and an observed response for reachability. | Score genuine defects in discovery or delivery once. Record an unavailable target status as unknown. Local paths and event-only navigation require context. | [Link][Link], [HTTP][HTTP] |
| `links-external-valid`, `links-internal-present`, `links-dead-end-pages`, `links-https-downgrade`, `links-tel-mailto`, `links-redirect-chains`, `links-broken-fragment`, `links-whitespace-href`, `links-non-http-protocol` | D | External response health, internal onward navigation, fragments, redirect hops, protocol and formatting. Use a verified destination or explicitly disclose bounded sampling. | Purpose and link scope matter. Terminal pages, specialized URIs, and deliberate redirects can be valid. Link issues overlap target eligibility and user experience. | [Link][Link], [Starter][Starter], [HTTP][HTTP], [HTML][HTML] |
| `links-nofollow-appropriate`, `links-anchor-text`, `links-depth`, `links-external-count`, `links-orphan-pages`, `links-excessive`, `links-inbound-all-nofollow`, `links-inbound-mixed-follow`, `links-inbound-low-quality`, `links-inbound-anchor-text`, `links-nofollow-internal`, `links-weak-inbound`, `links-chrome-inbound` | D | Editorial anchor text, qualifiers, count, depth and observed inbound graph. Require genuine link semantics and disclose incomplete graph scope. | Graph heuristics describe local discovery. Multiple inbound diagnostics describe the same edges. Count and text-list thresholds express local triage policy. | [Link][Link], [Starter][Starter] |

### images

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/images.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `images-alt-present`, `images-broken`, `images-picture-element` | C | Image alternatives, actual asset reachability and picture fallback when in-scope media are used. Prefer explicit nonempty descriptions for informative images. Decorative images may use empty alt. | Use verified missing function or unavailable assets only. Mark unknown decorative intent and incomplete probes separately. Share alternatives with accessibility and resource delivery with links. | [Image][Image], [WCAG][WCAG], [HTML][HTML], [HTTP][HTTP] |
| `images-alt-quality`, `images-dimensions`, `images-lazy-loading`, `images-modern-format`, `images-size`, `images-responsive`, `images-figure-captions`, `images-filename-quality`, `images-inline-svg-size`, `images-alt-length`, `images-background-seo`, `images-oversized-delivery` | D | Image quality, placement, loading and authored metadata. Use observed render, bytes or text only where the individual detector supports it. | Local sizes, document-order heuristics and filename/text lengths are contextual. Account for overlap with CLS, LCP and accessibility. | [Image][Image], [Exp][Exp], [HTML][HTML] |

### security

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/security.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `security-https`, `security-https-redirect`, `security-hsts`, `security-csp`, `security-x-frame-options`, `security-x-content-type-options`, `security-external-links`, `security-form-https`, `security-mixed-content`, `security-permissions-policy`, `security-referrer-policy`, `security-leaked-secrets`, `security-password-http`, `security-protocol-relative`, `security-ssl-expiry`, `security-ssl-protocol`, `security-cookie-flags`, `security-cookie-lifetime`, `security-coop`, `security-csp-xss`, `security-info-disclosure`, `security-paste-blocking`, `security-trusted-types`, `security-sri`, `security-obfuscated-script`, `security-brand-impersonation` | I | TLS, response policies, form transport, cookie attributes, credential-shaped markers and cross-origin behavior on exact collected resources. | Security severity belongs to a separate assessment. Use observed TLS data and applicable header policy. Evaluate readable CSRF tokens according to their function. An enforced script policy is a defense-in-depth signal. | [Sec][Sec], [HTTP][HTTP], [Cookies][Cookies] |

### schema

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/schema.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `schema-present`, `schema-type`, `schema-required-fields`, `schema-article`, `schema-breadcrumb`, `schema-faq`, `schema-local-business`, `schema-organization`, `schema-product`, `schema-review`, `schema-video`, `schema-website-search` | I | Optional structured-data presence, parsing, declared types, and required fields for the selected feature. Check actual node and visible content. Type recognition alone establishes little. | May inform a dedicated feature score, if purpose is explicit. Missing optional features have zero general SEO weight. Use the selected feature’s declared field requirements. | [Schema][Schema] |
| `schema-valid` | C | JSON syntax of published JSON-LD script blocks. A successfully inspected document with no JSON-LD has no corrupt declaration. | Measure the single syntax construct only. Valid or absent declarations have the same baseline. Malformed declarations remain distinguishable from required fields, schema semantics, and rich-result eligibility. | [Schema][Schema], [LD][LD] |
| `schema-entity-id`, `schema-rating-scope`, `schema-entity-conflict`, `schema-entity-dangling`, `schema-entity-type-drift`, `schema-entity-split` | D | Identity, rating scope and entity consistency within the measured corpus, with declarations or visible corroboration. | A reference may target an external entity and relative JSON-LD IDs can be valid. Separate local consistency from provider eligibility. Compare only observed peers. | [Schema][Schema], [LD][LD] |

### social

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/social.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `social-og-title`, `social-og-description`, `social-og-image`, `social-og-image-size`, `social-twitter-card`, `social-og-url`, `social-og-url-canonical`, `social-share-buttons`, `social-profiles`, `social-og-image-reachable`, `social-meta-multiple`, `social-twitter-attribute`, `social-duplicate-og` | I | Published share previews, media, profile links and widgets. Check social metadata and target evidence only if a social preview is desired. | Separate social presentation from organic search. Canonical and duplicate-title overlap require care. Unavailable media probes leave preview behavior unknown. | [Social][Social], [Snip][Snip] |

### content

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/content.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `content-word-count`, `content-reading-level`, `content-keyword-stuffing`, `content-article-links`, `content-heading-hierarchy`, `content-heading-length`, `content-heading-unique`, `content-text-html-ratio`, `content-title-same-as-h1`, `content-title-same-as-description`, `content-title-pixel-width`, `content-description-pixel-width`, `content-duplicate-description`, `content-duplicate-h1`, `content-thin-vs-site`, `content-title-pattern` | D | Editorial length, readability, term concentration, link density, heading similarity and rendered-width proxies. Respect language, purpose, sufficient text and collected crawl cohorts. | Word counts, keyword density, ratios, repetition and pixel estimates have no universal eligibility weight. Confirm intentional abuse separately from a lexical signal. | [Starter][Starter], [Title][Title], [Snip][Snip], [Spam][Spam] |
| `content-broken-html`, `content-meta-in-body`, `content-mime-type`, `content-mojibake` | C | Authored structure, metadata placement, media type and encoding on verified intended HTML. Require direct evidence of functional metadata or usability impact. | Choose the primary header, charset or head-structure indicator, rather than scoring each symptom. General authoring differences remain diagnostic. | [HTML][HTML], [Title][Title], [HTTP][HTTP] |
| `content-duplicate-exact`, `content-duplicate-near`, `content-unrendered-markup`, `content-placeholder-text`, `content-stale-copyright`, `content-date-agreement`, `content-hidden-text` | D | Observed duplication, unresolved template or prose markers, footer dates, publication-date agreement, hidden text and unrendered editorial syntax. Compare scoped evidence with intended variants and visible text. | Similarity and footer age cannot establish freshness, duplication penalties or manipulation. CSS hiding can be legitimate. Preserve observations without inferring editorial intent. | [Canon][Canon], [Dates][Dates], [Spam][Spam] |

### a11y

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/a11y.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `a11y-aria-labels`, `a11y-form-labels`, `a11y-link-text`, `a11y-video-captions`, `a11y-iframe-title`, `a11y-object-alt`, `a11y-input-image-alt`, `a11y-svg-img-alt`, `a11y-redundant-alt`, `a11y-identical-links-purpose`, `a11y-label-name-mismatch`, `a11y-button-name`, `a11y-autocomplete` | I | Automated accessible naming and alternatives. Inspect relevant controls, media and labels. Rendered semantics can be needed to confirm findings. | Accessibility has independent severity. Overlap across native labels, ARIA and image rules. Full conformance needs human and automated evaluation. | [WCAG][WCAG], [HTML][HTML] |
| `a11y-color-contrast`, `a11y-focus-visible`, `a11y-heading-order`, `a11y-landmark-regions`, `a11y-skip-link`, `a11y-table-headers`, `a11y-touch-targets`, `a11y-zoom-disabled`, `a11y-empty-heading`, `a11y-main-landmark`, `a11y-list-structure`, `a11y-duplicate-id`, `a11y-tabindex-positive`, `a11y-accesskey-unique`, `a11y-form-multiple-labels`, `a11y-aria-valid`, `a11y-aria-hidden-focusable`, `a11y-presentation-role-conflict`, `a11y-valid-lang-element`, `a11y-table-caption`, `a11y-xml-lang-mismatch`, `a11y-aria-hidden-body`, `a11y-aria-required` | I | Automated navigation, perception and document semantics. Require applicable interaction, visible rendering or authoring evidence as specified per rule. | Independent accessibility assessment. Source CSS and landmarks can be incomplete proxies. Authoring conventions and exact WCAG criteria are distinct. | [WCAG][WCAG], [HTML][HTML] |
| `a11y-axe-names`, `a11y-axe-landmarks`, `a11y-axe-keyboard`, `a11y-axe-tables`, `a11y-axe-lists`, `a11y-axe-media`, `a11y-axe-frames`, `a11y-axe-aria`, `a11y-axe-language`, `a11y-axe-other` | I | Sampled axe-core groups on a measured render, including incomplete checks. | Group-level findings can duplicate source checks. Record manual-review results separately. Coverage is limited to tested states and frames. | [WCAG][WCAG] |

### i18n

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/i18n.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `i18n-lang-attribute`, `i18n-hreflang-lang-mismatch` | I | Document language and language-policy agreement. Use declared BCP 47 tags and comparison of the exact URL or peer. | Language markup helps assistive technology but Google identifies page language separately. Inventory overlap with language accessibility rules. | [Intl][Intl], [Lang][Lang], [WCAG][WCAG] |
| `i18n-hreflang`, `i18n-hreflang-return-links`, `i18n-hreflang-to-noindex`, `i18n-hreflang-to-non-canonical`, `i18n-hreflang-to-broken`, `i18n-hreflang-to-redirect`, `i18n-hreflang-conflicting`, `i18n-hreflang-relative-url`, `i18n-hreflang-incoming-invalid` | C | Applicable locale annotations exist or are explicitly required. Verify authored URL/code syntax, locale uniqueness, self/return pairing and collected target state. | A single locale-cluster contribution. Compare real reciprocal annotations, recorded statuses and effective policies. Retain the distinction between an observed discrepancy and an unknown target. | [Intl][Intl], [Canon][Canon], [Policy][Policy], [Robots][Robots] |
| `i18n-hreflang-x-default`, `i18n-hreflang-multiple-methods` | D | Optional x-default and equivalent declaration methods on localized pages. | Several equivalent declaration methods and intentional fallback choices are valid. Drift remains inspectable. | [Intl][Intl] |

### crawl

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/crawl.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `crawl-schema-noindex-conflict`, `crawl-pagination-canonical`, `crawl-pagination-broken`, `crawl-pagination-loop`, `crawl-pagination-sequence`, `crawl-pagination-noindex`, `crawl-pagination-orphaned`, `crawl-pagination-isolated` | D | Noindex with structured data or pagination hints. Authored pagination sequence and inferred page numbers. Require actual declared relation or scoped comparable pages. | Exclusion can be intentional. Use Google’s documented pagination URL and link guidance. Preserve signals without asserting index intent. | [Policy][Policy], [Schema][Schema], [Paging][Paging], [Robots][Robots] |
| `crawl-sitemap-domain`, `crawl-noindex-in-sitemap`, `crawl-sitemap-url-limit`, `crawl-sitemap-size-limit`, `crawl-sitemap-non-200`, `crawl-sitemap-non-canonical`, `crawl-sitemap-disallowed` | C | Verified constraints and consistency for declared sitemap locations. Check per-document size/entry limits, scope and collected status, canonical and robots policy. | Use a sitemap construct, with one contribution across duplicate symptoms. Unexpected hosts can reflect valid cross-site submission. Partial inventory cannot prove complete health. | [Map][Map], [HTTP][HTTP], [Policy][Policy], [Canon][Canon], [Robots][Robots] |
| `crawl-sitemap-duplicate-urls`, `crawl-sitemap-orphan-urls`, `crawl-sitemap-in-robotstxt`, `crawl-sitemap-lastmod`, `crawl-sitemap-cross-duplicates`, `crawl-sitemap-date-drift`, `crawl-indexable-not-in-sitemap` | D | Sitemap inventory and optional discovery/date metadata, with measured graph and documents. | Completeness, uniqueness, placement and uniform dates are scoped observations. Missing sitemap inclusion may be valid. Overlaps with graph orphan and publication metadata checks. | [Map][Map], [Dates][Dates], [Link][Link] |
| `crawl-indexability-conflict` | F | Effective Googlebot robots access and noindex on the same intentionally public URL, using verified policy and response. | Disallow can keep noindex unseen. Treat deliberate exclusions and recovered/unknown policy separately. Share eligibility with response, render and index-intent observations. | [Ess][Ess], [Policy][Policy], [Robots][Robots] |
| `crawl-blocked-resources`, `crawl-blocked-images`, `crawl-crawl-delay`, `crawl-isolated-url`, `crawl-pdf-size` | D | Candidate blocked-resource patterns, image-bot policy, nonstandard Crawl-delay, site graph isolation and sampled PDF payloads. Validate observed assets or explain limited evidence. | A Disallow pattern may never match an actually loaded asset, and Crawl-delay is outside Google's robots behavior. Isolation is relative to the measured graph. | [Policy][Policy], [JS][JS], [Link][Link], [HTTP][HTTP], [Robots][Robots] |
| `crawl-canonical-redirect`, `crawl-canonical-to-noindex`, `crawl-canonical-to-disallowed`, `crawl-canonical-chain`, `crawl-canonical-loop` | C | Canonical redirect, excluded or blocked destination, and observed chain/loop on indexable-intended sources. Require recorded hops, target directives and graph evidence. | Share with declaration and redirect construct. A verified cycle can strand consolidation. Score graph integrity from verified paths and destinations, with style variants as advisory. | [Canon][Canon], [Policy][Policy], [HTTP][HTTP], [Robots][Robots] |
| `crawl-canonical-form-drift` | D | Variation in canonical URL form across audited pages. | Distinct paths and slash conventions may be intended. Use as a review cue without duplicating target correctness. | [Canon][Canon] |
| `crawl-hreflang-to-noindex`, `crawl-hreflang-to-disallowed`, `crawl-hreflang-disallowed-target`, `crawl-hreflang-incoming-conflict`, `crawl-hreflang-reciprocity` | C | Observed locale-target exclusions, assigned locale conflicts and reciprocal annotations across crawled pages. | Share the locale construct with i18n target and return-link checks. Overlapping disallowed-target perspectives point to the same underlying evidence. | [Intl][Intl], [Policy][Policy], [Robots][Robots] |

### url

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/url.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `url-slug-keywords`, `url-stop-words`, `url-uppercase`, `url-underscores`, `url-double-slash`, `url-spaces`, `url-non-ascii`, `url-length`, `url-repetitive-path`, `url-parameters`, `url-session-ids`, `url-tracking-params`, `url-internal-search`, `url-http-https-duplicate` | D | Observed URL readability, path tokens, query duplication and canonical scheme variations. Require a real route and comparable variants for duplicate claims. | Opaque routes, Unicode, tracking, query parameters, and URL case can be legitimate. URL wording and length are contextual readability observations. | [Starter][Starter], [Canon][Canon], [URI][URI] |

### mobile

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/mobile.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `mobile-font-size`, `mobile-horizontal-scroll`, `mobile-interstitials`, `mobile-viewport-width`, `mobile-multiple-viewports`, `mobile-image-maps`, `mobile-viewport-content` | D | Static mobile source hints for size, viewport, overlays and coordinates. Render to verify actual overflow, readability and interaction. | Viewport overlaps accessibility/HTML authoring. Engine cannot infer rendered defects from source widths or overlay names alone. | [Mobile][Mobile], [Exp][Exp], [WCAG][WCAG], [HTML][HTML] |
| `mobile-parity-content`, `mobile-parity-title`, `mobile-parity-canonical`, `mobile-parity-structured-data`, `mobile-parity-links`, `mobile-separate-urls` | C | Observed desktop/mobile parity for meaningful content, title, canonical, links and published structured data. Require comparable successful renders and a relevant separately authored alternate for the separate-URL check. | Count a verified mobile SEO loss once across parity and render evidence. Minor copy/layout differences and unavailable variants need review. | [Mobile][Mobile], [Link][Link], [Schema][Schema] |

### legal

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/legal.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `legal-cookie-consent` | I | Observed tracking and consent controls relevant to a reviewed jurisdiction and site purpose. | Review chronology, obligations and actual consent flows independently. | [Consent][Consent] |

### eeat

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/eeat.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `eeat-about-page`, `eeat-affiliate-disclosure`, `eeat-author-byline`, `eeat-author-expertise`, `eeat-citations`, `eeat-contact-page`, `eeat-content-dates`, `eeat-disclaimers`, `eeat-editorial-policy`, `eeat-physical-address`, `eeat-privacy-policy`, `eeat-terms-of-service`, `eeat-trust-signals`, `eeat-ymyl-detection`, `eeat-geo-meta`, `eeat-nap-consistency` | I | Observed authorship, identity, sensitive-topic cues, editorial evidence and stated policies. | Models of credibility require external verification and context. Keep the existing detailed evidence decisions and zero numerical SEO weight. | [Quality][Quality] |

### redirect

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/redirect.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `redirect-loop`, `redirect-broken` | F | Verified navigation loop or failed terminal HTTP response on a URL intended to preserve access. Require recorded hops and actual target responses. | Part of delivery/eligibility. Count the root error once with status, link and canonical symptoms. Incomplete probes are unmeasured. | [Ess][Ess], [HTTP][HTTP], [Moves][Moves] |
| `redirect-meta-refresh`, `redirect-javascript`, `redirect-http-refresh`, `redirect-type`, `redirect-resource`, `redirect-case-normalization`, `redirect-resource-chain` | D | Static refresh and JS navigation, response redirect type, path case and resource references or hop length. Compare intended destination, actual browser evidence and temporary/permanent context. | Temporary navigation may be correct. Verify a redirect with actual response or browser hops. Scope asset probe results to the particular render. | [Moves][Moves], [HTTP][HTTP], [HTML][HTML], [Sec][Sec] |
| `redirect-resource-broken`, `redirect-resource-loop` | C | Verified asset redirect loop or failing terminal response in a relevant render. | Only an indexing-critical, demonstrably required resource can support a technical SEO loss. Share with render request failures. | [JS][JS], [HTTP][HTTP], [Moves][Moves] |

### geo

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/geo.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `geo-semantic-html`, `geo-content-structure`, `geo-ai-bot-access`, `geo-llms-txt`, `geo-schema-drift`, `geo-content-signals`, `geo-noai-signals`, `geo-agents-md`, `geo-well-known`, `geo-rsl-license`, `geo-markdown-response`, `geo-markdown-page`, `geo-pay-per-crawl` | I | Observed semantic, content-use, crawler, alternate representation, agent-discovery, payment and licensing evidence. | Provider-specific controls and optional representations document configuration. Keep the prior zero weights and verified versus unknown distinctions. | [Quality][Quality], [JS][JS] |

### htmlval

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/htmlval.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `htmlval-missing-charset`, `htmlval-invalid-head`, `htmlval-multiple-heads`, `htmlval-multiple-titles`, `htmlval-multiple-descriptions`, `htmlval-title-outside-head`, `htmlval-base-url` | C | Missing/conflicting functional encoding, head title declarations or base metadata. Scope to parsed HTTP HTML and any actual resolution or placement effect. | Compare effective title, charset and link resolution. Combine with content and core findings about the same evidence rather than assigning separate points. | [HTML][HTML], [Title][Title], [JS][JS] |
| `htmlval-missing-doctype`, `htmlval-noscript-in-head`, `htmlval-size-limit`, `htmlval-lorem-ipsum`, `htmlval-body-structure` | D | Doctype and source structure observations, byte limits and placeholder prose. | General conformance is useful engineering evidence. Report authoring defects, payload and placeholder signals apart from verified loss of indexable content. | [HTML][HTML], [Exp][Exp] |

### js

[Per-rule source, input and validation contracts](../tests/fixtures/rule_validation/js.json)

| Rule IDs | Class | Construct and applicability | Severity and overlap rationale | Sources |
| --- | --- | --- | --- | --- |
| `js-rendered-title`, `js-rendered-canonical`, `js-canonical-mismatch`, `js-noindex-mismatch` | C | The effective rendered title, canonical, or crawler directives, with evidence of a complete comparable render and index intent. | Verified divergence that causes loss of useful content or contradictory effective policy can affect one construct. Source and rendered titles are alternative measurements of one construct. | [JS][JS], [Policy][Policy], [Canon][Canon], [Title][Title], [Robots][Robots] |
| `js-rendered-description`, `js-rendered-h1`, `js-title-modified`, `js-description-modified`, `js-h1-modified`, `js-rendered-content`, `js-rendered-links`, `js-ssr-check`, `js-console-errors`, `js-document-write`, `js-ajax-crawling-scheme` | D | Rendered descriptions and headings, changed metadata, source-content/anchor ratios, application shell hints, console messages and legacy patterns. | A client-rendered application may be functional. Use static matches and thresholds to triage rendered behavior. Require an effective defect before scoring propagation. | [JS][JS], [Title][Title], [Snip][Snip] |
| `js-blocked-resources`, `js-failed-requests` | C | Observed blocked scripts and failed render requests. Require a relevant asset, actual policy or response and a demonstrated link to the missing functionality. | Share with asset redirects, blocked-resource hints and actual rendered delivery. Record network or browser measurement uncertainty separately. | [JS][JS], [Policy][Policy], [HTTP][HTTP], [Robots][Robots] |

The prior [E-E-A-T and GEO evidence review](https://github.com/sajaddp/sonjoo-seo-audit/blob/fc163ceaa35ba013090d0a80b0224315ea7cec82/docs/EEAT_GEO_EVIDENCE_REVIEW.md) contains the detailed per-rule rationale for these two categories. Current Google guidance describes the requirements and controls relevant to generative Search appearances. [Google helpful content guidance][Quality] · [Google generative Search guidance](https://developers.google.com/search/docs/fundamentals/ai-optimization-guide)

[Ess]: https://developers.google.com/search/docs/essentials/technical
[Starter]: https://developers.google.com/search/docs/fundamentals/seo-starter-guide
[Title]: https://developers.google.com/search/docs/appearance/title-link
[Snip]: https://developers.google.com/search/docs/appearance/snippet
[Canon]: https://developers.google.com/search/docs/crawling-indexing/consolidate-duplicate-urls
[Policy]: https://developers.google.com/search/docs/crawling-indexing/robots-meta-tag
[Map]: https://developers.google.com/search/docs/crawling-indexing/sitemaps/build-sitemap
[HTTP]: https://www.rfc-editor.org/rfc/rfc9110.html
[URI]: https://www.rfc-editor.org/rfc/rfc3986.html
[HTML]: https://html.spec.whatwg.org/
[Mobile]: https://developers.google.com/search/docs/crawling-indexing/mobile/mobile-sites-mobile-first-indexing
[CWV]: https://web.dev/articles/defining-core-web-vitals-thresholds
[Exp]: https://developers.google.com/search/docs/appearance/page-experience
[Link]: https://developers.google.com/search/docs/crawling-indexing/links-crawlable
[Image]: https://developers.google.com/search/docs/appearance/google-images
[Sec]: https://cheatsheetseries.owasp.org/
[Cookies]: https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html
[Schema]: https://developers.google.com/search/docs/appearance/structured-data/sd-policies
[LD]: https://www.w3.org/TR/json-ld11/
[Social]: https://ogp.me/
[WCAG]: https://www.w3.org/TR/WCAG22/
[Intl]: https://developers.google.com/search/docs/specialty/international/localized-versions
[Lang]: https://www.rfc-editor.org/rfc/rfc5646.html
[JS]: https://developers.google.com/search/docs/crawling-indexing/javascript/javascript-seo-basics
[Paging]: https://developers.google.com/search/docs/specialty/ecommerce/pagination-and-incremental-page-loading
[Moves]: https://developers.google.com/search/docs/crawling-indexing/301-redirects
[Spam]: https://developers.google.com/search/docs/essentials/spam-policies
[Dates]: https://developers.google.com/search/docs/appearance/publication-dates
[AMP]: https://developers.google.com/search/docs/crawling-indexing/amp
[Consent]: https://developers.google.com/tag-platform/security/concepts/consent-mode
[Quality]: https://developers.google.com/search/docs/fundamentals/creating-helpful-content#eat
[Robots]: https://www.rfc-editor.org/rfc/rfc9309.html
