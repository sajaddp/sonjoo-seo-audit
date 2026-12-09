//! Applicability and verified observation scoring for the expanded catalog.
use super::{count, measured_status, nonempty_array, Kind, Observation, Scope};
use serde_json::Value;
use Observation::{Diagnostic, Measured, NotApplicable, UnknownApplicability, Unmeasured};

const PASS: Observation = Measured(10_000);
const MINOR: Observation = Measured(9_000);
const FAILURE: Observation = Measured(0);

/// Monotone lab quality curve. The good and poor boundaries are published
/// metric reference points. Twice the poor value is the local zero anchor.
pub(super) fn lab(details: &Value, good: f64, poor: f64) -> Observation {
    let Some(value) = details["value"]
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.)
    else {
        return Unmeasured;
    };
    if details["synthetic"] == true {
        return Unmeasured;
    }
    let points = if value <= good {
        10_000.
    } else if value <= poor {
        10_000. - 5_000. * (value - good) / (poor - good)
    } else {
        (5_000. * (2. - value / poor)).max(0.)
    };
    Measured(points.round() as u64)
}

fn known_count(details: &Value, field: &str, observed: Observation) -> Observation {
    match count(details, field) {
        Some(0) => NotApplicable,
        Some(_) => observed,
        None => Unmeasured,
    }
}

fn binary_status(status: &str) -> Observation {
    match status {
        "pass" => PASS,
        "warn" | "fail" => FAILURE,
        _ => Unmeasured,
    }
}

fn minor_status(status: &str) -> Observation {
    match status {
        "warn" => MINOR,
        _ => measured_status(status),
    }
}

fn present(details: &Value, field: &str) -> bool {
    details.get(field).is_some_and(|value| !value.is_null())
}

fn text_pair(details: &Value, a: &str, b: &str) -> bool {
    [a, b].into_iter().all(|key| {
        details[key]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty())
    })
}

fn rendered_status(details: &Value, key: &str) -> Observation {
    match details[key].as_str() {
        Some("pass") => PASS,
        Some("fail") => FAILURE,
        Some("not-applicable") => NotApplicable,
        _ => Unmeasured,
    }
}

pub(super) fn assess(kind: Kind, row: &Value, scope: Scope) -> Observation {
    use Kind::*;
    let details = &row["details"];
    let status = row["status"].as_str().unwrap_or_default();
    let id = row["ruleId"].as_str().unwrap_or_default();
    let observed = || measured_status(status);
    let minor = || minor_status(status);
    let binary = || binary_status(status);
    if status == "not-measured" {
        return Unmeasured;
    }
    match kind {
        Minor => minor(),
        Binary => binary(),
        Count(field) => known_count(details, field, observed()),
        BinaryCount(field) => known_count(details, field, binary()),
        Flag(field) if details[field] == true => observed(),
        Flag(_) => NotApplicable,
        FlagPresent(field) if details[field].is_boolean() => minor(),
        FlagPresent(_) => NotApplicable,
        Search if scope.search_representation => minor(),
        Search => NotApplicable,
        Heading if id == "core-h1-present" && scope.rendered_heading_selected => NotApplicable,
        Heading => observed(),
        CanonicalDowngrade if present(details, "canonicalUrl") => observed(),
        CanonicalDowngrade => NotApplicable,
        CanonicalPlacement if details["declaredCanonical"] == false => NotApplicable,
        CanonicalPlacement if count(details, "outsideHead").is_some() => observed(),
        CanonicalPlacement => Unmeasured,
        CanonicalAttributes if nonempty_array(details, "invalidAttributes") => FAILURE,
        CanonicalAttributes if nonempty_array(details, "superfluousAttributes") => MINOR,
        CanonicalAttributes if details["found"] == true => PASS,
        CanonicalAttributes => NotApplicable,
        CanonicalChain if present(details, "canonical") => minor(),
        CanonicalChain => NotApplicable,
        PaginationCanonical if details["isPaginated"] == true && present(details, "canonical") => {
            observed()
        }
        PaginationCanonical => NotApplicable,
        AmpRelation if details["ampNoindex"] == true && status == "warn" => Diagnostic,
        AmpRelation => minor(),
        MissingRoute => match count(details, "statusCode") {
            Some(404 | 410) => PASS,
            Some(200) => FAILURE,
            Some(300..=399) => MINOR,
            _ => Unmeasured,
        },
        AssetCache => known_count(details, "staticAssetCount", minor()),
        Compression if id == "perf-asset-compression" => {
            if status == "pass" && count(details, "unsizedCount").unwrap_or(0) != 0 {
                Unmeasured
            } else {
                known_count(details, "assetCount", minor())
            }
        }
        Compression if !scope.browser_requested => minor(),
        Compression => NotApplicable,
        StaticSize(_) | BlockingScripts | StaticTiming if scope.browser_requested => NotApplicable,
        StaticSize(field) => known_count(details, field, minor()),
        StaticTiming
            if details["responseTimeMs"]
                .as_f64()
                .is_some_and(|value| value.is_finite() && value > 0.) =>
        {
            minor()
        }
        StaticTiming => Unmeasured,
        BlockingScripts if nonempty_array(details, "blockingScripts") => MINOR,
        BlockingScripts if details["blockingScripts"].is_array() => PASS,
        BlockingScripts => Unmeasured,
        ImageEncoding if status == "pass" && count(details, "unsizedCount").unwrap_or(0) != 0 => {
            Unmeasured
        }
        ImageEncoding => known_count(details, "imageCount", minor()),
        AssetPixels => known_count(details, "imagesChecked", minor()),
        InlineSvg if scope.browser_requested => NotApplicable,
        InlineSvg => match count(details, "svgCount").or_else(|| count(details, "totalSvgCount")) {
            Some(0) => NotApplicable,
            Some(_) => minor(),
            None => Unmeasured,
        },
        ExternalLinks if count(details, "brokenCount").unwrap_or(0) != 0 => minor(),
        ExternalLinks => match (
            count(details, "totalExternal"),
            count(details, "totalChecked"),
        ) {
            (None | Some(0), _) => NotApplicable,
            (Some(total), Some(checked)) if total == checked => observed(),
            _ => Unmeasured,
        },
        MalformedLink if status == "pass" => PASS,
        MalformedLink
            if details["invalidLinks"].as_array().is_some_and(|links| {
                links.iter().any(|link| {
                    ["reason", "issue"].into_iter().any(|key| {
                        link[key]
                            .as_str()
                            .is_some_and(|value| value.to_ascii_lowercase().contains("malformed"))
                    })
                })
            }) =>
        {
            FAILURE
        }
        MalformedLink => Diagnostic,
        LocalHost if status == "pass" => PASS,
        LocalHost
            if details["localhostLinks"].as_array().is_some_and(|links| {
                links.iter().any(|link| {
                    ["url", "href", "src"].into_iter().any(|key| {
                        let Some(raw) = link[key].as_str() else {
                            return false;
                        };
                        let absolute = raw.strip_prefix("//").map(|host| format!("http://{host}"));
                        url::Url::parse(absolute.as_deref().unwrap_or(raw))
                            .ok()
                            .is_some_and(|url| {
                                url.host_str().is_some_and(|host| {
                                    let host = host.trim_matches(['[', ']']).trim_end_matches('.');
                                    host.eq_ignore_ascii_case("localhost")
                                        || host.ends_with(".localhost")
                                        || host
                                            .parse::<std::net::IpAddr>()
                                            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
                                })
                            })
                    })
                })
            }) =>
        {
            FAILURE
        }
        LocalHost => Diagnostic,
        Fragment if count(details, "totalFragmentLinks").unwrap_or(0) > 0 => minor(),
        Fragment => known_count(details, "fragmentLinksChecked", observed()),
        LinkHops if status == "pass" => match (
            count(details, "totalInternalLinks"),
            count(details, "totalChecked"),
        ) {
            (None | Some(0), _) => NotApplicable,
            (Some(total), Some(checked)) if total == checked => PASS,
            _ => Unmeasured,
        },
        LinkHops => minor(),
        LinkHandler => observed(),
        WhitespaceLink if status == "pass" => PASS,
        WhitespaceLink if count(details, "whitespaceOnlyCount").unwrap_or(0) > 0 => FAILURE,
        WhitespaceLink => MINOR,
        Orphan if count(details, "inboundLinkCount") == Some(1) => PASS,
        Orphan => observed(),
        Isolation if details["isPaginated"] == false => NotApplicable,
        Isolation => observed(),
        Picture if count(details, "pictureCount") == Some(0) => NotApplicable,
        Picture if status == "warn" => PASS,
        Picture => known_count(details, "totalPictures", binary()),
        HttpRedirect if count(details, "statusCode").is_some() => observed(),
        HttpRedirect => NotApplicable,
        PasswordTransport => known_count(details, "passwordInputCount", binary()),
        ScriptPolicy if details["reportOnly"] == false && nonempty_array(details, "scriptSrc") => {
            if nonempty_array(details, "critical") {
                FAILURE
            } else {
                PASS
            }
        }
        ScriptPolicy => Diagnostic,
        ReferrerPolicy if !present(details, "policy") => NotApplicable,
        ReferrerPolicy => minor(),
        VerifiedTls if details["source"] == "verified-tls-handshake" => minor(),
        VerifiedTls => Unmeasured,
        TlsExpiry if status == "warn" => MINOR,
        TlsExpiry => observed(),
        CookieLifetime => known_count(details, "cookieCount", minor()),
        Coop if !present(details, "value") || details["value"] == "unsafe-none" => NotApplicable,
        Coop => minor(),
        SchemaField(key) => schema_field(details, key, status),
        OptionalShareCard if details["hasTwitterCard"] == false || details["found"] == false => {
            NotApplicable
        }
        OptionalShareCard => minor(),
        ShareAttribute if count(details, "tags").unwrap_or(0) > 0 => PASS,
        ShareAttribute if nonempty_array(details, "properties") => MINOR,
        ShareAttribute => NotApplicable,
        ShareIdentity
            if text_pair(details, "canonical", "ogUrl") && details["invalidCanonical"] != true =>
        {
            observed()
        }
        ShareIdentity => NotApplicable,
        ShareImage if present(details, "actual") && present(details, "declared") => minor(),
        ShareImage
            if details["images"]
                .as_array()
                .is_some_and(|images| !images.is_empty()) =>
        {
            minor()
        }
        ShareImage => Diagnostic,
        DuplicateDescription
            if status == "warn"
                && details["duplicates"].is_null()
                && details["duplicateUrls"].is_null()
                && !present(details, "duplicateOf") =>
        {
            Diagnostic
        }
        DuplicateDescription if status == "fail" => NotApplicable,
        DuplicateDescription => minor(),
        BrokenMarkup => minor(),
        ContentMime if details.get("header").is_some_and(Value::is_null) => Measured(5_000),
        ContentMime if details["mimeType"].is_string() => match status {
            "fail" => FAILURE,
            "pass" | "warn" => PASS,
            _ => Unmeasured,
        },
        ContentMime => Unmeasured,
        HeadingOrder => {
            match count(details, "totalHeadings").or_else(|| count(details, "headingCount")) {
                Some(0) | None => NotApplicable,
                Some(_) => minor(),
            }
        }
        DateAgreement => editorial_dates(details),
        TemplateLiteral if status == "warn" => Diagnostic,
        TemplateLiteral => observed(),
        OtherNames => match count(details, "inspectedAdditionalControls") {
            Some(0) => NotApplicable,
            Some(_) => match count(details, "unnamedAdditionalControls") {
                Some(0) => PASS,
                Some(_) => FAILURE,
                None => Unmeasured,
            },
            None => Unmeasured,
        },
        FormNames => known_count(details, "totalInputs", binary()),
        ButtonNames => known_count(details, "inspectedButtons", binary()),
        RenderedAxe | GroupedAxe if !scope.browser_requested => NotApplicable,
        RenderedAxe | GroupedAxe => rendered_status(details, "renderedEvidence"),
        CaptionEvidence if !scope.browser_requested => NotApplicable,
        CaptionEvidence => rendered_status(details, "observedCaptionAvailability"),
        LandmarkRegions => match count(&details["landmarks"]["main"], "count") {
            Some(1) => PASS,
            Some(2..) => MINOR,
            _ => NotApplicable,
        },
        TableHeaders => known_count(details, "dataTables", minor()),
        DuplicateId if count(details, "breakingCount").unwrap_or(0) > 0 => FAILURE,
        DuplicateId if status == "warn" => Diagnostic,
        DuplicateId => observed(),
        AccessKeys => known_count(details, "total", minor()),
        LanguagePair if text_pair(details, "lang", "xmlLang") => minor(),
        LanguagePair => NotApplicable,
        Autocomplete => known_count(details, "inspectedInputs", minor()),
        LocaleSyntax if present(details, "incomingCount") => {
            known_count(details, "incomingCount", observed())
        }
        LocaleSyntax if present(details, "sources") || nonempty_array(details, "conflicts") => {
            observed()
        }
        LocaleSyntax if count(details, "count").unwrap_or(0) > 0 => observed(),
        LocaleSyntax => NotApplicable,
        LocaleResolved
            if count(details, "uncheckedTargets").unwrap_or(0) > 0 && status == "pass" =>
        {
            Unmeasured
        }
        LocaleResolved => minor(),
        LocaleIncomingBlocked => observed(),
        SitemapDelivery
            if status == "pass" && count(details, "notCrawledCount").unwrap_or(0) > 0 =>
        {
            Unmeasured
        }
        SitemapDelivery => known_count(details, "sitemapUrlCount", observed()),
        SitemapDuplicates
            if count(details, "totalUrls")
                .or_else(|| count(details, "trackedUrlCount"))
                .unwrap_or(0)
                > 0 =>
        {
            minor()
        }
        SitemapDuplicates => NotApplicable,
        SitemapDates if count(details, "withLastmod") == Some(0) => NotApplicable,
        SitemapDates
            if nonempty_array(details, "invalidDates")
                || nonempty_array(details, "futureDates") =>
        {
            MINOR
        }
        SitemapDates if count(details, "withLastmod").unwrap_or(0) > 0 => PASS,
        SitemapDates => Unmeasured,
        DatePair if text_pair(details, "lastmod", "modified") => minor(),
        DatePair => NotApplicable,
        Pagination
            if details["hasPagination"] == false
                || (details["hasNext"] == false && details["hasPrev"] == false) =>
        {
            NotApplicable
        }
        Pagination => binary(),
        PdfBudget if count(details, "checked").unwrap_or(0) > 0 => minor(),
        PdfBudget => NotApplicable,
        UriIdentity => uri_identity(details),
        MobileCopy if scope.mobile_requested => minor(),
        MobileTitle if scope.mobile_requested => minor(),
        MobileOverflow if scope.mobile_requested => match details["renderedOverflow"].as_bool() {
            Some(true) => FAILURE,
            Some(false) => PASS,
            None => Unmeasured,
        },
        MobileCopy | MobileTitle | MobileOverflow => NotApplicable,
        ViewportContent if details["viewportFound"] == false => NotApplicable,
        ViewportContent => minor(),
        CookieChoice if details["choiceControlScope"] == "declared-native-dialog" => {
            match details["choiceControl"].as_bool() {
                Some(true) => PASS,
                Some(false) => FAILURE,
                None => UnknownApplicability,
            }
        }
        CookieChoice => NotApplicable,
        Editorial if present(details, "pageType") && scope.search_representation => minor(),
        Editorial => NotApplicable,
        AffiliateDisclosure if count(details, "explicitCommercialLinks").unwrap_or(0) == 0 => {
            if details["hasAffiliateLinks"] == true {
                Diagnostic
            } else {
                NotApplicable
            }
        }
        AffiliateDisclosure if authored_disclosure(details) => PASS,
        AffiliateDisclosure if details["hasDisclosure"] == false => MINOR,
        AffiliateDisclosure => Unmeasured,
        PublishedLinks => published_links(details),
        Refresh if present(details, "delay") => MINOR,
        Refresh if !present(details, "content") && !present(details, "refreshHeader") => PASS,
        Refresh => Diagnostic,
        ResourceRedirect => known_count(details, "assetsChecked", observed()),
        Doctype => binary(),
        Charset if details["method"] == "http-header" || present(details, "headerValue") => PASS,
        Charset => observed(),
        MetadataMultiplicity if count(details, "count") == Some(0) => NotApplicable,
        MetadataMultiplicity => observed(),
        BaseUrl if count(details, "count") == Some(0) => NotApplicable,
        BaseUrl => minor(),
        RequestDelivery if status == "pass" && count(details, "failedCount") == Some(0) => PASS,
        RequestDelivery
            if details["failures"].as_array().is_some_and(|failures| {
                failures.iter().filter_map(Value::as_str).any(|failure| {
                    let Some((resource_type, tail)) = failure.split_once(" HTTP ") else {
                        return false;
                    };
                    matches!(resource_type, "script" | "stylesheet" | "document")
                        && tail
                            .split_once(": ")
                            .is_some_and(|(code, _)| matches!(code, "404" | "410"))
                })
            }) =>
        {
            observed()
        }
        RequestDelivery => Unmeasured,
        _ => unreachable!("baseline evidence kind {kind:?} is handled in the core policy"),
    }
}

fn authored_disclosure(details: &Value) -> bool {
    details["disclosures"]
        .as_array()
        .is_some_and(|disclosures| {
            disclosures.iter().any(|disclosure| {
                disclosure["text"].as_str().is_some_and(|text| {
                    // The raw lexical scan also collects headings and generic link labels.
                    let text = text.to_ascii_lowercase();
                    [
                        "commission",
                        "paid",
                        "compensated",
                        "sponsored by",
                        "contains",
                        "includes",
                    ]
                    .iter()
                    .any(|marker| text.contains(marker))
                })
            })
        })
}

fn published_links(details: &Value) -> Observation {
    match count(details, "referenceCount") {
        None | Some(0) => return NotApplicable,
        Some(_) => {}
    }
    let Some(references) = details["references"].as_array() else {
        return Unmeasured;
    };
    if references
        .iter()
        .any(|item| matches!(item["state"].as_str(), Some("missing" | "invalid-url")))
    {
        MINOR
    } else if count(details, "referenceCount") == count(details, "checkedReferences")
        && references
            .iter()
            .all(|item| item["state"] == "title-detected")
    {
        PASS
    } else {
        Unmeasured
    }
}

fn editorial_dates(details: &Value) -> Observation {
    let Some(sources) = details["sources"].as_array() else {
        return NotApplicable;
    };
    let year = |source: &Value, name: &str| {
        if source["name"] == name {
            source["year"].as_i64()
        } else {
            None
        }
    };
    let Some(published) = sources
        .iter()
        .find_map(|source| year(source, "schema datePublished"))
    else {
        return NotApplicable;
    };
    let mut visible = sources
        .iter()
        .filter_map(|source| year(source, "time datetime"))
        .peekable();
    if visible.peek().is_none() {
        return NotApplicable;
    }
    if visible.any(|value| value == published) {
        PASS
    } else {
        MINOR
    }
}

fn uri_identity(details: &Value) -> Observation {
    let Some(document) = details["pageUrl"]
        .as_str()
        .and_then(|url| url::Url::parse(url).ok())
    else {
        return Unmeasured;
    };
    let Some(canonical) = details["canonical"]
        .as_str()
        .and_then(|url| url::Url::parse(url).ok())
    else {
        return NotApplicable;
    };
    if !matches!(canonical.scheme(), "http" | "https")
        || document.host_str() != canonical.host_str()
        || document.port() != canonical.port()
        || document.path() != canonical.path()
        || document.query() != canonical.query()
    {
        return NotApplicable;
    }
    match (document.scheme(), canonical.scheme()) {
        ("https", "http") => MINOR,
        ("https", "https") | ("http", "http") => PASS,
        _ => NotApplicable,
    }
}

fn schema_field(details: &Value, key: &str, status: &str) -> Observation {
    let count = count(details, key)
        .or_else(|| details[key].as_bool().map(u64::from))
        .unwrap_or(0)
        + if key == "reviewCount" {
            count(details, "aggregateRatingCount").unwrap_or(0)
        } else {
            0
        };
    if count == 0 {
        return NotApplicable;
    }
    if key == "totalScripts" && nonempty_array(details, "parseErrors") {
        // Undecodable documents are already charged by the syntax criterion.
        return Diagnostic;
    }
    minor_status(status)
}
