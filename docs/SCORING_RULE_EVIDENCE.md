# Rule evidence and scoring eligibility

The matrix enumerates every registered rule. For each category, the linked evidence contract gives its exact detection thresholds, prerequisite capture mode, independently labeled control and defect cases, and primary authority where an external requirement exists. This list records what the scoring projection may do with that raw evidence. Rule validation and scoring validation test different contracts.

Read each row with the contract for the same ID. The linked prerequisites and applicability determine whether a feature belongs to the scored population. The common exclusion is a feature unused by the observed document. An incomplete required observation or unresolved applicable population is unknown, with an explicit unmeasured reason when available. Diagnostic evidence remains available on every lane. The scope column identifies the scored population and shared criterion. A site row refers to a distinct measured origin. All other scored rows take one vote per applicable document. The lowest supported overlapping vote represents each criterion on that page or origin, and its budget is counted once. A criterion can belong to a different score category than its diagnostic rule grouping when this prevents duplicate weight.

Weights `10, 7, 3, 1, 0` express local audit priorities. FCP, LCP and CLS use the stated relative lab budgets. Nominal positive weight and independently demonstrated participation are different quantities. See the [scoring methodology](SCORING.md) for formulas, reliability, bounds and benchmark limitations. The archival baseline was `b901ed7`. Weights in the historical column reproduce that source tree.

**Observation modes.** Binary observations use 0 or 100. Discrete warning points use 50 for material confirmed warnings and 90 for explicit limited observations. Continuous lab points follow the documented threshold curve. All policies preserve raw severity, recommendations, applicability and evidence. Zero weight does not certify that the issue is healthy.

[Rule catalog](../assets/audit/checks.tsv) · [Scoring catalog](../src/engine/scoring_policy/catalog.rs) · [Scoring evidence guards](../src/engine/scoring_policy/evidence.rs) · [Rule-validation contract](../tests/fixtures/rule_validation/README.md) · [OECD/JRC composite indicator handbook](https://doi.org/10.1787/9789264043466-en)

## core

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/core.json) · [HTML][html], [canonicalization][canon]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `core-title-present` | 4 → 7 | `core/document-title` (document), discrete | Require a nonempty document title. An SVG title labels the graphic. |
| `core-title-length` | 0 → 0 | Evidence only | Warn when a nonempty title falls outside the Sonjoo editorial length range. A missing or blank title fails and a missing or blank description warns. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `core-description-present` | 2 → 3 | `core/document-description` (document), discrete | Require a nonempty meta description where this check is selected. |
| `core-description-length` | 0 → 0 | Evidence only | Warn when a nonempty meta description falls outside the Sonjoo editorial length range. A missing or blank title fails and a missing or blank description warns. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `core-canonical-present` | 0 → 0 | Evidence only | Require a nonempty HTML canonical annotation where this check is selected. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `core-canonical-valid` | 4 → 7 | `core/canonical-consistency` (document), discrete | Validate an authored canonical destination from the HTML head or HTTP Link. Relative references can resolve to valid HTTP(S) URLs. An absent declaration is optional. |
| `core-viewport-present` | 2 → 3 | `mobile/mobile-viewport` (document), discrete | Require a nonempty viewport declaration where this check is selected. |
| `core-favicon-present` | 0 → 1 | `core/icon-reference` (document), discrete | An empty authored icon URL is malformed as an intended icon hint. Absence is optional. |
| `core-h1-present` | 0 → 3 | `core/document-heading` (document), discrete | A clear top-level authored or effective heading helps navigation on public documents. Effective rendered evidence supersedes the corresponding source observation. |
| `core-h1-single` | 0 → 0 | Evidence only | Expect a single top-level heading as an editorial convention. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `core-canonical-header` | 0 → 0 | Evidence only | Compare usable HTML head and HTTP Link canonical destinations, including distinct destinations in multiple Link declarations. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `core-nosnippet` | 0 → 0 | Evidence only | Report directives that prevent a Google text snippet, including max-snippet:0. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `core-robots-meta` | 0 → 0 | Evidence only | Surface supported standalone robots restrictions, including noindex, nofollow, noarchive, nosnippet, noimageindex and none, from generic or crawler-scoped markup and headers. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `core-title-unique` | 0 → 3 | `core/title-distinct` (document), discrete | A matched title across independently measured indexable peers loses distinguishability. Uncompared documents are outside this population. |
| `core-canonical-conflicting` | 4 → 7 | `core/canonical-consistency` (document), discrete | Identify conflicting effective canonical targets in the HTML head and HTTP Link declarations, including two distinct HTTP targets. |
| `core-canonical-to-homepage` | 0 → 0 | Evidence only | Flag a non-homepage page that declares the site homepage as canonical. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `core-canonical-http-mismatch` | 0 → 7 | `core/canonical-consistency` (document), discrete | An effective secure page declares an insecure canonical target. A missing declaration contributes nothing. |
| `core-canonical-loop` | 0 → 0 | Evidence only | Identify a non-self canonical as a candidate for cross-page loop verification. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `core-canonical-to-noindex` | 0 → 0 | Evidence only | Flag a page that declares both noindex and a canonical to a different URL. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `core-canonical-outside-head` | 0 → 7 | `core/canonical-consistency` (document), discrete | Observed invalid placement prevents ordinary canonical processing. A missing declaration carries no weight. |
| `core-canonical-attributes` | 0 → 7 | `core/canonical-consistency` (document), discrete | Incompatible attributes affect canonical semantics. Superfluous recognized attributes supply a minor authoring finding only. |
| `core-canonical-multiple` | 4 → 7 | `core/canonical-consistency` (document), discrete | Distinguish duplicate and conflicting canonical elements in the HTML head. |
| `core-canonical-external` | 0 → 0 | Evidence only | Report whether the declared canonical targets another authority without treating syndication as a failure. A defect needs context, intent or manual verification beyond the captured clue. |
| `core-robots-directive-mismatch` | 0 → 0 | Evidence only | Distinguish opposing and redundant generic index/follow directives in HTML and response headers. A defect needs context, intent or manual verification beyond the captured clue. |
| `core-unavailable-after` | 0 → 0 | Evidence only | Interpret a Google unavailable_after date relative to the audit time and flag malformed dates. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `core-obsolete-robots-directives` | 0 → 0 | Evidence only | Flag obsolete Yahoo Directory and DMOZ snippet controls when encountered. A defect needs context, intent or manual verification beyond the captured clue. |
| `core-canonical-fragment` | 0 → 7 | `core/canonical-consistency` (document), discrete | A fragment cannot select another fetched document. Authored fragments are a minor fixture-verifiable contradiction in the canonical declaration. |

## technical

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/technical.json) · [HTTP][http], [robots][robots], [sitemaps][maps]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `technical-robots-txt-exists` | 0 → 0 | Evidence only | Check whether the site exposes an accessible robots.txt file at the top level. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `technical-robots-txt-valid` | 2 → 3 | `technical/robots-syntax` (origin), discrete | Check recognized robots policy lines and report malformed records and Allow or Disallow outside a user-agent group separately. |
| `technical-sitemap-exists` | 0 → 0 | Evidence only | Find a sitemap at the default path or one explicitly declared in robots.txt. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `technical-sitemap-valid` | 0 → 7 | `technical/sitemap-structure` (origin), discrete | An observed sitemap file must have the expected XML structure. Unfetched documents are unmeasured. |
| `technical-url-structure` | 0 → 0 | Evidence only | Assess readability signals including underscores, serialized length, extension and query complexity. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `technical-trailing-slash` | 0 → 0 | Evidence only | Identify internal paths linked in both slash variants, while allowing differing conventions across different resources. A defect needs context, intent or manual verification beyond the captured clue. |
| `technical-www-redirect` | 0 → 0 | Evidence only | Compare the initial status and final destination of both hostname variants. Accept one preferred host when the alternate redirects permanently. A defect needs context, intent or manual verification beyond the captured clue. |
| `technical-404-page` | 0 → 7 | `technical/missing-route-http` (origin), discrete | The known-nonexistent probe should return 404 or 410. A 404 can appear in the raw usability finding while proving correct transport status. |
| `technical-soft-404` | 0 → 0 | Evidence only | Flag an observed HTTP 200 response with corroborating missing-page signals in its title, primary heading, or primary text. Isolated signals and missing primary content can leave the result unmeasured. The heuristic does not establish an indexing decision. [Search Central](https://developers.google.com/search/docs/crawling-indexing/troubleshoot-crawling-errors#soft-404-errors) |
| `technical-server-error` | 0 → 0 | Evidence only | Identify HTTP 5xx status codes as server errors. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `technical-4xx-non-404` | 0 → 0 | Evidence only | Separate non-404 client errors from normal responses and dedicated 404 handling. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `technical-timeout` | 0 → 1 | `perf/origin-latency` (document), discrete | Use actual audited fetch duration as a local transport budget only in the static lane. Correlated duration findings share one budget. |
| `technical-bad-content-type` | 4 → 7 | `technical/document-type` (document), discrete | Check the Content-Type of an intended HTML document. |
| `technical-empty-html` | 0 → 0 | Evidence only | Flag a 200 HTML document with no payload or with empty document content. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `technical-form-get-method` | 0 → 0 | Evidence only | Identify forms that use the GET method, including a missing method attribute. A defect needs context, intent or manual verification beyond the captured clue. |
| `technical-duplicate-gtm` | 0 → 0 | Evidence only | Identify distinct Google Tag Manager container identifiers in script sources and bodies. A defect needs context, intent or manual verification beyond the captured clue. |
| `technical-duplicate-ga` | 0 → 0 | Evidence only | Identify distinct Google Analytics property identifiers in script sources and bodies. A defect needs context, intent or manual verification beyond the captured clue. |
| `technical-consent-mode` | 0 → 0 | Evidence only | Check for evidence of Google tag consent configuration when the page embeds a Google tag. A defect needs context, intent or manual verification beyond the captured clue. |
| `technical-amp-pairing` | 0 → 3 | `technical/amp-relation` (document), discrete | An authored alternate must resolve and refer to its corresponding document. Missing optional AMP stays outside scope. |

## perf

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/perf.json) · [Performance Timeline][performance], [Web Vitals thresholds][vitals], [First Contentful Paint][fcp], [HTTP caching][cache]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `cwv-lcp` | 2 → 25 | `perf/lab-loading` (document), continuous lab | Interpret a supplied LCP value against published thresholds; a deterministic local lab measurement does not establish a real-user percentile. |
| `cwv-cls` | 2 → 25 | `perf/lab-stability` (document), continuous lab | Interpret a supplied CLS value against published thresholds; a deterministic local lab measurement does not establish a real-user percentile. |
| `cwv-inp` | 0 → 0 | Evidence only | Interpret a supplied INP value against published thresholds; a deterministic local lab measurement does not establish a real-user percentile. Synthetic interaction timing lacks field input and cannot establish measured responsiveness. |
| `cwv-ttfb` | 0 → 0 | Evidence only | Interpret a supplied TTFB value against published thresholds; a deterministic local lab measurement does not establish a real-user percentile. Static fetch latency and rendered loading already account for overlapping costs. |
| `cwv-fcp` | 0 → 10 | `perf/lab-first-paint` (document), continuous lab | Observed first paint uses the monotone lab score with the 1800/3000 ms published boundaries. This does not estimate field performance. |
| `perf-dom-size` | 0 → 1 | `perf/parser-work` (document), discrete | Use observed node count as a low-weight static processing budget. This is not a universal DOM-size threshold. |
| `perf-css-file-size` | 0 → 0 | Evidence only | Check the number of external stylesheets and the amount of inline CSS. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-font-loading` | 0 → 0 | Evidence only | Report font-face declarations missing display controls or observable preload hints. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-preconnect` | 0 → 0 | Evidence only | Check critical third-party origin references for a connection hint. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-render-blocking` | 0 → 1 | `perf/parser-work` (document), discrete | Authored synchronous executable scripts can block parsing. Only the exact script count is considered, not candidate stylesheet heuristics. |
| `perf-lazy-above-fold` | 0 → 0 | Evidence only | Report lazy loading on the first three source images as a potential above-fold issue. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-lcp-hints` | 0 → 0 | Evidence only | Check the observed LCP image for a preload or high fetch priority and report lazy LCP imagery. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-text-compression` | 0 → 1 | `perf/transfer-coding` (document), discrete | Measure actual identity transfer of eligible text bytes under the local byte threshold. Group document and other text transfer recommendations and defer performance causal effects to observed timings. |
| `perf-brotli` | 0 → 0 | Evidence only | Prefer a Brotli Content-Encoding token for compressible HTML. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-asset-compression` | 0 → 1 | `perf/transfer-coding` (document), discrete | Measure actual identity transfer of eligible text bytes under the local byte threshold. Group document and other text transfer recommendations and defer performance causal effects to observed timings. |
| `perf-cache-policy` | 0 → 0 | Evidence only | Identify whether an HTML response declares an explicit caching or validation policy. Public cacheability cannot be inferred. Explicit private and dynamic policies are legitimate. |
| `perf-asset-cache-policy` | 0 → 1 | `perf/cache-configuration` (document), discrete | Score verified absent or inadequate reusable asset cache policy under the stated local budget. Unavailable assets and explicit private intent stay out of the verified population. |
| `perf-minify-css` | 0 → 0 | Evidence only | Estimate removable formatting from observed inline CSS source and report external size/name candidates when collected. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-minify-js` | 0 → 0 | Evidence only | Estimate removable formatting from observed inline JS source and report external size/name candidates when collected. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-response-time` | 0 → 1 | `perf/origin-latency` (document), discrete | Use actual audited fetch duration as a local transport budget only in the static lane. Correlated duration findings share one budget. |
| `perf-http2` | 0 → 0 | Evidence only | Measure whether the verified HTTPS endpoint negotiates HTTP/2 when the client offers h2 over ALPN. Report unverified Alt-Svc separately as an advertised hint. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-page-weight` | 0 → 1 | `perf/payload-budget` (document), discrete | Measured decoded HTML exceeds the stated low-weight local payload budget. Do not charge a separate laboratory loading score for this proxy. |
| `perf-js-file-size` | 0 → 1 | `perf/payload-budget` (document), discrete | Measured executable inline bytes contribute to the same static payload budget. External or declarative scripts do not become independent defects. |
| `perf-video-for-animations` | 0 → 0 | Evidence only | Report GIF URLs for review as possible animation assets. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-legacy-javascript` | 0 → 0 | Evidence only | Report known polyfill/runtime naming signals in scripts. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-image-encoding` | 0 → 1 | `perf/image-transfer` (document), discrete | Actual transferred encoding and bytes expose image transfer cost. Modern-conversion recommendations derived from filenames stay diagnostic. |
| `perf-duplicate-js` | 0 → 0 | Evidence only | Flag different script URLs that resolve to an obvious duplicate third-party-library name. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-source-maps` | 0 → 0 | Evidence only | Report an observable source-map reference for release review. A defect needs context, intent or manual verification beyond the captured clue. |
| `perf-unused-js` | 0 → 0 | Evidence only | Report how much external JS code was not exercised during the sampled render. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `perf-unused-css` | 0 → 0 | Evidence only | Report how much external CSS code was not exercised during the sampled render. The threshold is a review aid and lacks verified effect or page-purpose applicability. |

## links

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/links.json) · [HTML hyperlinks][links], [URI syntax][uri], [HTTP][http]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `links-broken-internal` | 4 → 7 | `links/internal-link-delivery` (document), discrete | Check distinct internal HTTP(S) targets for observed missing or server-error responses. Access restrictions, transient responses and transport failures leave completion unmeasured, while observed defects stay visible. |
| `links-external-valid` | 0 → 3 | `links/external-link-delivery` (document), discrete | A known stale external target is independently actionable. Incomplete probes cannot attest clean delivery. |
| `links-internal-present` | 0 → 0 | Evidence only | Recommend at least one hyperlink to another page on the site. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `links-nofollow-appropriate` | 0 → 0 | Evidence only | Review possible unqualified sponsorship and inappropriate use of nofollow on internal navigation. This sample does not establish target suitability, purpose or complete feature behavior. |
| `links-anchor-text` | 0 → 0 | Evidence only | Identify empty, one-character or generic text used for ordinary crawlable links. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `links-depth` | 0 → 1 | `links/observed-depth-budget` (document), discrete | Use exact shortest observed click depth only as an explicit navigation maintainability budget. A deep link is still discoverable. |
| `links-dead-end-pages` | 0 → 0 | Evidence only | Identify pages with no outgoing internal links to another URL. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `links-https-downgrade` | 0 → 0 | Evidence only | Flag navigation from an HTTPS page to an explicitly insecure HTTP destination. This sample does not establish target suitability, purpose or complete feature behavior. |
| `links-external-count` | 0 → 0 | Evidence only | Count outgoing external hyperlink elements and flag an unusually large collection for review. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `links-invalid` | 0 → 7 | `links/usable-link-reference` (document), discrete | Only syntactically malformed URL evidence participates. Interactive or empty link placeholders need contextual interpretation. |
| `links-tel-mailto` | 0 → 0 | Evidence only | Review apparent format errors in telephone and mailto destinations using a deliberately limited input heuristic. This sample does not establish target suitability, purpose or complete feature behavior. |
| `links-redirect-chains` | 0 → 1 | `links/navigation-redirect-cost` (document), discrete | Count observed avoidable multi-hop navigation as a minor cost. Do not claim a bounded sampled request population is complete. |
| `links-orphan-pages` | 0 → 3 | `links/observed-isolation` (document), discrete | A zero-inlink page in the measured graph is a navigation maintenance issue, never proof that no search engine can find it. One observed source is sufficient. |
| `links-localhost` | 0 → 3 | `links/unusable-local-reference` (document), discrete | An exact explicit local-only destination is observable. A port number alone cannot establish unreachability. |
| `links-local-file` | 2 → 3 | `links/local-file-reference` (document), discrete | Flag file URL schemes and unambiguous unescaped Windows drive paths rather than conflating URL pathname segments with local files. |
| `links-broken-fragment` | 0 → 3 | `links/same-document-fragment` (document), discrete | Inspect same-document named destinations. Links for other documents do not prove a checked local fragment. |
| `links-excessive` | 0 → 0 | Evidence only | Count eligible anchor elements and report exceptionally dense link lists according to Sonjoo policy. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `links-onclick` | 0 → 7 | `links/usable-link-reference` (document), discrete | A direct navigation in an inline element with no real href serves as an exact crawlability problem. Mere handler presence remains diagnostic. |
| `links-whitespace-href` | 0 → 7 | `links/usable-link-reference` (document), discrete | An authored whitespace-only destination cannot establish the intended target. Trim-only cleanup remains a minor concern. |
| `links-non-http-protocol` | 0 → 0 | Evidence only | Recommend reviewing links opened by specialized URI schemes beyond web and communication controls. This sample does not establish target suitability, purpose or complete feature behavior. |
| `links-inbound-all-nofollow` | 0 → 0 | Evidence only | Review whether every observed inbound link declares nofollow. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `links-inbound-mixed-follow` | 0 → 0 | Evidence only | Review a crawl page receiving both followed and nofollowed internal links. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `links-inbound-low-quality` | 0 → 0 | Evidence only | Review a page whose inbound edges are all nofollowed or originate from canonicalized-away peers. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `links-inbound-anchor-text` | 0 → 0 | Evidence only | Review targets whose observed followed inbound links all use generic labels. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `links-nofollow-internal` | 0 → 0 | Evidence only | Surface explicit nofollow tokens on internal navigational links. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `links-weak-inbound` | 0 → 0 | Evidence only | Review non-entry pages with exactly one followed inbound link. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `links-chrome-inbound` | 0 → 0 | Evidence only | Review targets that are reachable only from header, footer, or navigation chrome in the observed crawl. The threshold is a review aid and lacks verified effect or page-purpose applicability. |

## images

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/images.json) · [HTML embedded content][images], [WCAG 2.2][wcag]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `images-alt-present` | 2 → 10 | `a11y/image-alternatives` (document), discrete | Report an image missing its alternative-text attribute; an explicit empty alternative is valid for decorative imagery. |
| `images-alt-quality` | 0 → 0 | Evidence only | Flag short, overlong, generic, filename-like or repetitious alternatives for review, preserving explicit decorative alt. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-dimensions` | 0 → 1 | `images/intrinsic-sizing-hint` (document), discrete | Authored dimensions provide intrinsic sizing hints. This measures the authoring hint, not observed layout shift, and is omitted from the rendered lane. |
| `images-lazy-loading` | 0 → 0 | Evidence only | Flag eager images after the first three in document order as likely deferred-loading candidates. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-modern-format` | 0 → 0 | Evidence only | Report recognizable legacy image formats as possible candidates for modern-format delivery. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-size` | 0 → 0 | Evidence only | Flag suspicious image dimensions or origin-filename signals for review, with no claim to measured bytes. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-responsive` | 0 → 0 | Evidence only | Flag larger or dimension-unknown images lacking a per-element responsive source declaration. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-broken` | 4 → 7 | `images/image-delivery` (document), discrete | Probe sampled image targets and detect definite 404/410 failures; a temporarily unavailable probe cannot establish availability. |
| `images-figure-captions` | 0 → 0 | Evidence only | Suggest visible captions for image figures. An empty caption provides no description, and figures for code or other non-image content are outside scope. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `images-filename-quality` | 0 → 0 | Evidence only | Flag standard placeholder, camera-generated and especially short filename stems for review. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-inline-svg-size` | 0 → 1 | `images/inline-svg-delivery` (document), discrete | Actual inline markup bytes are compared with the stated engineering budget. Absence is outside the population and rendered latency has its own measurement. |
| `images-picture-element` | 0 → 7 | `images/picture-fallback` (document), discrete | A declared picture needs an img fallback. A raw warning about having only the fallback contributes 100 to the fallback criterion. An absent picture is inapplicable. |
| `images-alt-length` | 0 → 0 | Evidence only | Flag unusually long alternatives using the documented Sonjoo thresholds. Do not count an empty decorative alternative. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-background-seo` | 0 → 0 | Evidence only | Count inline URL-based background declarations as a discoverability signal. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `images-oversized-delivery` | 0 → 1 | `perf/image-transfer` (document), discrete | Rendered natural/displayed dimensions and bytes give a bounded avoidable-delivery estimate. Count the implicated page once in the image transfer budget. |

## security

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/security.json) · [HTTP][http], [CSP Level 3][csp], [HTTP headers guidance][headers]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `security-https` | 8 → 10 | `security/secure-delivery` (origin), discrete | Report whether the collected page URL has an HTTPS scheme. |
| `security-https-redirect` | 0 → 10 | `security/secure-delivery` (origin), discrete | An observed HTTP entry upgrades to the HTTPS representation. This is part of the one secure-delivery criterion. |
| `security-hsts` | 4 → 7 | `security/strict-transport` (document), discrete | Validate HTTPS HSTS setting and flag lifetimes weaker than the Sonjoo recommendation. |
| `security-csp` | 0 → 0 | Evidence only | Check for an enforced Content Security Policy with baseline directives or applicable fallback. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `security-x-frame-options` | 2 → 3 | `security/frame-protection` (document), discrete | Review whether the response provides a valid explicit frame policy via X-Frame-Options or CSP frame-ancestors. |
| `security-x-content-type-options` | 2 → 3 | `security/nosniff` (document), discrete | Check for nosniff in the X-Content-Type-Options response field. |
| `security-external-links` | 0 → 0 | Evidence only | Review explicit opener policy on external new-window anchors. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `security-form-https` | 4 → 7 | `security/secure-form-targets` (document), discrete | Find form submissions whose resolved action would transmit data through HTTP. |
| `security-mixed-content` | 4 → 7 | `security/mixed-content` (document), discrete | Detect insecure HTTP subresource references from HTTPS documents and distinguish active resource classes. |
| `security-permissions-policy` | 0 → 0 | Evidence only | Check for current Permissions-Policy syntax and warn on missing or legacy-only policy. A defect needs context, intent or manual verification beyond the captured clue. |
| `security-referrer-policy` | 0 → 1 | `security/effective-referrer-policy` (document), discrete | An explicitly permissive or invalid referrer declaration changes observable exposure. The absent directive uses normal browser defaults. |
| `security-leaked-secrets` | 0 → 0 | Evidence only | Flag explicitly recognized credential-shaped markers in public markup without exposing matched credential text in evidence. A defect needs context, intent or manual verification beyond the captured clue. |
| `security-password-http` | 0 → 10 | `security/secure-delivery` (origin), discrete | A password prompt delivered in cleartext proves a transport defect. Share the secure-delivery criterion so the same transport does not count twice. |
| `security-protocol-relative` | 0 → 0 | Evidence only | Flag network-path references in subresources as potential scheme inheritance review. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `security-ssl-expiry` | 0 → 7 | `security/tls-leaf-validity-window` (origin), discrete | Measure observed leaf expiry and the bounded proactive renewal window. |
| `security-ssl-protocol` | 0 → 1 | `security/tls-modern-transport` (origin), discrete | Observed TLS 1.2 remains valid. Prefer modern verified negotiation as a minor local recommendation. |
| `security-cookie-flags` | 2 → 3 | `security/cookie-compatibility` (document), discrete | Review Secure and SameSite behavior using observed attributes. Report HttpOnly uncertainty when a cookie name suggests a session without establishing authentication purpose. |
| `security-cookie-lifetime` | 0 → 3 | `security/cookie-compatibility` (document), discrete | Verified lifetime beyond recognized browser retention is a minor compatibility issue and shares the cookie criterion. |
| `security-coop` | 0 → 1 | `security/cross-origin-isolation-header` (document), discrete | An authored malformed policy is weaker evidence than complete application isolation. Default or intended popup behavior is not a defect. |
| `security-csp-xss` | 0 → 3 | `security/script-policy` (document), discrete | Only concrete enforced script-policy evidence is scored. Missing optional directives and report-only comments are not proof of vulnerability. |
| `security-info-disclosure` | 0 → 1 | `security/software-version-exposure` (document), discrete | Score the observable software-version disclosure only as low-priority hardening. It does not prove a vulnerability. |
| `security-paste-blocking` | 0 → 3 | `security/credential-entry-usability` (document), discrete | An observed direct cancellation of pasting into a credential control prevents standard input workflows. Dynamic behavior is separate. |
| `security-trusted-types` | 0 → 0 | Evidence only | Check whether enforced CSP requires Trusted Types for script sinks; a named policy or report-only field alone is insufficient. A defect needs context, intent or manual verification beyond the captured clue. |
| `security-sri` | 0 → 0 | Evidence only | Check that static cross-origin scripts and stylesheets declare an integrity attribute. A defect needs context, intent or manual verification beyond the captured clue. |
| `security-obfuscated-script` | 0 → 0 | Evidence only | Flag inline script that combines an opaque character distribution with decode or evaluation markers. A defect needs context, intent or manual verification beyond the captured clue. |
| `security-brand-impersonation` | 0 → 0 | Evidence only | Review explicit third-party sign-in labels paired with an unexpected destination host. A defect needs context, intent or manual verification beyond the captured clue. |
| `security-security-txt` | 0 → 0 | Evidence only | Inspect the observed HTTPS disclosure file against [RFC 9116](https://www.rfc-editor.org/rfc/rfc9116). Disclosure file availability and validity supply configuration evidence and have zero impact on scoring and audit gates. |

## schema

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/schema.json) · [Schema.org][schema], [JSON-LD 1.1][jsonld], [Article documentation][article-schema]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `schema-present` | 0 → 0 | Evidence only | Detect supported JSON-LD, Microdata or RDFa declarations. Prefer JSON-LD without treating accepted alternate formats as absent. This sample does not establish target suitability, purpose or complete feature behavior. |
| `schema-valid` | 2 → 3 | `schema/structured-data-syntax` (document), discrete | Parse inline JSON-LD scripts as JSON and distinguish single or universal malformed payloads from partial failure. |
| `schema-type` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Check an explicit authored entity type without scoring an absent optional serialization. Unused optional features have no scoring observation. |
| `schema-required-fields` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Use verified field omissions only in a recognized authored feature. Unused optional features have no scoring observation. |
| `schema-article` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | For an authored Article declaration, score completeness and typed fields under Sonjoo’s local profile. Google’s Article guidance defines recommended properties. This profile assessment does not establish invalid Schema.org or search ineligibility. |
| `schema-breadcrumb` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Validate authored path items only when a BreadcrumbList is actually provided. Unused optional features have no scoring observation. |
| `schema-faq` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Check actual authored FAQ question/answer structures. Unused optional features have no scoring observation. |
| `schema-local-business` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Limit the observable profile to authored local-business entities. Unused optional features have no scoring observation. |
| `schema-organization` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Check meaningful authorship of declared organization identity. Unused optional features have no scoring observation. |
| `schema-product` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Check authored merchant entity fields under the local disclosed profile. Unused optional features have no scoring observation. |
| `schema-review` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Check data coherence for authored aggregate-rating or review declarations. Unused optional features have no scoring observation. |
| `schema-video` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Check authored display and playback metadata shape under the bounded profile. Unused optional features have no scoring observation. |
| `schema-website-search` | 0 → 3 | `schema/structured-declaration-fields` (document), discrete | Validate an authored action declaration under the same schema feature budget. Unused optional features have no scoring observation. |
| `schema-entity-id` | 0 → 0 | Evidence only | For named entity types, recommend a stable absolute HTTP(S) identifier. Relative identifiers are valid JSON-LD but raise a portability advisory. A defect needs context, intent or manual verification beyond the captured clue. |
| `schema-rating-scope` | 0 → 0 | Evidence only | Flag AggregateRating on operational/legal routes and compare its authored value to visible page content. A defect needs context, intent or manual verification beyond the captured clue. |
| `schema-entity-conflict` | 0 → 3 | `schema/structured-identity-consistency` (origin), discrete | Only contrary values across the same explicitly identified entity contribute. Results describe the captured corpus. |
| `schema-entity-dangling` | 0 → 0 | Evidence only | Report absolute profile references not declared by any measured node within a crawl. A defect needs context, intent or manual verification beyond the captured clue. |
| `schema-entity-type-drift` | 0 → 0 | Evidence only | Identify a shared identity assigned conflicting type profiles across the crawl. A defect needs context, intent or manual verification beyond the captured clue. |
| `schema-entity-split` | 0 → 0 | Evidence only | Identify named identities sharing the same normalized name and separate absolute IDs within the crawl, preserving non-Latin names. A defect needs context, intent or manual verification beyond the captured clue. |

## social

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/social.json) · [Open Graph][ogp]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `social-og-title` | 1 → 1 | `social/authored-share-fields` (document), discrete | Require nonempty Open Graph title markup for a share preview audit, using property= on metadata in the document head. |
| `social-og-description` | 1 → 1 | `social/authored-share-fields` (document), discrete | Require nonempty Open Graph description markup for a share preview audit, using property= on metadata in the document head. |
| `social-og-image` | 1 → 1 | `social/authored-share-fields` (document), discrete | Require nonempty Open Graph image URL markup for a share preview audit, using property= on metadata in the document head. |
| `social-og-image-size` | 0 → 3 | `social/share-image-delivery` (document), discrete | Check a declared preview image against its actual media response or stated dimensions. Unknown probes do not vote. |
| `social-twitter-card` | 0 → 1 | `social/authored-share-fields` (document), discrete | Check the declared card type against the recognized declaration profile. Absence is optional. |
| `social-og-url` | 0 → 1 | `social/authored-share-fields` (document), discrete | Check explicitly authored Open Graph object identifiers. A missing optional field has no denominator entry. |
| `social-og-url-canonical` | 0 → 3 | `social/share-identity-consistency` (document), discrete | Compare two valid authored object identities. Missing either optional declaration is not penalized. |
| `social-share-buttons` | 0 → 0 | Evidence only | Detect common outbound share-intent controls and recognized share widgets. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `social-profiles` | 0 → 0 | Evidence only | Count recognized social profile links or structured sameAs links across distinct platforms. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `social-og-image-reachable` | 0 → 3 | `social/share-image-delivery` (document), discrete | Check a declared preview image against its actual media response or stated dimensions. Unknown probes do not vote. |
| `social-meta-multiple` | 0 → 3 | `social/share-identity-consistency` (document), discrete | An observed set of different values for a single-valued property is contradictory. Identical repeats and arrays stay clean. |
| `social-twitter-attribute` | 0 → 1 | `social/authored-share-fields` (document), discrete | Check exact declaration markup conventions only when card metadata is authored. Parser compatibility is a minor recommendation. |
| `social-duplicate-og` | 0 → 1 | `social/share-distinctness` (document), discrete | Use exact duplicate authored metadata across comparable captured URLs as a low-weight distinguishability measure. |

## content

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/content.json) · [HTML][html], [Web content guidance][dates]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `content-word-count` | 0 → 0 | Evidence only | Count Unicode words in collected main prose, excluding navigation, headers, footers and hidden markup; classify length with Sonjoo’s editorial heuristic. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `content-reading-level` | 0 → 0 | Evidence only | Use the Flesch Reading Ease estimate only for explicitly English text and adequate samples. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `content-keyword-stuffing` | 0 → 0 | Evidence only | Flag unexpectedly concentrated terms in sufficient content samples after excluding stopwords and obvious network strings. Keep findings editorial. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `content-article-links` | 0 → 0 | Evidence only | Measure links per 100 main-text words, excluding navigation and non-HTTP mechanisms. Compare with editorial policy. Link density is a review heuristic without a justified target. |
| `content-broken-html` | 0 → 3 | `content/semantic-authoring` (document), discrete | Score concrete authored defects in element associations or markup. Heuristic display concerns are separate. |
| `content-meta-in-body` | 0 → 3 | `content/semantic-authoring` (document), discrete | A metadata field in body markup is a verified authoring problem only for the rule’s exact metadata types. Placement and other structural defects share this budget. |
| `content-mime-type` | 0 → 7 | `technical/document-type` (document), discrete | Check exact media type on an observable intended document. A header error is a joint vote with the transport type check. Meta-only authoring notes require separate review. |
| `content-duplicate-description` | 0 → 7 | `content/duplicate-representation` (document), discrete | Only an observed peer comparison contributes. Absence and length already belong to separate diagnostic or title profile. |
| `content-heading-hierarchy` | 0 → 3 | `a11y/heading-order` (document), discrete | Compare authored heading levels on a document with headings. No required editorial heading count. |
| `content-heading-length` | 0 → 0 | Evidence only | Report nonempty headings with Sonjoo length below 10 or above 70 UTF-16 code units. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `content-heading-unique` | 0 → 0 | Evidence only | Find duplicate non-empty heading text in a document, ignoring case. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `content-text-html-ratio` | 0 → 0 | Evidence only | Measure the collected document’s text/HTML UTF-16-unit ratio and compare against local content-to-markup heuristics. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `content-title-same-as-h1` | 0 → 0 | Evidence only | Compare normalized page title and first document H1; warn on identical content according to Sonjoo’s editorial policy. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `content-title-same-as-description` | 0 → 0 | Evidence only | Compare normalized page title and meta description; warn on identical content according to Sonjoo’s editorial policy. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `content-title-pixel-width` | 0 → 0 | Evidence only | Estimate title display width using a fixed character-interpolation model and report local thresholds, without promising any search-engine presentation. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `content-description-pixel-width` | 0 → 0 | Evidence only | Estimate description display width using a fixed character-interpolation model and report local thresholds, without promising any search-engine presentation. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `content-duplicate-exact` | 4 → 7 | `content/duplicate-representation` (document), discrete | Compare normalized visible body text on eligible crawled pages. Text below the comparison minimum remains uncompared. |
| `content-duplicate-near` | 0 → 7 | `content/duplicate-representation` (document), discrete | Bounded near-duplicate similarity describes whether these observed representations stand apart. Treat proximity as local, never a search penalty. |
| `content-duplicate-h1` | 0 → 7 | `content/duplicate-representation` (document), discrete | Use exact duplicates among comparable available headings. Other headline and body duplicates share one population budget. |
| `content-mojibake` | 0 → 0 | Evidence only | Detect recognizable encoding-corruption sequences in visible prose, excluding code examples, scripts and non-prose containers. A defect needs context, intent or manual verification beyond the captured clue. |
| `content-unrendered-markup` | 0 → 0 | Evidence only | Detect common Markdown delimiters shipping literally in visible prose and ignore samples intentionally marked as code. A defect needs context, intent or manual verification beyond the captured clue. |
| `content-placeholder-text` | 0 → 3 | `content/published-placeholders` (document), discrete | Score only concrete unresolved template delimiters in body text. Author *notes* need editorial review. |
| `content-stale-copyright` | 0 → 0 | Evidence only | Compare footer copyright years or ranges against the captured audit clock encoded in Unix milliseconds. A defect needs context, intent or manual verification beyond the captured clue. |
| `content-date-agreement` | 0 → 1 | `content/observable-editorial-dates` (document), discrete | Compare an explicit schema publication year with authored datetime years. URL years and absent authoring pairs do not count as evidence. |
| `content-hidden-text` | 0 → 0 | Evidence only | Identify long body text hidden by recognized inline CSS declarations, excluding expected accessibility and overlay components. A defect needs context, intent or manual verification beyond the captured clue. |
| `content-thin-vs-site` | 0 → 0 | Evidence only | Compare body length to the median for a same-kind crawl cohort. Warn if the measured page is shorter than half the median. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `content-title-pattern` | 0 → 0 | Evidence only | Infer a recurring title suffix across a sufficient titled crawl and flag a measured title that diverges. The threshold is a review aid and lacks verified effect or page-purpose applicability. |

## a11y

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/a11y.json) · [WCAG 2.2][wcag], [ARIA][aria], [Accessible Name][accname]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `a11y-aria-labels` | 4 → 10 | `a11y/other-control-names` (document), binary | Match observable interactive element name evidence. Button/link/input defects have dedicated measures, so score only the remaining covered native or explicit controls. |
| `a11y-color-contrast` | 0 → 7 | `a11y/color-contrast` (document), binary | Use only recorded rendered contrast checks with applicable assessed elements. Static colors and uncertain comparisons cannot affect the score. |
| `a11y-focus-visible` | 0 → 0 | Evidence only | Flag styles that remove focus indicators without an evident replacement. A defect needs context, intent or manual verification beyond the captured clue. |
| `a11y-form-labels` | 4 → 10 | `a11y/form-control-labels` (document), binary | A form-control population exists when at least one match was checked. Missing an accessible name is a binary defect inside the page. |
| `a11y-heading-order` | 0 → 3 | `a11y/heading-order` (document), discrete | Use observable authored heading order. A lack of headings alone does not establish a structural defect. |
| `a11y-landmark-regions` | 0 → 3 | `a11y/landmark-structure` (document), discrete | Score confirmed duplicate main landmarks only. Omitting other optional landmarks does not establish a defect. |
| `a11y-link-text` | 0 → 7 | `a11y/link-names` (document), binary | Use verified absence of an accessible name in captured rendered links. Generic but named anchor copy and unmeasured rendering remain outside this criterion. |
| `a11y-skip-link` | 0 → 0 | Evidence only | Look for a recognizable keyboard bypass link that resolves to a present in-document target when the source contains site navigation or a large header. A defect needs context, intent or manual verification beyond the captured clue. |
| `a11y-table-headers` | 0 → 7 | `a11y/table-associations` (document), discrete | Use actual candidate data tables. Missing header association is a defect; optional markup advice is minor. |
| `a11y-touch-targets` | 0 → 7 | `a11y/pointer-targets` (document), binary | Use recorded computed target geometry and applicable element comparisons. A static guessed dimension is outside this score. |
| `a11y-video-captions` | 0 → 10 | `a11y/captions-availability` (document), binary | Use positively observed applicable native audiovisual captures. Ambiguous silent/embedded or unplayed media never become confirmed failures. |
| `a11y-zoom-disabled` | 4 → 10 | `a11y/zoom-access` (document), discrete | Find viewport declarations that explicitly disable zoom or limit maximum scale below two. |
| `a11y-iframe-title` | 0 → 7 | `a11y/embedded-frame-name` (document), binary | An observed embedded browsing context needs an accessible identity, except when the rule excludes it. |
| `a11y-object-alt` | 0 → 10 | `a11y/image-alternatives` (document), binary | A measured applicable object without alternative representation is a binary defect. |
| `a11y-empty-heading` | 0 → 3 | `a11y/heading-content` (document), binary | An exposed empty heading impairs document navigation. Hidden or absent headings are outside scope. |
| `a11y-input-image-alt` | 0 → 10 | `a11y/image-alternatives` (document), binary | An image control needs an accessible equivalent. Correlated missing alternatives on the same document share one budget. |
| `a11y-main-landmark` | 0 → 3 | `a11y/landmark-structure` (document), discrete | Inspect observed page region navigation. Multiple exposed main landmarks are a minor structural observation. |
| `a11y-list-structure` | 0 → 7 | `a11y/list-associations` (document), binary | Verify authored relationships of actual list structures without credit for unrelated markup. |
| `a11y-duplicate-id` | 0 → 7 | `a11y/reference-integrity` (document), discrete | Only actual ambiguous accessibility references constitute a defect. Unreferenced duplicate IDs remain authoring advice. |
| `a11y-tabindex-positive` | 0 → 7 | `a11y/keyboard-navigation` (document), discrete | An explicit positive order override is a limited navigation-maintenance issue. It does not prove a specific keyboard trap. |
| `a11y-accesskey-unique` | 0 → 7 | `a11y/keyboard-navigation` (document), discrete | Check explicit competing access-key hints within the eligible control population. Do not claim a browser assigned the key. |
| `a11y-form-multiple-labels` | 0 → 0 | Evidence only | Report multiple explicit labels for a single native labelable control as an editorial review signal. A defect needs context, intent or manual verification beyond the captured clue. |
| `a11y-aria-valid` | 0 → 10 | `a11y/aria-integrity` (document), discrete | Use established incompatible values/roles in authored accessibility semantics. |
| `a11y-aria-hidden-focusable` | 0 → 10 | `a11y/accessible-document-root` (document), discrete | A focusable element hidden from accessibility is observable independently from a missing name. Group hiding failures so a whole hidden document is charged once. |
| `a11y-svg-img-alt` | 0 → 10 | `a11y/image-alternatives` (document), binary | An SVG explicitly exposed as an image requires an accessible name. Other SVG uses do not set a denominator. |
| `a11y-presentation-role-conflict` | 0 → 10 | `a11y/aria-integrity` (document), discrete | Authoring presentational roles on focusable controls produces a verified static conflict, not proof of actual hiding. |
| `a11y-valid-lang-element` | 0 → 7 | `a11y/document-language` (document), binary | Validate explicit language overrides. No optional overrides is outside scope. |
| `a11y-redundant-alt` | 0 → 10 | `a11y/image-alternatives` (document), discrete | Exact repetition of nearby text affects reading; treat this as minor within the alternative-text budget. |
| `a11y-table-caption` | 0 → 7 | `a11y/table-associations` (document), discrete | A missing authored caption is a minor inspection signal on a candidate data table only. |
| `a11y-identical-links-purpose` | 0 → 0 | Evidence only | Report same link label mapped to different destinations. A defect needs context, intent or manual verification beyond the captured clue. |
| `a11y-label-name-mismatch` | 0 → 7 | `a11y/control-label-integrity` (document), discrete | Compare observed visible label text and accessible name for named controls without inferring contextual keyboard use. |
| `a11y-button-name` | 0 → 10 | `a11y/button-names` (document), binary | Count inspected controls; a verified unnamed button is a binary defect. No buttons contribute nothing. |
| `a11y-autocomplete` | 0 → 3 | `a11y/autocomplete-purpose` (document), discrete | Use exact declared input purpose in a narrow subset. Missing values are a limited authoring concern rather than inferred personal-data handling. |
| `a11y-xml-lang-mismatch` | 0 → 7 | `a11y/document-language` (document), discrete | Two explicit conflicting declarations provide language-policy evidence. No XML declaration is needed for ordinary HTML. |
| `a11y-aria-hidden-body` | 4 → 10 | `a11y/accessible-document-root` (document), discrete | Fail when document or body root is flagged aria-hidden. |
| `a11y-aria-required` | 0 → 10 | `a11y/aria-integrity` (document), binary | Do not lower the penalty based on the raw warning label when an observed authored role lacks a required semantic property. |
| `a11y-axe-names` | 0 → 10 | `a11y/other-control-names` (document), binary | Browser verifies naming for additional roles and accessible link names. Uncertain review entries do not establish failure. |
| `a11y-axe-landmarks` | 0 → 3 | `a11y/landmark-structure` (document), binary | Browser verifies structural landmark defects. Uncertain review entries do not establish failure. |
| `a11y-axe-keyboard` | 0 → 7 | `a11y/keyboard-navigation` (document), binary | Browser verifies authored keyboard-related relationships. Uncertain review entries do not establish failure. |
| `a11y-axe-tables` | 0 → 7 | `a11y/table-associations` (document), binary | Browser verifies explicit table markup defects. Uncertain review entries do not establish failure. |
| `a11y-axe-lists` | 0 → 7 | `a11y/list-associations` (document), binary | Browser verifies confirmed invalid list relationships. Uncertain review entries do not establish failure. |
| `a11y-axe-media` | 0 → 7 | `a11y/motion-media` (document), binary | Measured visual movement, animation or replay limitations are independent of verified captions for observed audible media. Uncertain review entries do not establish failure. |
| `a11y-axe-frames` | 0 → 0 | Evidence only | Surface an axe frame result that requires manual review and preserve the engine's uncertainty. A defect needs context, intent or manual verification beyond the captured clue. |
| `a11y-axe-aria` | 0 → 10 | `a11y/aria-integrity` (document), binary | Browser records required, valid or coherent ARIA properties. Uncertain review entries do not establish failure. |
| `a11y-axe-language` | 0 → 7 | `a11y/document-language` (document), binary | Browser records verified language declaration problems. Uncertain review entries do not establish failure. |
| `a11y-axe-other` | 0 → 3 | `a11y/remaining-browser-accessibility` (document), binary | Score only known direct rendered defects in the published group. Uncertain review entries do not establish failure. |

## i18n

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/i18n.json) · [BCP 47][lang], [HTML][html], [localized versions][intl]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `i18n-content-language` | 0 → 0 | Evidence only | A bounded sample can suggest that the declared language differs from the main text. Human verification is required. |
| `i18n-lang-attribute` | 2 → 7 | `a11y/document-language` (document), discrete | Check the document language declaration and its BCP 47 syntax. A missing language fails Sonjoo’s language declaration policy and malformed syntax warns. |
| `i18n-hreflang` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Evaluate explicitly authored language declarations and comparable reciprocal relationships. No alternate declaration is an applicable population of zero. |
| `i18n-hreflang-return-links` | 2 → 3 | `i18n/locale-annotations` (document), discrete | Verify reciprocal HTML alternate links on collected peers. A local self-reference alone cannot establish return-link behavior. |
| `i18n-hreflang-to-noindex` | 0 → 0 | Evidence only | Detect an HTML hreflang declaration on a page whose Google-relevant indexing rule prohibits indexing. Ignore other crawler scopes and unknown directives. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `i18n-hreflang-to-non-canonical` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Use measured target responses, paired canonical identifiers, and confirmed relationships. Uncollected targets do not establish a clean result. |
| `i18n-hreflang-to-broken` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Use measured target responses, paired canonical identifiers, and confirmed relationships. Uncollected targets do not establish a clean result. |
| `i18n-hreflang-to-redirect` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Use measured target responses, paired canonical identifiers, and confirmed relationships. Uncollected targets do not establish a clean result. |
| `i18n-hreflang-conflicting` | 2 → 3 | `i18n/locale-annotations` (document), discrete | Identify valid locale codes assigned to multiple distinct valid destinations. Shared targets across locale codes remain visible without constituting conflicting destinations. |
| `i18n-hreflang-relative-url` | 2 → 3 | `i18n/locale-annotations` (document), discrete | Require annotated targets to include an explicit HTTP(S) scheme and authority. |
| `i18n-hreflang-x-default` | 0 → 0 | Evidence only | Report whether an optional fallback is present and whether it shares a URL with a normal language. Both configurations are permitted. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `i18n-hreflang-lang-mismatch` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Compare explicit valid root and alternate language labels. Exclude absent or non-comparable pairs. |
| `i18n-hreflang-multiple-methods` | 0 → 0 | Evidence only | Distinguish HTML-only, Link-header-only, both or no observed annotation delivery. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `i18n-hreflang-incoming-invalid` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Evaluate explicitly authored language declarations and comparable reciprocal relationships. No alternate declaration is an applicable population of zero. |

## crawl

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/crawl.json) · [robots][robots], [sitemaps][maps], [HTTP][http]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `crawl-schema-noindex-conflict` | 0 → 0 | Evidence only | Flag a noindex directive alongside recognized Schema.org types that may be used in structured search features, without deciding eligibility. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `crawl-pagination-canonical` | 0 → 7 | `core/canonical-consistency` (document), discrete | A verified paginated page declaring a different page as preferred supplies an overlapping canonical contradiction. Optional missing canonical stays outside scope. |
| `crawl-sitemap-domain` | 0 → 7 | `technical/sitemap-structure` (origin), discrete | Inspect the encoded same-site location requirement for the observed sitemap profile. Explicit alternatives are reviewed separately. |
| `crawl-noindex-in-sitemap` | 0 → 0 | Evidence only | Flag a noindexed URL that is also included as a sitemap location. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `crawl-indexability-conflict` | 0 → 0 | Evidence only | Compare observed Googlebot robots access and supported noindex evidence. A robots HTTP 4xx response other than 429 imposes no restrictions, while a failed measurement leaves policy unknown. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `crawl-canonical-redirect` | 4 → 7 | `core/canonical-consistency` (document), discrete | Follow the canonical destination and flag redirects or an HTTP error. |
| `crawl-sitemap-url-limit` | 2 → 3 | `crawl/sitemap-bounds` (origin), discrete | Check captured sitemap documents against the URL or child sitemap count limit and record whether inventory is complete. |
| `crawl-sitemap-size-limit` | 2 → 3 | `crawl/sitemap-bounds` (origin), discrete | Check captured sitemap documents against the uncompressed size limit and record whether inventory is complete. |
| `crawl-sitemap-duplicate-urls` | 0 → 1 | `crawl/sitemap-redundancy` (origin), discrete | Charge repeated exact URL inventory once per origin. Separate confirmed redundant entries from missing or partial observations. |
| `crawl-sitemap-orphan-urls` | 0 → 0 | Evidence only | Detect sitemap-only URLs with no incoming crawlable anchor in the observed graph. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `crawl-blocked-resources` | 0 → 0 | Evidence only | Flag robots Disallow patterns that may block ordinary rendering asset directories or CSS/JS extensions. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `crawl-blocked-images` | 0 → 3 | `crawl/image-crawl-policy` (document), discrete | Score a verified block on used same-origin images under the product’s common discovery policy. Keep searched-site intent separate. |
| `crawl-crawl-delay` | 0 → 0 | Evidence only | Surface an excessive Crawl-delay directive and distinguish it from a Google indexing rule. A defect needs context, intent or manual verification beyond the captured clue. |
| `crawl-sitemap-in-robotstxt` | 0 → 0 | Evidence only | Observe whether an existing robots file advertises a sitemap URL. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `crawl-pagination-broken` | 0 → 3 | `crawl/pagination-navigation` (document), discrete | Use authored malformed, self, or contradictory navigation links of an observed sequence. No optional relations are required. |
| `crawl-pagination-loop` | 0 → 3 | `crawl/pagination-navigation` (document), discrete | Use authored malformed, self, or contradictory navigation links of an observed sequence. No optional relations are required. |
| `crawl-pagination-sequence` | 0 → 3 | `crawl/pagination-navigation` (document), discrete | Use authored malformed, self, or contradictory navigation links of an observed sequence. No optional relations are required. |
| `crawl-pagination-noindex` | 0 → 0 | Evidence only | Find applicable Google noindex on pages explicitly connected by pagination relations. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `crawl-pagination-orphaned` | 0 → 0 | Evidence only | Identify page-number-shaped URLs that omit both pagination link relations. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `crawl-sitemap-lastmod` | 0 → 1 | `crawl/sitemap-dating` (origin), discrete | Observe only invalid or implausibly future authored lastmod fields. Vacancy and synchronized changes are outside the measured population. |
| `crawl-pagination-isolated` | 0 → 3 | `links/observed-isolation` (document), discrete | Use the exact measured linked/disconnected relation. Keep the related source count within a single observed-graph budget. |
| `crawl-sitemap-non-200` | 0 → 7 | `crawl/sitemap-targets` (origin), discrete | Record measured unhealthy destinations in a sitemap rather than guessing about uncollected pages. Current coverage and terminal evidence determine whether clean results can vote. |
| `crawl-sitemap-non-canonical` | 2 → 7 | `crawl/sitemap-targets` (origin), discrete | Detect sitemap entries that declare another URL as canonical. No discovered document after verified absent responses leaves no applicable entry. |
| `crawl-sitemap-disallowed` | 0 → 7 | `crawl/sitemap-targets` (origin), discrete | Record measured unhealthy destinations in a sitemap rather than guessing about uncollected pages. Current coverage and terminal evidence determine whether clean results can vote. |
| `crawl-sitemap-cross-duplicates` | 0 → 1 | `crawl/sitemap-redundancy` (origin), discrete | Charge repeated exact URL inventory once per origin. Separate confirmed redundant entries from missing or partial observations. |
| `crawl-canonical-to-noindex` | 4 → 7 | `core/canonical-consistency` (document), discrete | Check a separately declared canonical destination for observed noindex evidence. A destination without captured HTML or explicit directive evidence remains unverified. |
| `crawl-canonical-to-disallowed` | 4 → 7 | `core/canonical-consistency` (document), discrete | Check a separately declared canonical destination against an observed robots policy. Absent or self-referencing declarations have no separate destination. |
| `crawl-canonical-chain` | 0 → 7 | `core/canonical-consistency` (document), discrete | Use only an observed different next canonical in the same graph. A candidate that could not be collected remains unknown. |
| `crawl-canonical-loop` | 4 → 7 | `core/canonical-consistency` (document), discrete | Follow canonical URLs across crawled pages and detect cycles without a final destination. |
| `crawl-hreflang-to-noindex` | 2 → 3 | `i18n/locale-annotations` (document), discrete | Flag observed noindex restrictions on declared alternate targets. Preserve unchecked targets separately from verified absence of noindex. |
| `crawl-hreflang-to-disallowed` | 2 → 3 | `i18n/locale-annotations` (document), discrete | Flag alternate targets blocked under observed robots directives. Preserve unchecked targets separately from verified allow decisions. |
| `crawl-hreflang-disallowed-target` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Confirmed disallow on an authored incoming locale destination contributes through the locale budget. Missing incoming annotations are outside scope. |
| `crawl-hreflang-incoming-conflict` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Evaluate explicitly authored language declarations and comparable reciprocal relationships. No alternate declaration is an applicable population of zero. |
| `crawl-hreflang-reciprocity` | 0 → 3 | `i18n/locale-annotations` (document), discrete | Use measured target responses, paired canonical identifiers, and confirmed relationships. Uncollected targets do not establish a clean result. |
| `crawl-isolated-url` | 0 → 3 | `links/observed-isolation` (document), discrete | Use the exact measured linked/disconnected relation. Keep the related source count within a single observed-graph budget. |
| `crawl-canonical-form-drift` | 0 → 0 | Evidence only | Warn when a site mixes canonical schemes, host variants or trailing-slash styles. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `crawl-sitemap-date-drift` | 0 → 1 | `crawl/sitemap-dating` (origin), discrete | Compare present authored timestamps; small changes in another channel remain a minor issue and unpaired observations do not vote. |
| `crawl-pdf-size` | 0 → 1 | `crawl/linked-pdf-budget` (document), discrete | Use measured linked-resource bytes only, with bounded local guidance. Unavailable sizes cannot establish a clean population. |
| `crawl-indexable-not-in-sitemap` | 0 → 0 | Evidence only | Report a crawl-discovered eligible page absent from a fully observed sitemap inventory. This sample does not establish target suitability, purpose or complete feature behavior. |

## url

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/url.json) · [URI syntax][uri], [URL Standard][url]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `url-slug-keywords` | 0 → 0 | Evidence only | Distinguish descriptive words from an opaque numeric, generic or dynamic route. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-stop-words` | 0 → 0 | Evidence only | Apply an editorial cutoff to the share of common English stop words in slugs. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-uppercase` | 0 → 0 | Evidence only | Warn on uppercase ASCII letters in the path; percent-escape hex digits and the query are excluded. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-underscores` | 0 → 0 | Evidence only | Warn on literal underscores in the path. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-double-slash` | 0 → 0 | Evidence only | Find repeated literal slashes in a path. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-spaces` | 0 → 0 | Evidence only | Flag a percent-encoded space in the audited URL path or query. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-non-ascii` | 0 → 0 | Evidence only | Report non-ASCII code points in the decoded path or unparseable escapes. This sample does not establish target suitability, purpose or complete feature behavior. |
| `url-length` | 0 → 0 | Evidence only | Apply shorter-is-better URL length cutoffs to the full serialized URL. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-repetitive-path` | 0 → 0 | Evidence only | Find identical adjacent path segments irrespective of ASCII case. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-parameters` | 0 → 0 | Evidence only | Classify query complexity by parameter count and flag duplicate keys. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-session-ids` | 1 → 1 | `url/url-session-identifier` (document), discrete | Flag recognized session identifier parameters or session identifiers embedded in the path. |
| `url-tracking-params` | 0 → 0 | Evidence only | Recognize ordinary campaign tracking identifiers independent of key case. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-internal-search` | 0 → 0 | Evidence only | Heuristically identify likely internal search results from conventional query keys or search paths. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `url-http-https-duplicate` | 0 → 7 | `core/canonical-consistency` (document), discrete | Use verified preferred/served scheme disagreement for the same authority, path and query inside the canonical criterion. |

## mobile

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/mobile.json) · [HTML][html], [WCAG 2.2][wcag]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `mobile-font-size` | 0 → 0 | Evidence only | Flag small declared text sizes and tight line spacing as static readability signals. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `mobile-horizontal-scroll` | 0 → 7 | `mobile/mobile-reflow` (document), binary | Compare computed document overhang to the viewport on trusted mobile renders. Authored width is a suspicion, not measured overflow. |
| `mobile-interstitials` | 0 → 0 | Evidence only | Report full-screen fixed elements or popup signals for review. The threshold is a review aid and lacks verified effect or page-purpose applicability. |
| `mobile-viewport-width` | 2 → 3 | `mobile/mobile-viewport` (document), discrete | Flag a fixed numeric viewport width in place of device-width. |
| `mobile-multiple-viewports` | 2 → 3 | `mobile/mobile-viewport` (document), discrete | Detect conflicting or repeated viewport metadata tags. |
| `mobile-image-maps` | 0 → 0 | Evidence only | Report coordinate-based image map elements as a review signal for small screens. A defect needs context, intent or manual verification beyond the captured clue. |
| `mobile-viewport-content` | 0 → 3 | `mobile/mobile-viewport` (document), discrete | Score direct verified viewport directives rather than a viewport-shaped text pattern. The same issue shares the viewport budget. |
| `mobile-parity-content` | 0 → 7 | `mobile/mobile-content-parity` (document), discrete | Use measured large differences in paired render copy/link populations as one content availability signal. Legitimate user-agent adaptation may explain warning-level differences. |
| `mobile-parity-title` | 0 → 3 | `mobile/mobile-document-metadata` (document), discrete | Compare present paired effective title/description. Missing optional source description is excluded and unobserved mobile render stays unknown. |
| `mobile-parity-canonical` | 4 → 7 | `core/canonical-consistency` (document), discrete | Compare desktop and mobile render evidence for canonical annotation. |
| `mobile-parity-structured-data` | 0 → 3 | `mobile/paired-structured-data` (document), discrete | Use measured desktop and mobile representation disclosure for authored features only. |
| `mobile-parity-links` | 0 → 7 | `mobile/mobile-content-parity` (document), discrete | Use measured large differences in paired render copy/link populations as one content availability signal. Legitimate user-agent adaptation may explain warning-level differences. |
| `mobile-separate-urls` | 0 → 3 | `mobile/mobile-relations` (document), discrete | Observe an authored mobile alternate and its return signal, excluding responsive pages without an alternate. |

## legal

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/legal.json) · [HTML dialog element][dialog], [HTTP cookies][cookies]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `legal-cookie-consent` | 0 → 1 | `legal/observed-cookie-choice` (document), binary | Inspect the explicitly authored native dialog for configured choice controls. Evidence establishes that the author supplied a visible affordance only. Runtime effectiveness, consent validity, storage timing and legal compliance remain unverified. |

## eeat

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/eeat.json) · [HTML][html], [Schema.org][schema], [publication dates][dates]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `eeat-about-page` | 0 → 0 | Evidence only | Find recognizable internal About navigation, including absolute same-origin links, and expose their authored destination and placement. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `eeat-affiliate-disclosure` | 0 → 1 | `eeat/observable-commercial-disclosure` (document), discrete | Score captured disclosure text only when an authored HTTP(S) link declares rel=sponsored. Inferred partner URLs and uninspected disclosure links stay diagnostic or unmeasured. This measures authoring cues, with no conclusion about visibility, truth, or compliance. |
| `eeat-author-byline` | 0 → 3 | `eeat/observable-attribution` (document), discrete | Measure declared author attribution only on identified editorial content. Co-occurring name metadata does not establish identity. |
| `eeat-author-expertise` | 0 → 0 | Evidence only | Record observable credential or author job-title signals on an article or guide and request manual review when no clear indicator is present. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-citations` | 0 → 0 | Evidence only | Identify recognized citation-domain signals in editorial body links and request human review when no recognized meaningful citation can be measured. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-contact-page` | 0 → 0 | Evidence only | Record recognizable contact navigation and detected contact methods. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `eeat-content-dates` | 0 → 1 | `eeat/observable-publication-date` (document), discrete | Measure publication indicators on identified editorial content. General requests and non-editorial documents are excluded. |
| `eeat-disclaimers` | 0 → 0 | Evidence only | Record generic and topic-specific disclaimer language and compare it with supported sensitive-topic keyword matches. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-editorial-policy` | 0 → 0 | Evidence only | Record linked editorial policy and observable reviewing or correction signals. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `eeat-physical-address` | 0 → 0 | Evidence only | Record possible local business address evidence. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-privacy-policy` | 0 → 0 | Evidence only | Recognize discoverable privacy policy navigation from authored labels and paths, including common accessibility labels. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-terms-of-service` | 0 → 0 | Evidence only | Record detectable terms links and flag their absence on apparent commerce, membership, or user-content pages for review. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-trust-signals` | 0 → 0 | Evidence only | Inventory candidate trust claims or markup and report the case where none was found. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-ymyl-detection` | 0 → 0 | Evidence only | Report candidate sensitive topics from English keyword counts in title, description and primary text. A defect needs context, intent or manual verification beyond the captured clue. |
| `eeat-geo-meta` | 0 → 0 | Evidence only | Record the presence of legacy geo.region, geo.placename, geo.position and icbm metadata. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `eeat-nap-consistency` | 0 → 0 | Evidence only | Compare authored phone and addresses under the same organization name across observed crawled pages, preserving multilingual names. A defect needs context, intent or manual verification beyond the captured clue. |

## redirect

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/redirect.json) · [HTTP][http], [HTML refresh][refresh]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `redirect-meta-refresh` | 0 → 1 | `redirect/refresh-navigation` (document), discrete | Measure an explicitly authored non-HTTP-status navigation delay as a minor delivery recommendation. Legitimate self-refresh is not assessed. |
| `redirect-javascript` | 0 → 0 | Evidence only | Identify likely inline JavaScript navigation while allowing simple reads of the window location. A defect needs context, intent or manual verification beyond the captured clue. |
| `redirect-http-refresh` | 0 → 1 | `redirect/refresh-navigation` (document), discrete | Measure an explicitly authored non-HTTP-status navigation delay as a minor delivery recommendation. Legitimate self-refresh is not assessed. |
| `redirect-loop` | 4 → 7 | `redirect/redirect-delivery` (document), discrete | Identify a repeated destination in a collected page redirect trace. Emit a finding for a loop discovered during a normal crawl while preserving the transport error and incomplete page coverage. |
| `redirect-type` | 0 → 0 | Evidence only | Distinguish temporary redirect status codes from permanent moves based on real observed hops. A defect needs context, intent or manual verification beyond the captured clue. |
| `redirect-navigation-chain` | 0 → 0 | Evidence only | Warn on two or more observed page redirects to a verified successful destination. Group repairs with the same source and destination and leave loops and broken targets to their own checks. |
| `redirect-broken` | 4 → 7 | `redirect/redirect-delivery` (document), discrete | Find redirect chains which end at an HTTP 4xx or 5xx response. |
| `redirect-resource` | 0 → 0 | Evidence only | Flag HTTP resource references embedded in an HTTPS document. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `redirect-case-normalization` | 0 → 0 | Evidence only | Report a canonical differing from the current URL only in ASCII letters of the path. Ignore equivalent percent-escape spelling. A defect needs context, intent or manual verification beyond the captured clue. |
| `redirect-resource-broken` | 0 → 7 | `js/rendered-resource-delivery` (document), discrete | Compare observed resource redirect traces with relevant assets. Keep overlapping terminal and loop consequences within one delivery criterion. |
| `redirect-resource-loop` | 0 → 7 | `js/rendered-resource-delivery` (document), discrete | Compare observed resource redirect traces with relevant assets. Keep overlapping terminal and loop consequences within one delivery criterion. |
| `redirect-resource-chain` | 0 → 1 | `redirect/rendered-resource-redirect-cost` (document), discrete | Observe actual chained HTTP resource hops independently from a failed response. No resource trace means no measured score. |

## geo

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/geo.json) · [robots][robots], [JSON-LD 1.1][jsonld], [Schema.org][schema]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `geo-semantic-html` | 0 → 0 | Evidence only | Inventory selected semantic HTML element types present in the document. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-content-structure` | 0 → 0 | Evidence only | Inventory heading sequence, main and article elements, paragraph text, lists and tables. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-ai-bot-access` | 0 → 0 | Evidence only | Evaluate the fetched robots rules for each probed crawler product and the audited URL. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-llms-txt` | 0 → 1 | `geo/published-policy-links` (origin), discrete | Inspect only an expressly authored reference. Confirmed missing or invalid linked resources affect this criterion. Missing conventional files and optional formats are excluded. |
| `geo-schema-drift` | 0 → 3 | `geo/machine-visible-consistency` (document), discrete | Compare known primary entity fields with captured visible content. Uncertain correspondence and optional absent schema do not affect a score. |
| `geo-content-signals` | 0 → 1 | `geo/published-access-policy-syntax` (origin), discrete | Only internal contradictions or syntax of opted-in directives matter. The selected owner preference is never a defect. |
| `geo-ai-preferences` | 0 → 0 | Evidence only | Content-Usage declarations are optional. Preferences, syntax and conflicts carry no scoring weight. |
| `geo-noai-signals` | 0 → 0 | Evidence only | Inventory recognized noai and noimageai tokens in probed robots declarations. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-agents-md` | 0 → 0 | Evidence only | Probe selected paths for optional AGENTS.md text. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-well-known` | 0 → 0 | Evidence only | Record response evidence and JSON objects at selected optional agent integration paths. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-rsl-license` | 0 → 1 | `geo/published-policy-links` (origin), discrete | Check syntax and verified target availability of explicitly authored licensing references. Terms and interpretations remain evidence only. |
| `geo-markdown-response` | 0 → 0 | Evidence only | Detect optional Markdown through HTTP content negotiation or the conventional origin index.md probe. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-markdown-page` | 0 → 0 | Evidence only | Detect optional Markdown through HTTP content negotiation or a conventional sibling probe for a non-root page. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |
| `geo-pay-per-crawl` | 0 → 0 | Evidence only | Record HTTP 402 and any observed payment-related metadata. The optional feature or preference may legitimately differ. Presence or an owner-selected value does not measure health. |

## htmlval

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/htmlval.json) · [HTML syntax][html-syntax]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `htmlval-missing-doctype` | 2 → 3 | `htmlval/document-standards-mode` (document), binary | Measure literal modern document declaration. Allowed legacy-compatible cases and browser recovery have separate evidence. |
| `htmlval-missing-charset` | 0 → 3 | `htmlval/character-set-provision` (document), discrete | Check for an observed declared usable encoding. Valid transport-only declarations do not lose points. |
| `htmlval-invalid-head` | 2 → 3 | `htmlval/document-structure` (document), discrete | Measure verified authored structure and allowed content in the canonical HTML processing model. Related source recovery and structure findings share a budget. |
| `htmlval-noscript-in-head` | 0 → 3 | `htmlval/document-structure` (document), discrete | Measure verified authored structure and allowed content in the canonical HTML processing model. Related source recovery and structure findings share a budget. |
| `htmlval-multiple-heads` | 2 → 3 | `htmlval/document-structure` (document), discrete | Measure verified authored structure and allowed content in the canonical HTML processing model. Related source recovery and structure findings share a budget. |
| `htmlval-size-limit` | 0 → 0 | Evidence only | Measure UTF-8 bytes of the collected HTML string and report size tiers for delivery overhead. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `htmlval-lorem-ipsum` | 0 → 0 | Evidence only | Flag explicit conventional lorem-ipsum phrases in visible body copy. Matched Latin phrases can be intentional editorial content. |
| `htmlval-multiple-titles` | 0 → 3 | `htmlval/document-metadata-structure` (document), discrete | Observed dead or conflicting document metadata is a distinct authoring issue. Missing optional metadata is excluded. |
| `htmlval-multiple-descriptions` | 0 → 3 | `htmlval/document-metadata-structure` (document), discrete | Observed dead or conflicting document metadata is a distinct authoring issue. Missing optional metadata is excluded. |
| `htmlval-title-outside-head` | 0 → 3 | `htmlval/document-metadata-structure` (document), discrete | Observed dead or conflicting document metadata is a distinct authoring issue. Missing optional metadata is excluded. |
| `htmlval-base-url` | 0 → 7 | `htmlval/base-url-consistency` (document), discrete | Check the observed base declarations that affect resolution. Missing optional base and valid relative base remain sound. |
| `htmlval-body-structure` | 0 → 3 | `htmlval/document-structure` (document), discrete | Measure verified authored structure and allowed content in the canonical HTML processing model. Related source recovery and structure findings share a budget. |

## js

[Native evidence, applicability and fixtures](../tests/fixtures/rule_validation/js.json) · [HTML][html], [HTTP][http], [Performance Timeline][performance]

| Rule | Old → current | Criterion and scope | Observation policy |
| --- | ---: | --- | --- |
| `js-rendered-title` | 4 → 7 | `core/document-title` (document), discrete | Require a non-blank title in the document after JavaScript runs. |
| `js-rendered-description` | 2 → 3 | `core/document-description` (document), discrete | Require a non-blank meta description in the document after JavaScript runs. |
| `js-rendered-h1` | 0 → 3 | `core/document-heading` (document), discrete | A clear top-level authored or effective heading helps navigation on public documents. Effective rendered evidence supersedes the corresponding source observation. |
| `js-rendered-canonical` | 0 → 0 | Evidence only | Require a non-blank canonical reference in the document after JavaScript runs. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `js-canonical-mismatch` | 4 → 7 | `core/canonical-consistency` (document), discrete | Compare the document's canonical reference before and after JavaScript; report a change without making a claim about indexing. |
| `js-noindex-mismatch` | 0 → 0 | Evidence only | Detect a change in the effective Googlebot noindex or nofollow directive between the source HTML and rendered document. The verified delivery/indexing guard handles public eligibility once. Owner intent is needed to interpret other restrictions. |
| `js-title-modified` | 0 → 0 | Evidence only | Compare the document's title before and after JavaScript; report a change without making a claim about indexing. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `js-description-modified` | 0 → 0 | Evidence only | Compare the document's meta description before and after JavaScript; report a change without making a claim about indexing. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `js-h1-modified` | 0 → 0 | Evidence only | Compare the document's H1 before and after JavaScript; report a change without making a claim about indexing. This reported symptom overlaps a better-supported or scope-specific criterion. Keep it visible without assigning another budget. |
| `js-rendered-content` | 0 → 0 | Evidence only | Compare bounded primary-text samples from the response and rendered DOM. Report observed additions, removals and frame evidence without treating client-rendered content as a defect. |
| `js-rendered-links` | 0 → 0 | Evidence only | Flag a page whose JavaScript adds most of its anchor elements. This sample does not establish target suitability, purpose or complete feature behavior. |
| `js-blocked-resources` | 0 → 3 | `js/resource-crawl-policy` (document), discrete | Use measured robots decisions for actually loaded scripts rather than file suffix guesses. |
| `js-ssr-check` | 0 → 0 | Evidence only | Report whether the observed primary text was already available in the initial response. A matching sample cannot identify the server's rendering strategy. |
| `js-console-errors` | 2 → 3 | `js/rendered-script-execution` (document), discrete | Distinguish an uncaught JavaScript exception from a console error diagnostic. |
| `js-failed-requests` | 0 → 7 | `js/rendered-resource-delivery` (document), discrete | Use confirmed HTTP defects on browser-loaded scripts, stylesheets or documents. Other resource types stay in their applicable delivery criteria. Script delivery and resource redirects share a budget. |
| `js-document-write` | 0 → 0 | Evidence only | Detect source patterns resembling inline calls to document.write or document.writeln in script code. This sample does not establish target suitability, purpose or complete feature behavior. |
| `js-ajax-crawling-scheme` | 0 → 0 | Evidence only | Report legacy hashbang URLs or the AJAX crawling fragment directive as an advisory. A historical fragment convention cannot establish a rendering or delivery defect. |

[html]: https://html.spec.whatwg.org/
[html-syntax]: https://html.spec.whatwg.org/multipage/syntax.html
[links]: https://html.spec.whatwg.org/multipage/links.html
[images]: https://html.spec.whatwg.org/multipage/embedded-content.html
[dialog]: https://html.spec.whatwg.org/multipage/interactive-elements.html#the-dialog-element
[refresh]: https://html.spec.whatwg.org/multipage/semantics.html#attr-meta-http-equiv-refresh
[canon]: https://www.rfc-editor.org/rfc/rfc6596.html
[http]: https://www.rfc-editor.org/rfc/rfc9110.html
[cache]: https://www.rfc-editor.org/rfc/rfc9111.html
[robots]: https://www.rfc-editor.org/rfc/rfc9309.html
[maps]: https://www.sitemaps.org/protocol.html
[uri]: https://www.rfc-editor.org/rfc/rfc3986.html
[url]: https://url.spec.whatwg.org/
[cookies]: https://www.rfc-editor.org/rfc/rfc6265.html
[lang]: https://www.rfc-editor.org/rfc/rfc5646.html
[aria]: https://www.w3.org/TR/wai-aria-1.2/
[accname]: https://www.w3.org/TR/accname-1.2/
[wcag]: https://www.w3.org/TR/WCAG22/
[csp]: https://www.w3.org/TR/CSP3/
[headers]: https://cheatsheetseries.owasp.org/cheatsheets/HTTP_Headers_Cheat_Sheet.html
[performance]: https://www.w3.org/TR/performance-timeline/
[vitals]: https://web.dev/articles/defining-core-web-vitals-thresholds
[fcp]: https://web.dev/articles/fcp
[schema]: https://schema.org/docs/schemas.html
[article-schema]: https://developers.google.com/search/docs/appearance/structured-data/article
[jsonld]: https://www.w3.org/TR/json-ld11/
[ogp]: https://ogp.me/
[intl]: https://developers.google.com/search/docs/specialty/international/localized-versions
[dates]: https://developers.google.com/search/docs/appearance/publication-dates
