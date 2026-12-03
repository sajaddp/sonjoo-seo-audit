//! Evidence policy for model 10. The aggregator owns applicability across pages and weights
//! each component once. Rules outside this policy remain useful diagnostics.

use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Observation {
    Measured(u64),
    /// The fixed construct has no defect, while an optional input is absent.
    Neutral,
    NotApplicable,
    Unmeasured,
    UnknownApplicability,
}

use Observation::{Measured, Neutral, NotApplicable, UnknownApplicability, Unmeasured};

const PASS: Observation = Measured(2);
const WARNING: Observation = Measured(1);
const FAILURE: Observation = Measured(0);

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
    SourceTitle,
    RenderedTitle,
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
    IndexDirectives,
    RenderIndexDirectives,
    InternalLinks,
    ImageDelivery,
    LocaleUrl,
    LocaleConflict,
    LocaleReturn,
    LocaleTarget,
    RedirectLoop,
    RedirectTarget,
    RenderCanonical,
    MobileCanonical,
    JsonLdSyntax,
}

/// Weights are bounded audit priorities. Compare verified delivery at 4, core
/// representation and discovery at 2, and conditional enhancements at 1.
pub(super) fn policy(rule_id: &str) -> Option<Policy> {
    use Kind::*;
    let (component, category, weight, site_wide, kind) = match rule_id {
        "core-title-present" => ("title", "core", 2, false, SourceTitle),
        "js-rendered-title" => ("title", "core", 2, false, RenderedTitle),
        "core-canonical-valid" => ("canonical", "core", 2, false, CanonicalSyntax),
        "core-canonical-conflicting" => ("canonical", "core", 2, false, CanonicalConflict),
        "core-canonical-multiple" => ("canonical", "core", 2, false, CanonicalMultiple),
        "crawl-canonical-to-noindex" | "crawl-canonical-to-disallowed" => {
            ("canonical", "core", 2, false, CanonicalTarget)
        }
        "crawl-canonical-loop" => ("canonical", "core", 2, false, CanonicalLoop),
        "crawl-canonical-redirect" => ("canonical", "core", 2, false, CanonicalRedirect),
        "js-canonical-mismatch" => ("canonical", "core", 2, false, RenderCanonical),
        "mobile-parity-canonical" => ("canonical", "core", 2, false, MobileCanonical),
        "technical-robots-txt-valid" => ("robots-policy", "technical", 2, true, RobotsSyntax),
        "crawl-sitemap-size-limit" => ("sitemap-protocol", "crawl", 1, true, SitemapSize),
        "crawl-sitemap-url-limit" => ("sitemap-protocol", "crawl", 1, true, SitemapEntries),
        "crawl-sitemap-non-canonical" => ("sitemap-targets", "crawl", 1, true, SitemapCanonical),
        "crawl-indexability-conflict" => ("index-directives", "crawl", 4, false, IndexDirectives),
        "js-noindex-mismatch" => ("index-directives", "crawl", 4, false, RenderIndexDirectives),
        "links-broken-internal" => ("internal-link-delivery", "links", 2, false, InternalLinks),
        "images-broken" => ("image-delivery", "images", 1, false, ImageDelivery),
        "i18n-hreflang-relative-url" => ("locale-annotations", "i18n", 1, false, LocaleUrl),
        "i18n-hreflang-conflicting" => ("locale-annotations", "i18n", 1, false, LocaleConflict),
        "i18n-hreflang-return-links" => ("locale-annotations", "i18n", 1, false, LocaleReturn),
        "crawl-hreflang-to-noindex" | "crawl-hreflang-to-disallowed" => {
            ("locale-annotations", "i18n", 1, false, LocaleTarget)
        }
        "redirect-loop" => ("redirect-delivery", "redirect", 4, false, RedirectLoop),
        "redirect-broken" => ("redirect-delivery", "redirect", 4, false, RedirectTarget),
        "schema-valid" => ("structured-data-syntax", "schema", 1, false, JsonLdSyntax),
        // The performance collector supplies lab samples, not field percentiles.
        // Spending a score budget on local thresholds would reward proxy measurements.
        _ => return None,
    };
    Some(Policy {
        component,
        category,
        weight,
        site_wide,
        kind,
    })
}

impl Policy {
    pub(super) fn observation(self, row: &Value, rendered_selected: bool) -> Observation {
        use Kind::*;
        let details = &row["details"];
        let status = row["status"].as_str().unwrap_or_default();
        let reason = row["reason"].as_str().unwrap_or_default();
        if row["advisory"] == true {
            return NotApplicable;
        }
        if reason == "not-applicable" {
            return match self.kind {
                CanonicalSyntax | JsonLdSyntax if details["found"] == false => Neutral,
                SitemapSize | SitemapEntries | SitemapCanonical => Neutral,
                _ => NotApplicable,
            };
        }
        if matches!(reason, "needs-crawl" | "needs-render") {
            return NotApplicable;
        }
        if matches!(reason, "unknown-applicability" | "unsupported") {
            return UnknownApplicability;
        }
        match self.kind {
            SourceTitle if rendered_selected => NotApplicable,
            SourceTitle | RenderedTitle | CanonicalSyntax => measured_status(status),
            CanonicalConflict if details["match"] == true => PASS,
            CanonicalConflict if details["match"] == false => FAILURE,
            CanonicalConflict if status == "pass" => Neutral,
            CanonicalMultiple => match details["count"].as_u64() {
                Some(0..=1) => Neutral,
                Some(_) if details["match"] == true => Neutral,
                Some(_) if details["match"] == false => FAILURE,
                _ => Unmeasured,
            },
            CanonicalTarget if details.get("canonical").is_some_and(Value::is_null) => Neutral,
            CanonicalLoop if status == "pass" && details["canonical"].is_null() => Neutral,
            CanonicalTarget | CanonicalLoop => measured_status(status),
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
                Some(1..) => FAILURE,
                Some(0) if status == "pass" => PASS,
                _ => Unmeasured,
            },
            IndexDirectives => match (
                details["isDisallowedByRobotsTxt"].as_bool(),
                details["hasNoindex"].as_bool(),
            ) {
                (Some(true), Some(true)) if status == "warn" => WARNING,
                (Some(false), Some(false)) if status == "pass" => PASS,
                (Some(true), _) => UnknownApplicability,
                (_, Some(true)) => NotApplicable,
                _ => Unmeasured,
            },
            RenderIndexDirectives => match (
                details["rawHasNoindex"].as_bool(),
                details["renderedHasNoindex"].as_bool(),
            ) {
                (Some(false), Some(true)) => FAILURE,
                (Some(false), Some(false)) => PASS,
                (Some(true), Some(_)) => NotApplicable,
                _ => Unmeasured,
            },
            InternalLinks => internal_links(details, status),
            ImageDelivery => image_delivery(details, status),
            LocaleUrl => match (count(details, "relativeCount"), count(details, "count")) {
                (Some(1..), _) => FAILURE,
                (_, Some(1..)) if status == "pass" => PASS,
                (_, Some(0)) if status == "pass" => NotApplicable,
                _ => Unmeasured,
            },
            LocaleConflict => locale_conflict(details, status),
            LocaleReturn => locale_return(details, status),
            LocaleTarget => match (status, count(details, "uncheckedTargets")) {
                ("pass", Some(0)) => PASS,
                ("fail", _) if nonempty_array(details, "flagged") => FAILURE,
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
            JsonLdSyntax => json_ld_syntax(details),
            _ => Unmeasured,
        }
    }
}

fn measured_status(status: &str) -> Observation {
    match status {
        "pass" => PASS,
        "warn" => WARNING,
        "fail" => FAILURE,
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
}

fn canonical_response(details: &Value, status: &str) -> Observation {
    if details["hasCanonical"] == false {
        return Neutral;
    }
    let final_status = count(details, "finalStatusCode").or_else(|| count(details, "statusCode"));
    match final_status {
        Some(408 | 429 | 500..=599) => Unmeasured,
        Some(404 | 410) => FAILURE,
        Some(400..=499) => UnknownApplicability,
        Some(200) if status == "pass" => PASS,
        Some(301 | 302 | 303 | 307 | 308) if details["redirects"] == true => WARNING,
        Some(_) if status == "pass" => Unmeasured,
        _ if status == "fail" && details["error"] == "Could not parse URL" => FAILURE,
        _ => Unmeasured,
    }
}

fn robots_syntax(details: &Value, status: &str) -> Observation {
    if matches!(count(details, "directivesOutsideGroup"), Some(1..)) {
        return FAILURE;
    }
    match (status, count(details, "statusCode")) {
        ("pass", _) if details["userAgents"].is_array() => PASS,
        ("fail", _) if nonempty_array(details, "issues") => FAILURE,
        // Optional extension records are often reported as unfamiliar. Preserve the
        // advisory, while using explicit invalid Allow/Disallow group evidence only.
        ("warn", _) if details["userAgents"].is_array() => Neutral,
        (_, Some(404 | 410)) => Neutral,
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
        Some(size) if size > maximum => FAILURE,
        Some(_) if status == "pass" && count(details, "skippedSitemaps") == Some(0) => PASS,
        Some(_) if status == "warn" && details["inventoryComplete"] == true => {
            // The product's precautionary threshold preserves the finding and
            // leaves protocol health unchanged until the published limit is exceeded.
            Neutral
        }
        _ => Unmeasured,
    }
}

fn internal_links(details: &Value, status: &str) -> Observation {
    if count(details, "totalLinks") == Some(0) {
        return NotApplicable;
    }
    if status == "fail" && matches!(count(details, "brokenCount"), Some(1..)) {
        return FAILURE;
    }
    match (
        status,
        count(details, "totalChecked"),
        count(details, "uncheckedCount"),
    ) {
        ("pass", Some(0), _) => NotApplicable, // only self references
        ("pass", Some(1..), None | Some(0)) => PASS,
        _ => Unmeasured,
    }
}

fn image_delivery(details: &Value, status: &str) -> Observation {
    if count(details, "imageCount") == Some(0) {
        return NotApplicable;
    }
    if status == "fail" && matches!(count(details, "brokenCount"), Some(1..)) {
        return FAILURE;
    }
    match (
        status,
        count(details, "checkedCount"),
        count(details, "totalImages"),
    ) {
        ("pass", Some(checked), Some(total)) if checked > 0 && checked == total => PASS,
        _ => Unmeasured,
    }
}

fn locale_conflict(details: &Value, status: &str) -> Observation {
    if status == "pass" && count(details, "count") == Some(0) {
        return NotApplicable;
    }
    if nonempty_array(details, "conflicts") {
        return FAILURE;
    }
    // More than one region can legitimately share one URL. A conflicting
    // declaration needs one locale code assigned to distinct destinations.
    match (status, count(details, "uniqueLanguages")) {
        ("pass", Some(1..)) => PASS,
        ("fail", _) if nonempty_array(details, "urlConflicts") => PASS,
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
        return WARNING;
    }
    if details["unavailableReturnUrls"]
        .as_array()
        .is_some_and(Vec::is_empty)
        && status == "pass"
    {
        PASS
    } else {
        Unmeasured
    }
}

fn redirect_loop(details: &Value, status: &str) -> Observation {
    if status == "fail" && nonempty_array(details, "duplicateUrls") {
        return FAILURE;
    }
    match (status, count(details, "chainLength")) {
        ("pass", Some(0..=1)) => NotApplicable,
        ("pass", Some(2..)) => PASS,
        _ => Unmeasured,
    }
}

fn redirect_response(details: &Value, status: &str) -> Observation {
    if matches!(count(details, "chainLength"), Some(0..=1)) {
        return NotApplicable;
    }
    match (status, count(details, "finalStatusCode")) {
        ("pass", Some(200)) => PASS,
        ("fail", Some(404 | 410)) => FAILURE,
        _ => Unmeasured,
    }
}

fn observed_canonical_pair(details: &Value, status: &str, a: &str, b: &str) -> Observation {
    if !matches!(status, "pass" | "fail") {
        return Unmeasured;
    }
    let first = details[a].as_str().filter(|target| !target.is_empty());
    let second = details[b].as_str().filter(|target| !target.is_empty());
    if let (Some(first), Some(second)) = (first, second) {
        let absolute = |target: &str| {
            let mut url = url::Url::parse(target).ok()?;
            if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
                return None;
            }
            url.set_fragment(None);
            Some(url)
        };
        match (absolute(first), absolute(second)) {
            (Some(first), Some(second)) if first != second => WARNING,
            (Some(_), Some(_)) => PASS,
            // A relative URL can change spelling or use a different base. Avoid
            // inferring divergence from source and rendered strings alone.
            _ => NotApplicable,
        }
    } else {
        NotApplicable
    }
}

fn json_ld_syntax(details: &Value) -> Observation {
    match (
        count(details, "totalScripts"),
        count(details, "validCount"),
        count(details, "invalidCount"),
    ) {
        (Some(total @ 1..), Some(valid), Some(invalid))
            if valid.checked_add(invalid) == Some(total) =>
        {
            if invalid == 0 {
                PASS
            } else if valid == 0 {
                FAILURE
            } else {
                WARNING
            }
        }
        _ => Unmeasured,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn observation(id: &str, status: &str, details: Value) -> Observation {
        policy(id)
            .expect("scored rule")
            .observation(&json!({"status":status,"details":details}), false)
    }

    #[test]
    fn model_10_routes_correlated_rules_to_one_component() {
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
            "legal-cookie-consent",
            "a11y-color-contrast",
            "security-hsts",
            "social-twitter-card",
            "cwv-lcp",
            "perf-page-weight",
        ] {
            assert!(policy(id).is_none(), "{id}");
        }
    }

    #[test]
    fn model_10_omits_absent_optional_inputs_and_reports_unknown_probes() {
        for (id, status, evidence, expected) in [
            (
                "core-canonical-conflicting",
                "pass",
                json!({"htmlCanonical":null,"headerCanonical":null}),
                Neutral,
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
                Neutral,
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
                Neutral,
            ),
        ] {
            assert_eq!(observation(id, status, evidence), expected, "{id}");
        }
    }

    #[test]
    fn model_10_does_not_reward_optional_valid_declarations() {
        let absent = json!({
            "status":"not-measured",
            "reason":"not-applicable",
            "details":{"found":false}
        });
        for id in ["core-canonical-valid", "schema-valid"] {
            assert_eq!(policy(id).unwrap().observation(&absent, false), Neutral);
        }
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
                    false
                ),
                NotApplicable
            );
            assert_eq!(
                policy.observation(
                    &json!({"status":"not-measured","reason":"could-not-verify"}),
                    false
                ),
                Unmeasured
            );
        }
        assert_eq!(
            policy("crawl-sitemap-non-canonical")
                .unwrap()
                .observation(&absent, false),
            Neutral
        );
    }

    #[test]
    fn model_10_requires_measured_links_images_and_sitemap_constraints() {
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
                Neutral,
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
    fn model_10_scores_direct_locale_evidence_and_respects_valid_variants() {
        for (id, status, evidence, expected) in [
            (
                "i18n-hreflang-conflicting",
                "fail",
                json!({"conflicts":[],"urlConflicts":[{"url":"https://example.test/","hreflangs":["en","en-us"]}]}),
                PASS,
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
    fn model_10_render_policy_compares_effective_signals() {
        let title = json!({"status":"fail","details":{"found":false}});
        let source_title = policy("core-title-present").unwrap();
        assert_eq!(source_title.observation(&title, false), FAILURE);
        assert_eq!(source_title.observation(&title, true), NotApplicable);

        assert_eq!(
            observation(
                "js-canonical-mismatch",
                "fail",
                json!({
                    "rawCanonical": "https://example.test/guide#raw",
                    "renderedCanonical": "https://example.test/guide#rendered"
                })
            ),
            PASS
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
        assert_eq!(
            observation(
                "js-noindex-mismatch",
                "fail",
                json!({
                    "rawHasNoindex": false,
                    "renderedHasNoindex": false,
                    "rawHasNofollow": true,
                    "renderedHasNofollow": false
                })
            ),
            PASS
        );
        assert_eq!(
            observation(
                "js-noindex-mismatch",
                "fail",
                json!({
                    "rawHasNoindex": false,
                    "renderedHasNoindex": true
                })
            ),
            FAILURE
        );
    }
}
