//! Model 11 catalog. The evidence matrix documents the scoring scope of each rule.

use super::{Kind, Policy};

const fn scored(
    component: &'static str,
    category: &'static str,
    weight: u64,
    site_wide: bool,
    kind: Kind,
) -> Policy {
    Policy {
        component,
        category,
        weight,
        site_wide,
        kind,
    }
}

pub(super) fn spec(id: &str) -> Option<Policy> {
    use Kind::*;
    match id {
        "core-title-present" => Some(scored("document-title", "core", 4, false, SourceTitle)),
        "js-rendered-title" => Some(scored("document-title", "core", 4, false, RenderedTitle)),
        "core-description-present" => Some(scored(
            "document-description",
            "core",
            2,
            false,
            SourceDescription,
        )),
        "js-rendered-description" => Some(scored(
            "document-description",
            "core",
            2,
            false,
            RenderedDescription,
        )),
        "core-canonical-valid" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            CanonicalSyntax,
        )),
        "core-canonical-conflicting" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            CanonicalConflict,
        )),
        "core-canonical-multiple" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            CanonicalMultiple,
        )),
        "crawl-canonical-to-noindex" | "crawl-canonical-to-disallowed" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            CanonicalTarget,
        )),
        "crawl-canonical-loop" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            CanonicalLoop,
        )),
        "crawl-canonical-redirect" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            CanonicalRedirect,
        )),
        "js-canonical-mismatch" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            RenderCanonical,
        )),
        "mobile-parity-canonical" => Some(scored(
            "canonical-consistency",
            "core",
            4,
            false,
            MobileCanonical,
        )),
        "technical-robots-txt-valid" => {
            Some(scored("robots-syntax", "technical", 2, true, RobotsSyntax))
        }
        "technical-bad-content-type" => Some(scored("document-type", "technical", 4, false, Mime)),
        "cwv-lcp" => Some(scored("lab-loading", "perf", 2, false, Lab)),
        "cwv-cls" => Some(scored("lab-stability", "perf", 2, false, Lab)),
        "links-broken-internal" => Some(scored(
            "internal-link-delivery",
            "links",
            4,
            false,
            InternalLinks,
        )),
        "links-local-file" => Some(scored("local-file-reference", "links", 2, false, Outcome)),
        "images-broken" => Some(scored("image-delivery", "images", 4, false, ImageDelivery)),
        "images-alt-present" => Some(scored("image-alternatives", "images", 2, false, ImageAlt)),
        "security-https" => Some(scored("secure-delivery", "security", 8, false, Outcome)),
        "security-hsts" => Some(scored(
            "strict-transport",
            "security",
            4,
            false,
            HttpsHeader,
        )),
        "security-x-frame-options" => Some(scored(
            "frame-protection",
            "security",
            2,
            false,
            FrameProtection,
        )),
        "security-x-content-type-options" => Some(scored("nosniff", "security", 2, false, Outcome)),
        "security-form-https" => Some(scored(
            "secure-form-targets",
            "security",
            4,
            false,
            SecureForm,
        )),
        "security-mixed-content" => {
            Some(scored("mixed-content", "security", 4, false, MixedContent))
        }
        "security-cookie-flags" => Some(scored(
            "cookie-compatibility",
            "security",
            2,
            false,
            AuthCookie,
        )),
        "schema-valid" => Some(scored(
            "structured-data-syntax",
            "schema",
            2,
            false,
            JsonLdSyntax,
        )),
        "social-og-title" | "social-og-description" | "social-og-image" => Some(scored(
            "authored-share-fields",
            "social",
            1,
            false,
            OptionalSocial,
        )),
        "content-duplicate-exact" => Some(scored(
            "duplicate-representation",
            "content",
            4,
            false,
            ContentDuplication,
        )),
        "a11y-aria-labels" | "a11y-form-labels" => {
            Some(scored("interactive-names", "a11y", 4, false, ControlNames))
        }
        "a11y-zoom-disabled" => Some(scored("zoom-access", "a11y", 4, false, Outcome)),
        "a11y-aria-hidden-body" => Some(scored(
            "accessible-document-root",
            "a11y",
            4,
            false,
            Outcome,
        )),
        "i18n-lang-attribute" => Some(scored("document-language", "i18n", 2, false, Language)),
        "i18n-hreflang-relative-url" => {
            Some(scored("locale-annotations", "i18n", 2, false, LocaleUrl))
        }
        "i18n-hreflang-conflicting" => Some(scored(
            "locale-annotations",
            "i18n",
            2,
            false,
            LocaleConflict,
        )),
        "i18n-hreflang-return-links" => {
            Some(scored("locale-annotations", "i18n", 2, false, LocaleReturn))
        }
        "crawl-hreflang-to-noindex" | "crawl-hreflang-to-disallowed" => {
            Some(scored("locale-annotations", "i18n", 2, false, LocaleTarget))
        }
        "crawl-sitemap-url-limit" => {
            Some(scored("sitemap-bounds", "crawl", 2, true, SitemapEntries))
        }
        "crawl-sitemap-size-limit" => Some(scored("sitemap-bounds", "crawl", 2, true, SitemapSize)),
        "crawl-sitemap-non-canonical" => Some(scored(
            "sitemap-canonical-targets",
            "crawl",
            2,
            true,
            SitemapCanonical,
        )),
        "url-session-ids" => Some(scored(
            "url-session-identifier",
            "url",
            1,
            false,
            SessionUrl,
        )),
        "core-viewport-present" | "mobile-multiple-viewports" | "mobile-viewport-width" => {
            Some(scored("mobile-viewport", "mobile", 2, false, Viewport))
        }
        "redirect-loop" => Some(scored(
            "redirect-delivery",
            "redirect",
            4,
            false,
            RedirectLoop,
        )),
        "redirect-broken" => Some(scored(
            "redirect-delivery",
            "redirect",
            4,
            false,
            RedirectTarget,
        )),
        "htmlval-missing-doctype" => Some(scored("standards-mode", "htmlval", 2, false, Outcome)),
        "htmlval-multiple-heads" | "htmlval-invalid-head" => {
            Some(scored("html-head-structure", "htmlval", 2, false, HtmlHead))
        }
        "js-console-errors" => Some(scored(
            "rendered-script-execution",
            "js",
            2,
            false,
            JavascriptErrors,
        )),

        // Diagnostics have zero numeric weight.
        // core
        "core-title-length"
        | "core-description-length"
        | "core-canonical-present"
        | "core-favicon-present"
        | "core-h1-present"
        | "core-h1-single"
        | "core-canonical-header"
        | "core-nosnippet"
        | "core-robots-meta"
        | "core-title-unique"
        | "core-canonical-to-homepage"
        | "core-canonical-http-mismatch"
        | "core-canonical-loop"
        | "core-canonical-to-noindex"
        | "core-canonical-outside-head"
        | "core-canonical-attributes"
        | "core-canonical-external"
        | "core-robots-directive-mismatch" => None,
        // technical
        "technical-robots-txt-exists"
        | "technical-sitemap-exists"
        | "technical-sitemap-valid"
        | "technical-url-structure"
        | "technical-trailing-slash"
        | "technical-www-redirect"
        | "technical-404-page"
        | "technical-soft-404"
        | "technical-server-error"
        | "technical-4xx-non-404"
        | "technical-timeout"
        | "technical-empty-html"
        | "technical-form-get-method"
        | "technical-duplicate-gtm"
        | "technical-duplicate-ga"
        | "technical-consent-mode" => None,
        // perf
        "cwv-inp"
        | "cwv-ttfb"
        | "cwv-fcp"
        | "perf-dom-size"
        | "perf-css-file-size"
        | "perf-font-loading"
        | "perf-preconnect"
        | "perf-render-blocking"
        | "perf-lazy-above-fold"
        | "perf-lcp-hints"
        | "perf-text-compression"
        | "perf-brotli"
        | "perf-asset-compression"
        | "perf-cache-policy"
        | "perf-asset-cache-policy"
        | "perf-minify-css"
        | "perf-minify-js"
        | "perf-response-time"
        | "perf-http2"
        | "perf-page-weight"
        | "perf-js-file-size"
        | "perf-video-for-animations"
        | "perf-legacy-javascript"
        | "perf-image-encoding"
        | "perf-duplicate-js"
        | "perf-source-maps" => None,
        // links
        "links-external-valid"
        | "links-internal-present"
        | "links-nofollow-appropriate"
        | "links-anchor-text"
        | "links-depth"
        | "links-dead-end-pages"
        | "links-https-downgrade"
        | "links-external-count"
        | "links-invalid"
        | "links-tel-mailto"
        | "links-redirect-chains"
        | "links-orphan-pages"
        | "links-localhost"
        | "links-broken-fragment"
        | "links-excessive"
        | "links-onclick"
        | "links-whitespace-href"
        | "links-non-http-protocol"
        | "links-inbound-all-nofollow"
        | "links-inbound-mixed-follow"
        | "links-inbound-low-quality"
        | "links-inbound-anchor-text"
        | "links-nofollow-internal"
        | "links-weak-inbound"
        | "links-chrome-inbound" => None,
        // images
        "images-alt-quality"
        | "images-dimensions"
        | "images-lazy-loading"
        | "images-modern-format"
        | "images-size"
        | "images-responsive"
        | "images-figure-captions"
        | "images-filename-quality"
        | "images-inline-svg-size"
        | "images-picture-element"
        | "images-alt-length"
        | "images-background-seo" => None,
        // security
        "security-https-redirect"
        | "security-csp"
        | "security-external-links"
        | "security-permissions-policy"
        | "security-referrer-policy"
        | "security-leaked-secrets"
        | "security-password-http"
        | "security-protocol-relative"
        | "security-ssl-expiry"
        | "security-ssl-protocol"
        | "security-cookie-lifetime"
        | "security-coop"
        | "security-csp-xss"
        | "security-info-disclosure"
        | "security-paste-blocking"
        | "security-trusted-types"
        | "security-sri"
        | "security-obfuscated-script"
        | "security-brand-impersonation" => None,
        // schema
        "schema-present"
        | "schema-type"
        | "schema-required-fields"
        | "schema-article"
        | "schema-breadcrumb"
        | "schema-faq"
        | "schema-local-business"
        | "schema-organization"
        | "schema-product"
        | "schema-review"
        | "schema-video"
        | "schema-website-search"
        | "schema-entity-id"
        | "schema-rating-scope"
        | "schema-entity-conflict"
        | "schema-entity-dangling"
        | "schema-entity-type-drift"
        | "schema-entity-split" => None,
        // social
        "social-og-image-size"
        | "social-twitter-card"
        | "social-og-url"
        | "social-og-url-canonical"
        | "social-share-buttons"
        | "social-profiles" => None,
        // content
        "content-word-count"
        | "content-reading-level"
        | "content-keyword-stuffing"
        | "content-article-links"
        | "content-broken-html"
        | "content-meta-in-body"
        | "content-mime-type"
        | "content-duplicate-description"
        | "content-heading-hierarchy"
        | "content-heading-length"
        | "content-heading-unique"
        | "content-text-html-ratio"
        | "content-title-same-as-h1"
        | "content-title-same-as-description"
        | "content-title-pixel-width"
        | "content-description-pixel-width"
        | "content-duplicate-near"
        | "content-duplicate-h1"
        | "content-mojibake"
        | "content-unrendered-markup"
        | "content-placeholder-text"
        | "content-stale-copyright"
        | "content-date-agreement"
        | "content-hidden-text"
        | "content-thin-vs-site"
        | "content-title-pattern" => None,
        // a11y
        "a11y-color-contrast"
        | "a11y-focus-visible"
        | "a11y-heading-order"
        | "a11y-landmark-regions"
        | "a11y-link-text"
        | "a11y-skip-link"
        | "a11y-table-headers"
        | "a11y-touch-targets"
        | "a11y-video-captions"
        | "a11y-iframe-title"
        | "a11y-object-alt"
        | "a11y-empty-heading"
        | "a11y-input-image-alt"
        | "a11y-main-landmark"
        | "a11y-list-structure"
        | "a11y-duplicate-id"
        | "a11y-tabindex-positive"
        | "a11y-accesskey-unique"
        | "a11y-form-multiple-labels"
        | "a11y-aria-valid"
        | "a11y-aria-hidden-focusable"
        | "a11y-svg-img-alt"
        | "a11y-presentation-role-conflict"
        | "a11y-valid-lang-element"
        | "a11y-redundant-alt"
        | "a11y-table-caption"
        | "a11y-identical-links-purpose"
        | "a11y-label-name-mismatch"
        | "a11y-button-name"
        | "a11y-autocomplete"
        | "a11y-xml-lang-mismatch"
        | "a11y-aria-required" => None,
        // i18n
        "i18n-hreflang"
        | "i18n-hreflang-to-noindex"
        | "i18n-hreflang-to-non-canonical"
        | "i18n-hreflang-to-broken"
        | "i18n-hreflang-to-redirect"
        | "i18n-hreflang-x-default"
        | "i18n-hreflang-lang-mismatch"
        | "i18n-hreflang-multiple-methods"
        | "i18n-hreflang-incoming-invalid" => None,
        // crawl
        "crawl-schema-noindex-conflict"
        | "crawl-pagination-canonical"
        | "crawl-sitemap-domain"
        | "crawl-noindex-in-sitemap"
        | "crawl-indexability-conflict"
        | "crawl-sitemap-duplicate-urls"
        | "crawl-sitemap-orphan-urls"
        | "crawl-blocked-resources"
        | "crawl-blocked-images"
        | "crawl-crawl-delay"
        | "crawl-sitemap-in-robotstxt"
        | "crawl-pagination-broken"
        | "crawl-pagination-loop"
        | "crawl-pagination-sequence"
        | "crawl-pagination-noindex"
        | "crawl-pagination-orphaned"
        | "crawl-sitemap-lastmod"
        | "crawl-pagination-isolated"
        | "crawl-sitemap-non-200"
        | "crawl-sitemap-disallowed"
        | "crawl-sitemap-cross-duplicates"
        | "crawl-canonical-chain"
        | "crawl-hreflang-disallowed-target"
        | "crawl-hreflang-incoming-conflict"
        | "crawl-hreflang-reciprocity"
        | "crawl-isolated-url"
        | "crawl-canonical-form-drift"
        | "crawl-sitemap-date-drift"
        | "crawl-pdf-size" => None,
        // url
        "url-slug-keywords"
        | "url-stop-words"
        | "url-uppercase"
        | "url-underscores"
        | "url-double-slash"
        | "url-spaces"
        | "url-non-ascii"
        | "url-length"
        | "url-repetitive-path"
        | "url-parameters"
        | "url-tracking-params"
        | "url-internal-search"
        | "url-http-https-duplicate" => None,
        // mobile
        "mobile-font-size"
        | "mobile-horizontal-scroll"
        | "mobile-interstitials"
        | "mobile-image-maps"
        | "mobile-viewport-content"
        | "mobile-parity-content"
        | "mobile-parity-title"
        | "mobile-parity-structured-data"
        | "mobile-parity-links" => None,
        // legal
        "legal-cookie-consent" => None,
        // redirect
        "redirect-meta-refresh"
        | "redirect-javascript"
        | "redirect-http-refresh"
        | "redirect-type"
        | "redirect-resource"
        | "redirect-case-normalization"
        | "redirect-resource-broken"
        | "redirect-resource-loop"
        | "redirect-resource-chain" => None,
        // htmlval
        "htmlval-missing-charset"
        | "htmlval-noscript-in-head"
        | "htmlval-size-limit"
        | "htmlval-lorem-ipsum"
        | "htmlval-multiple-titles"
        | "htmlval-multiple-descriptions"
        | "htmlval-title-outside-head"
        | "htmlval-base-url" => None,
        // js
        "js-rendered-h1"
        | "js-rendered-canonical"
        | "js-noindex-mismatch"
        | "js-title-modified"
        | "js-description-modified"
        | "js-h1-modified"
        | "js-rendered-content"
        | "js-rendered-links"
        | "js-blocked-resources"
        | "js-ssr-check"
        | "js-failed-requests"
        | "js-document-write" => None,

        // Advisory evidence have zero numeric weight.
        // core
        "core-unavailable-after"
        | "core-obsolete-robots-directives"
        | "core-canonical-fragment" => None,
        // technical
        "technical-amp-pairing" => None,
        // perf
        "perf-unused-js" | "perf-unused-css" => None,
        // images
        "images-oversized-delivery" => None,
        // social
        "social-og-image-reachable"
        | "social-meta-multiple"
        | "social-twitter-attribute"
        | "social-duplicate-og" => None,
        // a11y
        "a11y-axe-names" | "a11y-axe-landmarks" | "a11y-axe-keyboard" | "a11y-axe-tables"
        | "a11y-axe-lists" | "a11y-axe-media" | "a11y-axe-frames" | "a11y-axe-aria"
        | "a11y-axe-language" | "a11y-axe-other" => None,
        // crawl
        "crawl-indexable-not-in-sitemap" => None,
        // mobile
        "mobile-separate-urls" => None,
        // eeat
        "eeat-about-page"
        | "eeat-affiliate-disclosure"
        | "eeat-author-byline"
        | "eeat-author-expertise"
        | "eeat-citations"
        | "eeat-contact-page"
        | "eeat-content-dates"
        | "eeat-disclaimers"
        | "eeat-editorial-policy"
        | "eeat-physical-address"
        | "eeat-privacy-policy"
        | "eeat-terms-of-service"
        | "eeat-trust-signals"
        | "eeat-ymyl-detection"
        | "eeat-geo-meta"
        | "eeat-nap-consistency" => None,
        // geo
        "geo-semantic-html"
        | "geo-content-structure"
        | "geo-ai-bot-access"
        | "geo-llms-txt"
        | "geo-schema-drift"
        | "geo-content-signals"
        | "geo-noai-signals"
        | "geo-agents-md"
        | "geo-well-known"
        | "geo-rsl-license"
        | "geo-markdown-response"
        | "geo-markdown-page"
        | "geo-pay-per-crawl" => None,
        // htmlval
        "htmlval-body-structure" => None,
        // js
        "js-ajax-crawling-scheme" => None,
        _ => None,
    }
}
