//! Evidence and applicability policy for model 11. Zero-weight findings stay in the report.
use serde_json::Value;

mod catalog;
mod evidence;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Observation {
    Measured(u64),
    NotApplicable,
    Unmeasured,
    UnknownApplicability,
    Diagnostic,
}

use Observation::{Diagnostic, Measured, NotApplicable, UnknownApplicability, Unmeasured};

#[derive(Clone, Copy, Debug)]
pub(super) struct Policy {
    pub(super) component: &'static str,
    pub(super) category: &'static str,
    pub(super) weight: u64,
    pub(super) site_wide: bool,
    kind: Kind,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Outcome,
    SourceTitle,
    RenderedTitle,
    SourceDescription,
    RenderedDescription,
    CanonicalSyntax,
    CanonicalConflict,
    CanonicalMultiple,
    CanonicalTarget,
    CanonicalLoop,
    CanonicalRedirect,
    RobotsSyntax,
    SitemapSize,
    SitemapEntries,
    SitemapCanonical,
    InternalLinks,
    ImageDelivery,
    ImageAlt,
    LocaleUrl,
    LocaleConflict,
    LocaleReturn,
    LocaleTarget,
    RedirectLoop,
    RedirectTarget,
    RenderCanonical,
    MobileCanonical,
    JsonLdSyntax,
    AuthCookie,
    Lab(f64, f64),
    OptionalSocial,
    ContentDuplication,
    Viewport,
    JavascriptErrors,
    SessionUrl,
    Mime,
    HttpsHeader,
    FrameProtection,
    MixedContent,
    SecureForm,
    Language,
    AccessKeys,
    AffiliateDisclosure,
    AmpRelation,
    AssetCache,
    AssetPixels,
    Autocomplete,
    BaseUrl,
    Binary,
    BlockingScripts,
    BrokenMarkup,
    ButtonNames,
    CanonicalAttributes,
    CanonicalChain,
    CanonicalDowngrade,
    CanonicalPlacement,
    CaptionEvidence,
    Charset,
    Compression,
    ContentMime,
    CookieChoice,
    CookieLifetime,
    Coop,
    DateAgreement,
    DatePair,
    Doctype,
    DuplicateDescription,
    DuplicateId,
    Editorial,
    ExternalLinks,
    FormNames,
    Fragment,
    GroupedAxe,
    Heading,
    HeadingOrder,
    HttpRedirect,
    ImageEncoding,
    InlineSvg,
    Isolation,
    LandmarkRegions,
    LanguagePair,
    LinkHandler,
    LinkHops,
    LocalHost,
    LocaleIncomingBlocked,
    LocaleResolved,
    LocaleSyntax,
    MalformedLink,
    MetadataMultiplicity,
    Minor,
    MissingRoute,
    MobileCopy,
    MobileOverflow,
    MobileTitle,
    OptionalShareCard,
    Orphan,
    OtherNames,
    Pagination,
    PaginationCanonical,
    PasswordTransport,
    PdfBudget,
    Picture,
    PublishedLinks,
    ReferrerPolicy,
    Refresh,
    RenderedAxe,
    RequestDelivery,
    ResourceRedirect,
    ScriptPolicy,
    Search,
    ShareAttribute,
    ShareIdentity,
    ShareImage,
    SitemapDates,
    SitemapDelivery,
    SitemapDuplicates,
    StaticTiming,
    TableHeaders,
    TemplateLiteral,
    TlsExpiry,
    UriIdentity,
    VerifiedTls,
    ViewportContent,
    WhitespaceLink,
    BinaryCount(&'static str),
    Count(&'static str),
    Flag(&'static str),
    FlagPresent(&'static str),
    SchemaField(&'static str),
    StaticSize(&'static str),
}

pub(super) fn category_weight(id: &str) -> u64 {
    match id {
        "core" | "crawl" => 14,
        "perf" => 12,
        "technical" | "links" => 9,
        "content" => 8,
        "mobile" => 7,
        "a11y" => 5,
        "schema" | "js" => 4,
        "security" => 3,
        "images" | "redirect" => 2,
        "i18n" | "url" | "htmlval" | "social" | "legal" | "eeat" | "geo" => 1,
        _ => panic!("Missing scoring weight for category {id}"),
    }
}

pub(super) fn policy(rule_id: &str) -> Option<Policy> {
    catalog::spec(rule_id)
}

pub(super) struct Scope {
    pub(super) search_representation: bool,
    pub(super) browser_requested: bool,
    pub(super) mobile_requested: bool,
    pub(super) crawl_requested: bool,
    pub(super) rendered_title_selected: bool,
    pub(super) rendered_heading_selected: bool,
    pub(super) rendered_description_selected: bool,
}

impl Policy {
    pub(super) fn redirect(self) -> bool {
        matches!(self.kind, Kind::RedirectLoop | Kind::RedirectTarget)
    }

    pub(super) fn observation(self, row: &Value, scope: Scope) -> Observation {
        use Kind::*;
        let details = &row["details"];
        let status = row["status"].as_str().unwrap_or_default();
        let reason = row["reason"].as_str().unwrap_or_default();
        if !scope.search_representation
            && matches!(
                self.kind,
                SourceTitle
                    | RenderedTitle
                    | SourceDescription
                    | RenderedDescription
                    | CanonicalSyntax
                    | CanonicalConflict
                    | CanonicalMultiple
                    | CanonicalTarget
                    | CanonicalLoop
                    | CanonicalRedirect
                    | RenderCanonical
                    | MobileCanonical
                    | ContentDuplication
                    | JsonLdSyntax
                    | Heading
                    | Search
                    | CanonicalDowngrade
                    | CanonicalPlacement
                    | CanonicalAttributes
                    | CanonicalChain
                    | PaginationCanonical
                    | LocaleUrl
                    | LocaleConflict
                    | LocaleReturn
                    | LocaleTarget
            )
        {
            return NotApplicable;
        }
        if !scope.mobile_requested
            && row["ruleId"].as_str().is_some_and(|id| {
                id.starts_with("mobile-parity-") || id == "mobile-horizontal-scroll"
            })
        {
            return NotApplicable;
        }
        if reason == "not-applicable" {
            return NotApplicable;
        }
        if (reason == "needs-crawl" && !scope.crawl_requested)
            || (reason == "needs-render" && !scope.browser_requested)
        {
            return NotApplicable;
        }
        if reason == "manual-review" {
            return Diagnostic;
        }
        if reason == "unknown-applicability" {
            return UnknownApplicability;
        }
        if reason == "unsupported" {
            return Unmeasured;
        }
        let observed = || measured_status(status);
        match self.kind {
            SourceTitle if scope.rendered_title_selected => NotApplicable,
            SourceDescription if scope.rendered_description_selected => NotApplicable,
            Outcome | SourceTitle | RenderedTitle | SourceDescription | RenderedDescription
            | Mime | Language => observed(),
            CanonicalSyntax if details["found"] == false => NotApplicable,
            CanonicalSyntax => observed(),
            CanonicalConflict if details["match"].is_boolean() => observed(),
            CanonicalConflict if status == "pass" => NotApplicable,
            CanonicalConflict => Unmeasured,
            CanonicalMultiple => match details["count"].as_u64() {
                Some(0..=1) => NotApplicable,
                Some(_) if details["match"].is_boolean() => observed(),
                _ => Unmeasured,
            },
            CanonicalTarget if details.get("canonical").is_some_and(Value::is_null) => {
                NotApplicable
            }
            CanonicalLoop if status == "pass" && details["canonical"].is_null() => NotApplicable,
            CanonicalTarget | CanonicalLoop => observed(),
            CanonicalRedirect => canonical_response(details, status),
            RobotsSyntax => robots_syntax(details, status),
            SitemapSize => sitemap_bound(
                details,
                status,
                "sizeBytes",
                "sizeBytesAtLeast",
                crate::sitemap::MAX_SITEMAP_BYTES as u64,
            ),
            SitemapEntries => sitemap_bound(details, status, "largestUrlCount", "urlCount", 50_000),
            SitemapCanonical => match count(details, "canonicalisedCount") {
                Some(1..) | Some(0) if status != "not-measured" => observed(),
                _ => Unmeasured,
            },
            InternalLinks => internal_links(details, status),
            ImageDelivery => image_delivery(details, status),
            ImageAlt if count(details, "imageCount") == Some(0) => NotApplicable,
            ImageAlt => observed(),
            LocaleUrl => match (count(details, "relativeCount"), count(details, "count")) {
                (Some(1..), _) | (_, Some(1..)) => observed(),
                (_, Some(0)) if status == "pass" => NotApplicable,
                _ => Unmeasured,
            },
            LocaleConflict => locale_conflict(details, status),
            LocaleReturn => locale_return(details, status),
            LocaleTarget => match (status, count(details, "uncheckedTargets")) {
                ("pass", Some(0)) => observed(),
                ("fail", _) if nonempty_array(details, "flagged") => observed(),
                _ => Unmeasured,
            },
            RedirectLoop => redirect_loop(details, status),
            RedirectTarget => redirect_response(details, status),
            RenderCanonical => {
                observed_canonical_pair(details, status, "rawCanonical", "renderedCanonical")
            }
            MobileCanonical => {
                observed_canonical_pair(details, status, "desktopCanonical", "mobileCanonical")
            }
            JsonLdSyntax => json_ld_syntax(details, status),
            AuthCookie if count(details, "cookieCount") == Some(0) => NotApplicable,
            AuthCookie if status == "pass" || nonempty_array(details, "invalidSameSiteNone") => {
                observed()
            }
            AuthCookie if count(details, "cookieCount").is_some() => Diagnostic,
            AuthCookie => Unmeasured,
            Lab(good, poor) => evidence::lab(details, good, poor),
            OptionalSocial if details["found"] == false => NotApplicable,
            OptionalSocial => observed(),
            ContentDuplication
                if reason == "not-compared"
                    || (reason == "could-not-verify" && details["reason"] == "skipped") =>
            {
                NotApplicable
            }
            ContentDuplication => observed(),
            Viewport
                if details["viewportFound"] == false
                    || count(details, "viewportCount") == Some(0) =>
            {
                NotApplicable
            }
            Viewport
                if details["viewportContent"].is_string()
                    && !details["fixedWidth"].is_number()
                    && details["widthValue"] != "device-width" =>
            {
                Diagnostic
            }
            Viewport => observed(),
            JavascriptErrors if count(details, "blockedRequestCount").unwrap_or(0) > 0 => {
                Unmeasured
            }
            JavascriptErrors if count(details, "pageErrorCount") == Some(0) && status == "warn" => {
                Diagnostic
            }
            JavascriptErrors if count(details, "pageErrorCount").is_some() => observed(),
            JavascriptErrors => Unmeasured,
            SessionUrl => session_url(details, status),
            HttpsHeader if details["protocol"] == "http:" => NotApplicable,
            HttpsHeader => observed(),
            FrameProtection
                if details["hasFrameAncestors"] == true
                    && !details["xFrameOptions"].as_str().is_some_and(|value| {
                        value.trim().eq_ignore_ascii_case("deny")
                            || value.trim().eq_ignore_ascii_case("sameorigin")
                    }) =>
            {
                UnknownApplicability
            }
            FrameProtection => observed(),
            MixedContent if details["isHttps"] == false => NotApplicable,
            MixedContent => observed(),
            SecureForm
                if details["isHttpsPage"] == false || count(details, "formCount") == Some(0) =>
            {
                NotApplicable
            }
            SecureForm => observed(),
            kind => evidence::assess(kind, row, scope),
        }
    }
}

fn measured_status(status: &str) -> Observation {
    match status {
        "pass" => Measured(10_000),
        "warn" => Measured(5_000),
        "fail" => Measured(0),
        _ => Unmeasured,
    }
}

fn count(value: &Value, field: &str) -> Option<u64> {
    value[field].as_u64()
}

fn nonempty_array(value: &Value, field: &str) -> bool {
    value[field]
        .as_array()
        .is_some_and(|items| !items.is_empty())
        || value[field]["_sonjooList"] == "global"
            && value[field]["count"].as_u64().is_some_and(|n| n > 0)
}

fn canonical_response(details: &Value, status: &str) -> Observation {
    if details["hasCanonical"] == false {
        return NotApplicable;
    }
    let final_status = count(details, "finalStatusCode").or_else(|| count(details, "statusCode"));
    match final_status {
        Some(408 | 429 | 500..=599) => Unmeasured,
        Some(404 | 410) => measured_status(status),
        Some(400..=499) => UnknownApplicability,
        Some(200) if status == "pass" => measured_status(status),
        Some(301 | 302 | 303 | 307 | 308) if details["redirects"] == true => {
            measured_status(status)
        }
        _ if status == "fail" && details["error"] == "Could not parse URL" => {
            measured_status(status)
        }
        _ => Unmeasured,
    }
}

fn robots_syntax(details: &Value, status: &str) -> Observation {
    if matches!(count(details, "directivesOutsideGroup"), Some(1..)) {
        return measured_status(status);
    }
    match (status, count(details, "statusCode")) {
        ("pass", _) if details["userAgents"].is_array() => measured_status(status),
        ("fail", _) if nonempty_array(details, "issues") => measured_status(status),
        // Extension records alone are not malformed core directives.
        ("warn", _) if details["userAgents"].is_array() => Diagnostic,
        (_, Some(404 | 410)) => NotApplicable,
        _ => Unmeasured,
    }
}

fn sitemap_bound(
    details: &Value,
    status: &str,
    observed: &str,
    lower_bound: &str,
    maximum: u64,
) -> Observation {
    match count(details, observed).or_else(|| count(details, lower_bound)) {
        Some(size) if size > maximum => measured_status(status),
        Some(_) if status == "pass" && count(details, "skippedSitemaps") == Some(0) => {
            measured_status(status)
        }
        // Precautionary warning before the protocol limit is a diagnostic.
        Some(_) if status == "warn" && details["inventoryComplete"] == true => Diagnostic,
        _ => Unmeasured,
    }
}

fn internal_links(details: &Value, status: &str) -> Observation {
    if count(details, "totalLinks") == Some(0) {
        return NotApplicable;
    }
    if status == "fail" && matches!(count(details, "brokenCount"), Some(1..)) {
        return measured_status(status);
    }
    match (
        status,
        count(details, "totalChecked"),
        count(details, "uncheckedCount"),
    ) {
        ("pass", Some(0), _) => NotApplicable,
        ("pass", Some(1..), None | Some(0)) => measured_status(status),
        _ => Unmeasured,
    }
}

fn image_delivery(details: &Value, status: &str) -> Observation {
    if count(details, "imageCount") == Some(0) {
        return NotApplicable;
    }
    if status == "fail" && matches!(count(details, "brokenCount"), Some(1..)) {
        return measured_status(status);
    }
    match (
        status,
        count(details, "checkedCount"),
        count(details, "totalImages"),
    ) {
        ("pass", Some(checked), Some(total)) if checked > 0 && checked == total => {
            measured_status(status)
        }
        _ => Unmeasured,
    }
}

fn locale_conflict(details: &Value, status: &str) -> Observation {
    if status == "pass" && count(details, "count") == Some(0) {
        return NotApplicable;
    }
    if nonempty_array(details, "conflicts") {
        return measured_status(status);
    }
    match (status, count(details, "uniqueLanguages")) {
        ("pass", Some(1..)) => measured_status(status),
        // Paired territories can legitimately specify the same language URL.
        ("fail", _) if nonempty_array(details, "urlConflicts") => Diagnostic,
        _ => Unmeasured,
    }
}

fn locale_return(details: &Value, status: &str) -> Observation {
    if count(details, "count") == Some(0) && details["method"] != "header" {
        return NotApplicable;
    }
    if nonempty_array(details, "missingReturnUrls")
        || status == "warn" && details["hasSelfReference"] == false
    {
        return measured_status(status);
    }
    if details["unavailableReturnUrls"]
        .as_array()
        .is_some_and(Vec::is_empty)
        && status == "pass"
    {
        measured_status(status)
    } else {
        Unmeasured
    }
}

fn redirect_loop(details: &Value, status: &str) -> Observation {
    if status == "fail" && nonempty_array(details, "duplicateUrls") {
        return measured_status(status);
    }
    match (status, count(details, "chainLength")) {
        ("pass", Some(0..=1)) => NotApplicable,
        ("pass", Some(2..)) => measured_status(status),
        _ => Unmeasured,
    }
}

fn redirect_response(details: &Value, status: &str) -> Observation {
    if matches!(count(details, "chainLength"), Some(0..=1)) {
        return NotApplicable;
    }
    match (status, count(details, "finalStatusCode")) {
        ("pass", Some(200)) | ("fail", Some(404 | 410)) => measured_status(status),
        _ => Unmeasured,
    }
}

fn observed_canonical_pair(details: &Value, status: &str, a: &str, b: &str) -> Observation {
    if !matches!(status, "pass" | "fail" | "warn") {
        return Unmeasured;
    }
    let absolute = |target: &str| {
        let mut url = url::Url::parse(target).ok()?;
        if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
            return None;
        }
        url.set_fragment(None);
        Some(url)
    };
    let first = details[a].as_str().and_then(absolute);
    let second = details[b].as_str().and_then(absolute);
    match (first, second) {
        (Some(first), Some(second)) if (first == second) == (status == "pass") => {
            measured_status(status)
        }
        (Some(_), Some(_)) => Diagnostic,
        _ => NotApplicable,
    }
}

fn json_ld_syntax(details: &Value, status: &str) -> Observation {
    match (
        count(details, "totalScripts"),
        count(details, "validCount"),
        count(details, "invalidCount"),
    ) {
        (Some(total @ 1..), Some(valid), Some(invalid))
            if valid.checked_add(invalid) == Some(total) =>
        {
            measured_status(status)
        }
        _ => Unmeasured,
    }
}

fn session_url(details: &Value, status: &str) -> Observation {
    if status == "pass" {
        return measured_status(status);
    }
    // Generic `sid` or `token` parameters can identify resources rather than sessions.
    let session_id =
        |key: &str| key.eq_ignore_ascii_case("phpsessid") || key.eq_ignore_ascii_case("jsessionid");
    let known = details["query"].as_str().is_some_and(|query| {
        url::form_urlencoded::parse(query.strip_prefix('?').unwrap_or(query).as_bytes())
            .any(|(key, value)| session_id(&key) && !value.is_empty())
    }) || details["path"].as_str().is_some_and(|path| {
        crate::rules::compiled_regex(r"(?i)(?:[/;](?:phpsessid|jsessionid)[=/])[^/?;=]+")
            .is_match(path)
    });
    if known {
        measured_status(status)
    } else {
        Diagnostic
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PASS: Observation = Measured(10_000);
    const WARNING: Observation = Measured(5_000);
    const FAILURE: Observation = Measured(0);

    fn scope(rendered: bool) -> Scope {
        Scope {
            search_representation: true,
            browser_requested: rendered,
            mobile_requested: rendered,
            crawl_requested: false,
            rendered_title_selected: rendered,
            rendered_heading_selected: rendered,
            rendered_description_selected: rendered,
        }
    }

    fn observation(id: &str, status: &str, details: Value) -> Observation {
        policy(id).expect("scored rule").observation(
            &json!({"ruleId":id,"status":status,"details":details}),
            scope(false),
        )
    }

    #[test]
    fn resource_blocking_withholds_attribution_but_keeps_verified_request_failures() {
        for (status, count, measured) in [
            ("pass", 0, Observation::Measured(10_000)),
            ("fail", 1, Observation::Measured(0)),
        ] {
            assert_eq!(
                observation("js-console-errors", status, json!({"pageErrorCount":count})),
                measured
            );
            assert_eq!(
                observation(
                    "js-console-errors",
                    status,
                    json!({"pageErrorCount":count,"blockedRequestCount":1})
                ),
                Observation::Unmeasured
            );
        }
        assert_eq!(
            observation(
                "js-failed-requests",
                "not-measured",
                json!({"failedCount":0,"blockedRequestCount":1})
            ),
            Observation::Unmeasured
        );
        assert_eq!(
            observation(
                "js-failed-requests",
                "fail",
                json!({"failedCount":1,"blockedRequestCount":1,
                    "failures":["script HTTP 404: https://example.test/missing.js"]})
            ),
            Observation::Measured(0)
        );
    }

    #[test]
    fn model_11_routes_correlated_rules_to_one_component() {
        let canonical = policy("core-canonical-valid").unwrap();
        for id in [
            "core-canonical-conflicting",
            "core-canonical-multiple",
            "crawl-canonical-to-noindex",
            "crawl-canonical-loop",
            "js-canonical-mismatch",
            "mobile-parity-canonical",
        ] {
            let other = policy(id).unwrap();
            assert_eq!(other.component, canonical.component, "{id}");
            assert_eq!(other.category, canonical.category, "{id}");
            assert_eq!(other.weight, canonical.weight, "{id}");
            assert_eq!(other.site_wide, canonical.site_wide, "{id}");
        }
        assert!(policy("crawl-sitemap-size-limit").unwrap().site_wide);
        for id in [
            "schema-present",
            "core-title-length",
            "geo-content-structure",
            "eeat-author-expertise",
        ] {
            assert!(policy(id).is_none(), "{id}");
        }
    }

    #[test]
    fn short_content_is_out_of_scope_but_a_comparison_limit_is_missing_evidence() {
        let rule = policy("content-duplicate-near").unwrap();
        let mut row = json!({
            "status":"not-measured", "reason":"could-not-verify",
            "details":{"url":"https://example.test/","reason":"skipped"}
        });
        assert_eq!(rule.observation(&row, scope(false)), NotApplicable);
        row["details"].as_object_mut().unwrap().remove("reason");
        assert_eq!(rule.observation(&row, scope(false)), Unmeasured);
    }

    #[test]
    fn model_11_omits_absent_optional_inputs_and_reports_unknown_probes() {
        for (id, status, evidence, expected) in [
            (
                "core-canonical-conflicting",
                "pass",
                json!({"htmlCanonical":null,"headerCanonical":null}),
                NotApplicable,
            ),
            (
                "links-broken-internal",
                "pass",
                json!({"totalLinks":0}),
                NotApplicable,
            ),
            (
                "images-broken",
                "pass",
                json!({"imageCount":0}),
                NotApplicable,
            ),
            (
                "technical-robots-txt-valid",
                "not-measured",
                json!({"statusCode":404}),
                NotApplicable,
            ),
            (
                "technical-robots-txt-valid",
                "not-measured",
                json!({"statusCode":503}),
                Unmeasured,
            ),
            (
                "i18n-hreflang-relative-url",
                "pass",
                json!({"count":0}),
                NotApplicable,
            ),
            (
                "i18n-hreflang-return-links",
                "not-measured",
                json!({"count":0,"method":"header"}),
                Unmeasured,
            ),
            (
                "crawl-canonical-redirect",
                "warn",
                json!({"hasCanonical":false}),
                NotApplicable,
            ),
        ] {
            assert_eq!(observation(id, status, evidence), expected, "{id}");
        }
    }

    #[test]
    fn model_11_excludes_absent_features_and_scores_verified_declarations() {
        let absent = json!({
            "status":"not-measured",
            "reason":"not-applicable",
            "details":{"found":false}
        });
        for id in ["core-canonical-valid", "schema-valid"] {
            assert_eq!(
                policy(id).unwrap().observation(&absent, scope(false)),
                NotApplicable
            );
        }
        assert_eq!(
            observation(
                "core-canonical-outside-head",
                "pass",
                json!({"outsideHead":0,"declaredCanonical":false}),
            ),
            NotApplicable
        );
        assert_eq!(
            observation(
                "core-canonical-outside-head",
                "pass",
                json!({"outsideHead":0,"declaredCanonical":true}),
            ),
            PASS
        );
        assert_eq!(
            observation(
                "core-canonical-valid",
                "pass",
                json!({
                    "canonicalUrl":"https://example.test/"
                })
            ),
            PASS
        );
        assert_eq!(
            observation(
                "schema-valid",
                "pass",
                json!({
                    "totalScripts":1,"validCount":1,"invalidCount":0
                })
            ),
            PASS
        );

        for (id, when_disabled) in [
            ("crawl-sitemap-non-canonical", "needs-crawl"),
            ("mobile-parity-canonical", "needs-render"),
        ] {
            let policy = policy(id).unwrap();
            assert_eq!(
                policy.observation(
                    &json!({"status":"not-measured","reason":when_disabled}),
                    scope(false)
                ),
                NotApplicable
            );
            assert_eq!(
                policy.observation(
                    &json!({"status":"not-measured","reason":"could-not-verify"}),
                    scope(false)
                ),
                Unmeasured
            );
        }
        assert_eq!(
            policy("crawl-sitemap-non-canonical")
                .unwrap()
                .observation(&absent, scope(false)),
            NotApplicable
        );
    }

    #[test]
    fn model_11_requires_measured_links_images_and_sitemap_constraints() {
        for (id, status, evidence, expected) in [
            (
                "links-broken-internal",
                "warn",
                json!({"totalChecked":2,"totalLinks":3,"uncheckedCount":1}),
                Unmeasured,
            ),
            (
                "links-broken-internal",
                "fail",
                json!({"totalChecked":2,"totalLinks":3,"uncheckedCount":1,"brokenCount":1}),
                FAILURE,
            ),
            (
                "images-broken",
                "pass",
                json!({"checkedCount":20,"totalImages":21}),
                Unmeasured,
            ),
            (
                "images-broken",
                "fail",
                json!({"checkedCount":20,"totalImages":21,"brokenCount":1}),
                FAILURE,
            ),
            (
                "crawl-sitemap-url-limit",
                "warn",
                json!({"largestUrlCount":50_000,"skippedSitemaps":0,"inventoryComplete":true}),
                Diagnostic,
            ),
            (
                "crawl-sitemap-url-limit",
                "warn",
                json!({"largestUrlCount":45_000,"skippedSitemaps":1}),
                Unmeasured,
            ),
            (
                "crawl-sitemap-size-limit",
                "fail",
                json!({"sizeBytesAtLeast":52_428_801}),
                FAILURE,
            ),
            (
                "crawl-sitemap-non-canonical",
                "fail",
                json!({"canonicalisedCount":1}),
                FAILURE,
            ),
            (
                "crawl-sitemap-non-canonical",
                "not-measured",
                json!({"canonicalisedCount":0}),
                Unmeasured,
            ),
        ] {
            assert_eq!(observation(id, status, evidence), expected, "{id}");
        }
    }

    #[test]
    fn model_11_scores_direct_locale_evidence_and_respects_valid_variants() {
        for (id, status, evidence, expected) in [
            (
                "i18n-hreflang-conflicting",
                "fail",
                json!({"conflicts":[],"urlConflicts":[{"url":"https://example.test/","hreflangs":["en","en-us"]}]}),
                Diagnostic,
            ),
            (
                "i18n-hreflang-conflicting",
                "fail",
                json!({"conflicts":[{"hreflang":"en","urls":["https://example.test/","https://example.test/en"]}]}),
                FAILURE,
            ),
            (
                "i18n-hreflang-return-links",
                "not-measured",
                json!({"count":2,"hasSelfReference":true,"unavailableReturnUrls":["https://example.test/fr"]}),
                Unmeasured,
            ),
            (
                "i18n-hreflang-return-links",
                "warn",
                json!({"count":2,"hasSelfReference":true,"missingReturnUrls":["https://example.test/fr"]}),
                WARNING,
            ),
            (
                "schema-valid",
                "warn",
                json!({"totalScripts":2,"validCount":1,"invalidCount":1}),
                WARNING,
            ),
        ] {
            assert_eq!(observation(id, status, evidence), expected, "{id}");
        }
    }

    #[test]
    fn model_11_render_policy_compares_effective_signals() {
        let title = json!({"status":"fail","details":{"found":false}});
        let source_title = policy("core-title-present").unwrap();
        assert_eq!(source_title.observation(&title, scope(false)), FAILURE);
        assert_eq!(source_title.observation(&title, scope(true)), NotApplicable);

        assert_eq!(
            observation(
                "js-canonical-mismatch",
                "fail",
                json!({
                    "rawCanonical": "https://example.test/guide#raw",
                    "renderedCanonical": "https://example.test/guide#rendered"
                })
            ),
            Diagnostic
        );
        assert_eq!(
            observation(
                "mobile-parity-canonical",
                "fail",
                json!({
                    "desktopCanonical": "https://example.test/a",
                    "mobileCanonical": "/b"
                })
            ),
            NotApplicable
        );
        // A rendered noindex affects the access guard only, so neither the
        // same blocker nor a nofollow-only change can add a second score.
        assert!(policy("js-noindex-mismatch").is_none());
    }

    #[test]
    fn sponsored_disclosure_scores_only_authored_commercial_scope() {
        use super::super::{AuditOptions, Collected, analyze_contexts_configured};
        use crate::{config::default_config, context::Context};
        use std::sync::Arc;

        let rule = "eeat-affiliate-disclosure";
        let observe = |body: &str| {
            let url = "https://museum.example/guide";
            let context = Context::from_html(
                url,
                &format!("<html lang=en><title>Field notes</title><main>{body}</main>"),
            );
            let mut config = default_config();
            config["rules"]["enable"] = json!([rule]);
            let options = AuditOptions {
                url: url.into(),
                save: false,
                ..AuditOptions::default()
            };
            let collected = Collected {
                attempted: 1,
                pages: vec![context],
                ..Collected::default()
            };
            let report =
                analyze_contexts_configured(&options, &config, collected, Arc::default(), |_| {})
                    .unwrap();
            report["categoryResults"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|category| {
                    category["results"]
                        .as_array()?
                        .iter()
                        .find(|row| row["ruleId"] == rule)
                })
                .expect("preserved disclosure rule evidence")
                .clone()
        };
        let inferred = observe("<a href='https://museum.example/a?affiliate=guide'>Guide</a>");
        assert_eq!(inferred["status"], "warn");
        assert_eq!(inferred["scoringRole"], "diagnostic");
        let link = "<a href='/partner' rel='nofollow Sponsored'>Sponsored guide</a>";
        let no_disclosure = observe(link);
        assert_eq!(no_disclosure["scoringRole"], "measured");
        assert_eq!(no_disclosure["score"], 90);
        let disclosed = observe(&format!(
            "<p class='disclosure'>We may earn a commission.</p>{link}"
        ));
        assert_eq!(disclosed["scoringRole"], "measured");
        assert_eq!(disclosed["score"], 100);
        let linked_only = observe(&format!(
            "{link}<a href='/disclosure'>Affiliate disclosure</a>"
        ));
        assert_eq!(linked_only["scoringRole"], "unmeasured");
    }

    #[test]
    fn complete_catalog_weights_and_overlap_are_consistent() {
        use std::collections::BTreeMap;
        let rules = super::super::rule_definitions();
        let categories = super::super::category_definitions();
        assert_eq!(rules.len(), 402);
        assert_eq!(categories.len(), 20);
        assert_eq!(categories.iter().map(|cat| cat.weight).sum::<u64>(), 100);
        let mut groups = BTreeMap::new();
        for rule in rules {
            if let Some(policy) = rule.scoring {
                assert!(matches!(policy.weight, 1 | 3 | 7 | 10 | 25));
                assert!(
                    categories
                        .iter()
                        .any(|cat| cat.id == policy.category && cat.weight > 0)
                );
                let specification = (policy.category, policy.weight, policy.site_wide);
                assert_eq!(
                    *groups.entry(policy.component).or_insert(specification),
                    specification
                );
            }
        }
        assert!(policy("security-hsts").is_some());
        assert!(policy("cwv-lcp").is_some());
    }
}
