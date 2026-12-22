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
        "core-title-present" => Some(scored("document-title", "core", 7, false, SourceTitle)),
        "js-rendered-title" => Some(scored("document-title", "core", 7, false, RenderedTitle)),
        "core-description-present" => Some(scored(
            "document-description",
            "core",
            3,
            false,
            SourceDescription,
        )),
        "js-rendered-description" => Some(scored(
            "document-description",
            "core",
            3,
            false,
            RenderedDescription,
        )),
        "core-canonical-valid" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            CanonicalSyntax,
        )),
        "core-canonical-conflicting" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            CanonicalConflict,
        )),
        "core-canonical-multiple" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            CanonicalMultiple,
        )),
        "crawl-canonical-to-noindex" | "crawl-canonical-to-disallowed" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            CanonicalTarget,
        )),
        "crawl-canonical-loop" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            CanonicalLoop,
        )),
        "crawl-canonical-redirect" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            CanonicalRedirect,
        )),
        "js-canonical-mismatch" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            RenderCanonical,
        )),
        "mobile-parity-canonical" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            MobileCanonical,
        )),
        "technical-robots-txt-valid" => {
            Some(scored("robots-syntax", "technical", 3, true, RobotsSyntax))
        }
        "technical-bad-content-type" => Some(scored("document-type", "technical", 7, false, Mime)),
        "cwv-lcp" => Some(scored("lab-loading", "perf", 25, false, Lab(2500., 4000.))),
        "cwv-cls" => Some(scored("lab-stability", "perf", 25, false, Lab(0.1, 0.25))),
        "links-broken-internal" => Some(scored(
            "internal-link-delivery",
            "links",
            7,
            false,
            InternalLinks,
        )),
        "links-local-file" => Some(scored("local-file-reference", "links", 3, false, Outcome)),
        "images-broken" => Some(scored("image-delivery", "images", 7, false, ImageDelivery)),
        "images-alt-present" => Some(scored("image-alternatives", "a11y", 10, false, ImageAlt)),
        "security-https" => Some(scored("secure-delivery", "security", 10, true, Outcome)),
        "security-hsts" => Some(scored(
            "strict-transport",
            "security",
            7,
            false,
            HttpsHeader,
        )),
        "security-x-frame-options" => Some(scored(
            "frame-protection",
            "security",
            3,
            false,
            FrameProtection,
        )),
        "security-x-content-type-options" => Some(scored("nosniff", "security", 3, false, Outcome)),
        "security-form-https" => Some(scored(
            "secure-form-targets",
            "security",
            7,
            false,
            SecureForm,
        )),
        "security-mixed-content" => {
            Some(scored("mixed-content", "security", 7, false, MixedContent))
        }
        "security-cookie-flags" => Some(scored(
            "cookie-compatibility",
            "security",
            3,
            false,
            AuthCookie,
        )),
        "schema-valid" => Some(scored(
            "structured-data-syntax",
            "schema",
            3,
            false,
            JsonLdSyntax,
        )),
        "social-og-title" | "social-og-description" | "social-og-image" | "social-og-url" => Some(
            scored("authored-share-fields", "social", 1, false, OptionalSocial),
        ),
        "content-duplicate-exact" | "content-duplicate-near" => Some(scored(
            "duplicate-representation",
            "content",
            7,
            false,
            ContentDuplication,
        )),
        "a11y-zoom-disabled" => Some(scored("zoom-access", "a11y", 10, false, Outcome)),
        "a11y-aria-hidden-body" | "a11y-aria-hidden-focusable" => Some(scored(
            "accessible-document-root",
            "a11y",
            10,
            false,
            Outcome,
        )),
        "i18n-lang-attribute" => Some(scored("document-language", "a11y", 7, false, Language)),
        "i18n-hreflang-relative-url" => {
            Some(scored("locale-annotations", "i18n", 3, false, LocaleUrl))
        }
        "i18n-hreflang-conflicting" => Some(scored(
            "locale-annotations",
            "i18n",
            3,
            false,
            LocaleConflict,
        )),
        "i18n-hreflang-return-links" => {
            Some(scored("locale-annotations", "i18n", 3, false, LocaleReturn))
        }
        "crawl-hreflang-to-noindex" | "crawl-hreflang-to-disallowed" => {
            Some(scored("locale-annotations", "i18n", 3, false, LocaleTarget))
        }
        "crawl-sitemap-url-limit" => {
            Some(scored("sitemap-bounds", "crawl", 3, true, SitemapEntries))
        }
        "crawl-sitemap-size-limit" => Some(scored("sitemap-bounds", "crawl", 3, true, SitemapSize)),
        "crawl-sitemap-non-canonical" => Some(scored(
            "sitemap-targets",
            "crawl",
            7,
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
        "core-viewport-present" => Some(scored("mobile-viewport", "mobile", 3, false, Outcome)),
        "mobile-multiple-viewports" | "mobile-viewport-width" => {
            Some(scored("mobile-viewport", "mobile", 3, false, Viewport))
        }
        "redirect-loop" => Some(scored(
            "redirect-delivery",
            "redirect",
            7,
            false,
            RedirectLoop,
        )),
        "redirect-broken" => Some(scored(
            "redirect-delivery",
            "redirect",
            7,
            false,
            RedirectTarget,
        )),
        "js-console-errors" => Some(scored(
            "rendered-script-execution",
            "js",
            3,
            false,
            JavascriptErrors,
        )),
        "core-title-unique" => Some(scored("title-distinct", "core", 3, false, Search)),
        "core-h1-present" | "js-rendered-h1" => {
            Some(scored("document-heading", "core", 3, false, Kind::Heading))
        }
        "core-canonical-http-mismatch" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            Kind::CanonicalDowngrade,
        )),
        "core-canonical-outside-head" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            Kind::CanonicalPlacement,
        )),
        "core-canonical-attributes" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            Kind::CanonicalAttributes,
        )),
        "core-canonical-fragment" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            Kind::Minor,
        )),
        "core-favicon-present" => Some(scored(
            "icon-reference",
            "core",
            1,
            false,
            Kind::Flag("found"),
        )),
        "technical-sitemap-valid" => {
            Some(scored("sitemap-structure", "technical", 7, true, Outcome))
        }
        "technical-amp-pairing" => Some(scored("amp-relation", "technical", 3, false, AmpRelation)),
        "technical-404-page" => Some(scored(
            "missing-route-http",
            "technical",
            7,
            true,
            MissingRoute,
        )),
        "cwv-fcp" => Some(scored(
            "lab-first-paint",
            "perf",
            10,
            false,
            Lab(1800., 3000.),
        )),
        "perf-asset-cache-policy" => Some(scored(
            "cache-configuration",
            "perf",
            1,
            false,
            Kind::AssetCache,
        )),
        "perf-text-compression" | "perf-asset-compression" => Some(scored(
            "transfer-coding",
            "perf",
            1,
            false,
            Kind::Compression,
        )),
        "perf-dom-size" => Some(scored(
            "parser-work",
            "perf",
            1,
            false,
            Kind::StaticSize("totalNodes"),
        )),
        "perf-page-weight" => Some(scored(
            "payload-budget",
            "perf",
            1,
            false,
            Kind::StaticSize("htmlBytes"),
        )),
        "perf-js-file-size" => Some(scored(
            "payload-budget",
            "perf",
            1,
            false,
            Kind::StaticSize("inlineScriptCount"),
        )),
        "perf-render-blocking" => Some(scored(
            "parser-work",
            "perf",
            1,
            false,
            Kind::BlockingScripts,
        )),
        "perf-image-encoding" => Some(scored(
            "image-transfer",
            "perf",
            1,
            false,
            Kind::ImageEncoding,
        )),
        "images-oversized-delivery" => Some(scored(
            "image-transfer",
            "perf",
            1,
            false,
            Kind::AssetPixels,
        )),
        "perf-response-time" | "technical-timeout" => Some(scored(
            "origin-latency",
            "perf",
            1,
            false,
            Kind::StaticTiming,
        )),
        "links-external-valid" => Some(scored(
            "external-link-delivery",
            "links",
            3,
            false,
            ExternalLinks,
        )),
        "links-invalid" => Some(scored(
            "usable-link-reference",
            "links",
            7,
            false,
            MalformedLink,
        )),
        "links-localhost" => Some(scored(
            "unusable-local-reference",
            "links",
            3,
            false,
            LocalHost,
        )),
        "links-broken-fragment" => Some(scored(
            "same-document-fragment",
            "links",
            3,
            false,
            Fragment,
        )),
        "links-redirect-chains" => Some(scored(
            "navigation-redirect-cost",
            "links",
            1,
            false,
            LinkHops,
        )),
        "links-onclick" => Some(scored(
            "usable-link-reference",
            "links",
            7,
            false,
            LinkHandler,
        )),
        "links-whitespace-href" => Some(scored(
            "usable-link-reference",
            "links",
            7,
            false,
            WhitespaceLink,
        )),
        "links-orphan-pages" => Some(scored("observed-isolation", "links", 3, false, Orphan)),
        "crawl-isolated-url" | "crawl-pagination-isolated" => Some(scored(
            "observed-isolation",
            "links",
            3,
            false,
            Kind::Isolation,
        )),
        "links-depth" => Some(scored("observed-depth-budget", "links", 1, false, Minor)),
        "images-picture-element" => Some(scored("picture-fallback", "images", 7, false, Picture)),
        "images-dimensions" => Some(scored(
            "intrinsic-sizing-hint",
            "images",
            1,
            false,
            StaticSize("totalImages"),
        )),
        "images-inline-svg-size" => {
            Some(scored("inline-svg-delivery", "images", 1, false, InlineSvg))
        }
        "security-https-redirect" => Some(scored(
            "secure-delivery",
            "security",
            10,
            true,
            Kind::HttpRedirect,
        )),
        "security-password-http" => Some(scored(
            "secure-delivery",
            "security",
            10,
            true,
            Kind::PasswordTransport,
        )),
        "security-csp-xss" => Some(scored(
            "script-policy",
            "security",
            3,
            false,
            Kind::ScriptPolicy,
        )),
        "security-referrer-policy" => Some(scored(
            "effective-referrer-policy",
            "security",
            1,
            false,
            Kind::ReferrerPolicy,
        )),
        "security-ssl-expiry" => Some(scored(
            "tls-leaf-validity-window",
            "security",
            7,
            true,
            Kind::TlsExpiry,
        )),
        "security-ssl-protocol" => Some(scored(
            "tls-modern-transport",
            "security",
            1,
            true,
            Kind::VerifiedTls,
        )),
        "security-cookie-lifetime" => Some(scored(
            "cookie-compatibility",
            "security",
            3,
            false,
            Kind::CookieLifetime,
        )),
        "security-coop" => Some(scored(
            "cross-origin-isolation-header",
            "security",
            1,
            false,
            Kind::Coop,
        )),
        "security-info-disclosure" => Some(scored(
            "software-version-exposure",
            "security",
            1,
            false,
            Kind::Minor,
        )),
        "security-paste-blocking" => Some(scored(
            "credential-entry-usability",
            "security",
            3,
            false,
            Kind::Minor,
        )),
        "schema-article" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("articlesFound"),
        )),
        "schema-breadcrumb" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("breadcrumbsFound"),
        )),
        "schema-faq" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("faqPagesFound"),
        )),
        "schema-local-business" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("businessesFound"),
        )),
        "schema-organization" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("orgCount"),
        )),
        "schema-product" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("productCount"),
        )),
        "schema-review" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("reviewCount"),
        )),
        "schema-video" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("videoCount"),
        )),
        "schema-required-fields" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("typesChecked"),
        )),
        "schema-type" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("totalScripts"),
        )),
        "schema-website-search" => Some(scored(
            "structured-declaration-fields",
            "schema",
            3,
            false,
            SchemaField("hasSearchAction"),
        )),
        "schema-entity-conflict" => Some(scored(
            "structured-identity-consistency",
            "schema",
            3,
            true,
            Outcome,
        )),
        "social-twitter-card" => Some(scored(
            "authored-share-fields",
            "social",
            1,
            false,
            OptionalShareCard,
        )),
        "social-og-url-canonical" => Some(scored(
            "share-identity-consistency",
            "social",
            3,
            false,
            ShareIdentity,
        )),
        "social-meta-multiple" => Some(scored(
            "share-identity-consistency",
            "social",
            3,
            false,
            Outcome,
        )),
        "social-og-image-reachable" | "social-og-image-size" => Some(scored(
            "share-image-delivery",
            "social",
            3,
            false,
            Kind::ShareImage,
        )),
        "social-twitter-attribute" => Some(scored(
            "authored-share-fields",
            "social",
            1,
            false,
            ShareAttribute,
        )),
        "social-duplicate-og" => Some(scored("share-distinctness", "social", 1, false, Minor)),
        "content-duplicate-description" => Some(scored(
            "duplicate-representation",
            "content",
            7,
            false,
            DuplicateDescription,
        )),
        "content-duplicate-h1" => Some(scored(
            "duplicate-representation",
            "content",
            7,
            false,
            Outcome,
        )),
        "content-broken-html" => Some(scored(
            "semantic-authoring",
            "content",
            3,
            false,
            BrokenMarkup,
        )),
        "content-meta-in-body" => Some(scored("semantic-authoring", "content", 3, false, Outcome)),
        "content-mime-type" => Some(scored("document-type", "technical", 7, false, ContentMime)),
        "content-heading-hierarchy" | "a11y-heading-order" => {
            Some(scored("heading-order", "a11y", 3, false, HeadingOrder))
        }
        "content-date-agreement" => Some(scored(
            "observable-editorial-dates",
            "content",
            1,
            false,
            DateAgreement,
        )),
        "content-placeholder-text" => Some(scored(
            "published-placeholders",
            "content",
            3,
            false,
            TemplateLiteral,
        )),
        "a11y-aria-labels" => Some(scored("other-control-names", "a11y", 10, false, OtherNames)),
        "a11y-form-labels" => Some(scored("form-control-labels", "a11y", 10, false, FormNames)),
        "a11y-button-name" => Some(scored("button-names", "a11y", 10, false, ButtonNames)),
        "a11y-link-text" => Some(scored("link-names", "a11y", 7, false, RenderedAxe)),
        "a11y-color-contrast" => Some(scored("color-contrast", "a11y", 7, false, RenderedAxe)),
        "a11y-landmark-regions" => Some(scored(
            "landmark-structure",
            "a11y",
            3,
            false,
            LandmarkRegions,
        )),
        "a11y-table-headers" => Some(scored("table-associations", "a11y", 7, false, TableHeaders)),
        "a11y-touch-targets" => Some(scored("pointer-targets", "a11y", 7, false, RenderedAxe)),
        "a11y-video-captions" => Some(scored(
            "captions-availability",
            "a11y",
            10,
            false,
            CaptionEvidence,
        )),
        "a11y-iframe-title" => Some(scored(
            "embedded-frame-name",
            "a11y",
            7,
            false,
            BinaryCount("total"),
        )),
        "a11y-object-alt" | "a11y-input-image-alt" | "a11y-svg-img-alt" => Some(scored(
            "image-alternatives",
            "a11y",
            10,
            false,
            BinaryCount("total"),
        )),
        "a11y-empty-heading" => Some(scored(
            "heading-content",
            "a11y",
            3,
            false,
            BinaryCount("total"),
        )),
        "a11y-main-landmark" => Some(scored("landmark-structure", "a11y", 3, false, Minor)),
        "a11y-list-structure" => Some(scored(
            "list-associations",
            "a11y",
            7,
            false,
            BinaryCount("inspectedLists"),
        )),
        "a11y-duplicate-id" => Some(scored("reference-integrity", "a11y", 7, false, DuplicateId)),
        "a11y-tabindex-positive" => Some(scored("keyboard-navigation", "a11y", 7, false, Minor)),
        "a11y-accesskey-unique" => {
            Some(scored("keyboard-navigation", "a11y", 7, false, AccessKeys))
        }
        "a11y-aria-valid" => Some(scored("aria-integrity", "a11y", 10, false, Outcome)),
        "a11y-aria-required" => Some(scored("aria-integrity", "a11y", 10, false, Binary)),
        "a11y-presentation-role-conflict" => {
            Some(scored("aria-integrity", "a11y", 10, false, Minor))
        }
        "a11y-valid-lang-element" => Some(scored(
            "document-language",
            "a11y",
            7,
            false,
            BinaryCount("total"),
        )),
        "a11y-xml-lang-mismatch" => {
            Some(scored("document-language", "a11y", 7, false, LanguagePair))
        }
        "a11y-autocomplete" => Some(scored(
            "autocomplete-purpose",
            "a11y",
            3,
            false,
            Autocomplete,
        )),
        "a11y-label-name-mismatch" => {
            Some(scored("control-label-integrity", "a11y", 7, false, Minor))
        }
        "a11y-table-caption" => Some(scored(
            "table-associations",
            "a11y",
            7,
            false,
            Count("dataTables"),
        )),
        "a11y-redundant-alt" => Some(scored("image-alternatives", "a11y", 10, false, Minor)),
        "a11y-axe-names" => Some(scored("other-control-names", "a11y", 10, false, GroupedAxe)),
        "a11y-axe-landmarks" => Some(scored("landmark-structure", "a11y", 3, false, GroupedAxe)),
        "a11y-axe-keyboard" => Some(scored("keyboard-navigation", "a11y", 7, false, GroupedAxe)),
        "a11y-axe-tables" => Some(scored("table-associations", "a11y", 7, false, GroupedAxe)),
        "a11y-axe-lists" => Some(scored("list-associations", "a11y", 7, false, GroupedAxe)),
        "a11y-axe-media" => Some(scored("motion-media", "a11y", 7, false, GroupedAxe)),
        "a11y-axe-aria" => Some(scored("aria-integrity", "a11y", 10, false, GroupedAxe)),
        "a11y-axe-language" => Some(scored("document-language", "a11y", 7, false, GroupedAxe)),
        "a11y-axe-other" => Some(scored(
            "remaining-browser-accessibility",
            "a11y",
            3,
            false,
            GroupedAxe,
        )),
        "i18n-hreflang" | "i18n-hreflang-incoming-invalid" | "crawl-hreflang-incoming-conflict" => {
            Some(scored(
                "locale-annotations",
                "i18n",
                3,
                false,
                Kind::LocaleSyntax,
            ))
        }
        "i18n-hreflang-to-broken"
        | "i18n-hreflang-to-redirect"
        | "i18n-hreflang-to-non-canonical"
        | "crawl-hreflang-reciprocity" => Some(scored(
            "locale-annotations",
            "i18n",
            3,
            false,
            Kind::LocaleResolved,
        )),
        "i18n-hreflang-lang-mismatch" => Some(scored(
            "locale-annotations",
            "i18n",
            3,
            false,
            FlagPresent("match"),
        )),
        "crawl-sitemap-non-200" | "crawl-sitemap-disallowed" => Some(scored(
            "sitemap-targets",
            "crawl",
            7,
            true,
            Kind::SitemapDelivery,
        )),
        "crawl-sitemap-domain" => Some(scored(
            "sitemap-structure",
            "technical",
            7,
            true,
            Count("totalUrls"),
        )),
        "crawl-sitemap-duplicate-urls" | "crawl-sitemap-cross-duplicates" => Some(scored(
            "sitemap-redundancy",
            "crawl",
            1,
            true,
            Kind::SitemapDuplicates,
        )),
        "crawl-sitemap-lastmod" => Some(scored("sitemap-dating", "crawl", 1, true, SitemapDates)),
        "crawl-sitemap-date-drift" => Some(scored("sitemap-dating", "crawl", 1, true, DatePair)),
        "crawl-blocked-images" => Some(scored(
            "image-crawl-policy",
            "crawl",
            3,
            false,
            Count("imageCount"),
        )),
        "crawl-canonical-chain" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            CanonicalChain,
        )),
        "crawl-pagination-canonical" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            PaginationCanonical,
        )),
        "crawl-pagination-broken" | "crawl-pagination-loop" | "crawl-pagination-sequence" => Some(
            scored("pagination-navigation", "crawl", 3, false, Kind::Pagination),
        ),
        "crawl-hreflang-disallowed-target" => Some(scored(
            "locale-annotations",
            "i18n",
            3,
            false,
            LocaleIncomingBlocked,
        )),
        "crawl-pdf-size" => Some(scored("linked-pdf-budget", "crawl", 1, false, PdfBudget)),
        "url-http-https-duplicate" => Some(scored(
            "canonical-consistency",
            "core",
            7,
            false,
            UriIdentity,
        )),
        "mobile-parity-content" | "mobile-parity-links" => Some(scored(
            "mobile-content-parity",
            "mobile",
            7,
            false,
            Kind::MobileCopy,
        )),
        "mobile-parity-title" => Some(scored(
            "mobile-document-metadata",
            "mobile",
            3,
            false,
            MobileTitle,
        )),
        "mobile-parity-structured-data" => Some(scored(
            "paired-structured-data",
            "mobile",
            3,
            false,
            Count("desktopBlocks"),
        )),
        "mobile-horizontal-scroll" => {
            Some(scored("mobile-reflow", "mobile", 7, false, MobileOverflow))
        }
        "mobile-viewport-content" => Some(scored(
            "mobile-viewport",
            "mobile",
            3,
            false,
            ViewportContent,
        )),
        "mobile-separate-urls" => Some(scored("mobile-relations", "mobile", 3, false, Outcome)),
        "legal-cookie-consent" => Some(scored(
            "observed-cookie-choice",
            "legal",
            1,
            false,
            CookieChoice,
        )),
        "eeat-author-byline" => Some(scored(
            "observable-attribution",
            "eeat",
            3,
            false,
            Editorial,
        )),
        "eeat-content-dates" => Some(scored(
            "observable-publication-date",
            "eeat",
            1,
            false,
            Editorial,
        )),
        "eeat-affiliate-disclosure" => Some(scored(
            "observable-commercial-disclosure",
            "eeat",
            1,
            false,
            AffiliateDisclosure,
        )),
        "geo-schema-drift" => Some(scored(
            "machine-visible-consistency",
            "geo",
            3,
            false,
            Count("totalChecks"),
        )),
        "geo-content-signals" => Some(scored(
            "published-access-policy-syntax",
            "geo",
            1,
            true,
            Flag("present"),
        )),
        "geo-rsl-license" => Some(scored("published-policy-links", "geo", 1, true, Outcome)),
        "geo-llms-txt" => Some(scored(
            "published-policy-links",
            "geo",
            1,
            true,
            PublishedLinks,
        )),
        "redirect-meta-refresh" | "redirect-http-refresh" => Some(scored(
            "refresh-navigation",
            "redirect",
            1,
            false,
            Kind::Refresh,
        )),
        "redirect-resource-broken" | "redirect-resource-loop" => Some(scored(
            "rendered-resource-delivery",
            "js",
            7,
            false,
            Kind::ResourceRedirect,
        )),
        "redirect-resource-chain" => Some(scored(
            "rendered-resource-redirect-cost",
            "redirect",
            1,
            false,
            ResourceRedirect,
        )),
        "htmlval-missing-doctype" => Some(scored(
            "document-standards-mode",
            "htmlval",
            3,
            false,
            Doctype,
        )),
        "htmlval-missing-charset" => Some(scored(
            "character-set-provision",
            "htmlval",
            3,
            false,
            Charset,
        )),
        "htmlval-invalid-head"
        | "htmlval-noscript-in-head"
        | "htmlval-multiple-heads"
        | "htmlval-body-structure" => Some(scored(
            "document-structure",
            "htmlval",
            3,
            false,
            Kind::Minor,
        )),
        "htmlval-multiple-titles"
        | "htmlval-multiple-descriptions"
        | "htmlval-title-outside-head" => Some(scored(
            "document-metadata-structure",
            "htmlval",
            3,
            false,
            Kind::MetadataMultiplicity,
        )),
        "htmlval-base-url" => Some(scored("base-url-consistency", "htmlval", 7, false, BaseUrl)),
        "js-failed-requests" => Some(scored(
            "rendered-resource-delivery",
            "js",
            7,
            false,
            Kind::RequestDelivery,
        )),
        "js-blocked-resources" => Some(scored(
            "resource-crawl-policy",
            "js",
            3,
            false,
            Count("totalScripts"),
        )),
        "core-title-length"
        | "core-description-length"
        | "core-canonical-present"
        | "core-h1-single"
        | "core-canonical-header"
        | "core-nosnippet"
        | "core-robots-meta"
        | "core-canonical-to-homepage"
        | "core-canonical-loop"
        | "core-canonical-to-noindex"
        | "core-canonical-external"
        | "core-robots-directive-mismatch"
        | "core-unavailable-after"
        | "core-obsolete-robots-directives" => None,
        "js-rendered-canonical"
        | "js-noindex-mismatch"
        | "js-title-modified"
        | "js-description-modified"
        | "js-h1-modified"
        | "js-rendered-content"
        | "js-rendered-links"
        | "js-ssr-check"
        | "js-document-write"
        | "js-ajax-crawling-scheme" => None,
        "crawl-schema-noindex-conflict"
        | "crawl-noindex-in-sitemap"
        | "crawl-indexability-conflict"
        | "crawl-sitemap-orphan-urls"
        | "crawl-blocked-resources"
        | "crawl-crawl-delay"
        | "crawl-sitemap-in-robotstxt"
        | "crawl-pagination-noindex"
        | "crawl-pagination-orphaned"
        | "crawl-canonical-form-drift"
        | "crawl-indexable-not-in-sitemap" => None,
        "mobile-font-size" | "mobile-interstitials" | "mobile-image-maps" => None,
        "technical-robots-txt-exists"
        | "technical-sitemap-exists"
        | "technical-url-structure"
        | "technical-trailing-slash"
        | "technical-www-redirect"
        | "technical-soft-404"
        | "technical-server-error"
        | "technical-4xx-non-404"
        | "technical-empty-html"
        | "technical-form-get-method"
        | "technical-duplicate-gtm"
        | "technical-duplicate-ga"
        | "technical-consent-mode" => None,
        "cwv-inp"
        | "cwv-ttfb"
        | "perf-css-file-size"
        | "perf-font-loading"
        | "perf-preconnect"
        | "perf-lazy-above-fold"
        | "perf-lcp-hints"
        | "perf-brotli"
        | "perf-cache-policy"
        | "perf-minify-css"
        | "perf-minify-js"
        | "perf-http2"
        | "perf-video-for-animations"
        | "perf-legacy-javascript"
        | "perf-duplicate-js"
        | "perf-source-maps"
        | "perf-unused-js"
        | "perf-unused-css" => None,
        "links-internal-present"
        | "links-nofollow-appropriate"
        | "links-anchor-text"
        | "links-dead-end-pages"
        | "links-https-downgrade"
        | "links-external-count"
        | "links-tel-mailto"
        | "links-excessive"
        | "links-non-http-protocol"
        | "links-inbound-all-nofollow"
        | "links-inbound-mixed-follow"
        | "links-inbound-low-quality"
        | "links-inbound-anchor-text"
        | "links-nofollow-internal"
        | "links-weak-inbound"
        | "links-chrome-inbound" => None,
        "images-alt-quality"
        | "images-lazy-loading"
        | "images-modern-format"
        | "images-size"
        | "images-responsive"
        | "images-figure-captions"
        | "images-filename-quality"
        | "images-alt-length"
        | "images-background-seo" => None,
        "security-csp"
        | "security-external-links"
        | "security-permissions-policy"
        | "security-leaked-secrets"
        | "security-protocol-relative"
        | "security-trusted-types"
        | "security-sri"
        | "security-obfuscated-script"
        | "security-brand-impersonation"
        | "security-security-txt" => None,
        "schema-present"
        | "schema-entity-id"
        | "schema-rating-scope"
        | "schema-entity-dangling"
        | "schema-entity-type-drift"
        | "schema-entity-split" => None,
        "social-share-buttons" | "social-profiles" => None,
        "content-word-count"
        | "content-reading-level"
        | "content-keyword-stuffing"
        | "content-article-links"
        | "content-heading-length"
        | "content-heading-unique"
        | "content-text-html-ratio"
        | "content-title-same-as-h1"
        | "content-title-same-as-description"
        | "content-title-pixel-width"
        | "content-description-pixel-width"
        | "content-mojibake"
        | "content-unrendered-markup"
        | "content-stale-copyright"
        | "content-hidden-text"
        | "content-thin-vs-site"
        | "content-title-pattern" => None,
        "a11y-focus-visible"
        | "a11y-skip-link"
        | "a11y-form-multiple-labels"
        | "a11y-identical-links-purpose"
        | "a11y-axe-frames" => None,
        "i18n-content-language"
        | "i18n-hreflang-to-noindex"
        | "i18n-hreflang-x-default"
        | "i18n-hreflang-multiple-methods" => None,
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
        | "url-internal-search" => None,
        "redirect-javascript"
        | "redirect-type"
        | "redirect-navigation-chain"
        | "redirect-resource"
        | "redirect-case-normalization" => None,
        "eeat-about-page"
        | "eeat-author-expertise"
        | "eeat-citations"
        | "eeat-contact-page"
        | "eeat-disclaimers"
        | "eeat-editorial-policy"
        | "eeat-physical-address"
        | "eeat-privacy-policy"
        | "eeat-terms-of-service"
        | "eeat-trust-signals"
        | "eeat-ymyl-detection"
        | "eeat-geo-meta"
        | "eeat-nap-consistency" => None,
        "geo-semantic-html"
        | "geo-content-structure"
        | "geo-ai-bot-access"
        | "geo-ai-preferences"
        | "geo-noai-signals"
        | "geo-agents-md"
        | "geo-well-known"
        | "geo-markdown-response"
        | "geo-markdown-page"
        | "geo-pay-per-crawl" => None,
        "htmlval-size-limit" | "htmlval-lorem-ipsum" => None,
        _ => panic!("Scoring policy missing for {id}"),
    }
}
