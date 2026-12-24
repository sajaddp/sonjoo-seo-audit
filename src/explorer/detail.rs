//! Bounded evidence from the audit's existing HTTP, HTML and Chromium captures.
use super::{compact_text, observed_number, rows};
use crate::browser::{MAX_CAPTURED_ASSETS, MAX_CAPTURED_FAILED_REQUESTS};
use crate::context::{Context, anchor_text, has_link_rel, validate_url};
use scraper::{ElementRef, Selector};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeSet, HashSet},
    sync::LazyLock,
};
use url::Url;

const HEADER_SAMPLE_BYTES: usize = 460;
const REDIRECT_SAMPLE_BYTES: usize = 1050;
const HEADING_SAMPLE_BYTES: usize = 720;
const EXTERNAL_LINK_SAMPLE_BYTES: usize = 900;
const RESOURCE_SAMPLE_BYTES: usize = 1100;
const TYPE_SAMPLE_BYTES: usize = 320;
const JSON_LD_READ_LIMIT: usize = 96 * 1024;
const JSON_LD_SCRIPT_LIMIT: usize = 16;
const PERFORMANCE_URL_LIMIT: usize = 440;

struct Sample {
    items: Vec<Value>,
    total: usize,
    budget: usize,
    limit: usize,
}

impl Sample {
    fn new(limit: usize, budget: usize) -> Self {
        Self {
            items: Vec::new(),
            total: 0,
            budget,
            limit,
        }
    }

    fn observe(&mut self, row: impl FnOnce() -> Value) {
        self.total += 1;
        if self.items.len() == self.limit || self.budget < 32 {
            return;
        }
        let value = row();
        let Ok(body) = serde_json::to_vec(&value) else {
            return;
        };
        let bytes = body.len() + 1;
        if let Some(remaining) = self.budget.checked_sub(bytes) {
            self.items.push(value);
            self.budget = remaining;
        }
    }

    fn truncated(&self) -> bool {
        self.total > self.items.len()
    }

    fn finish(self) -> Value {
        json!({"total": self.total, "truncated": self.truncated(), "items": self.items})
    }
}

// Evidence URLs are not used to look up inventory rows. Keep query credentials
// and fragments out of new evidence while the existing inventory keeps its identity.
pub(super) fn evidence_url(mut url: Url) -> Option<(String, bool)> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return None;
    }
    let redacted = url.query().is_some();
    url.set_query(None);
    url.set_fragment(None);
    Some((url.into(), redacted))
}

fn with_url(item: &mut Map<String, Value>, (url, redacted): (String, bool)) {
    item.insert("url".into(), json!(url));
    if redacted {
        item.insert("queryRedacted".into(), json!(true));
    }
}

fn valid_status(value: Option<u64>) -> Option<u64> {
    value.filter(|code| (100..=599).contains(code))
}

fn response(page: Option<&Context>, record: &Value, snapshot: Option<&Value>) -> Option<Value> {
    let mut group = Map::new();
    if let Some(page) = page {
        if !page.headers.is_empty() || snapshot.is_some_and(|p| p["headers"].is_object()) {
            // Header names come from this allowlist. Authentication, cookie,
            // location and application-specific fields are never exported here.
            const HEADERS: &[&str] = &[
                "content-type",
                "content-length",
                "content-encoding",
                "content-language",
                "cache-control",
                "expires",
                "last-modified",
                "strict-transport-security",
            ];
            let mut list = Sample::new(HEADERS.len(), HEADER_SAMPLE_BYTES);
            for name in HEADERS {
                if let Some(value) = page.header(name) {
                    list.observe(|| json!({"name": name, "value": compact_text(value, 120)}));
                }
            }
            if list.truncated() {
                group.insert("headersTruncated".into(), json!(true));
            }
            group.insert("headers".into(), json!(list.items));
        }
        if let Some(status) = valid_status(page.robots_response_status.map(u64::from)) {
            group.insert("robotsStatus".into(), json!(status));
        }
    }
    let chain = record["redirectChain"]
        .as_array()
        .map(Vec::as_slice)
        .or_else(|| {
            page.filter(|page| !page.redirect_chain.is_empty())
                .map(|page| page.redirect_chain.as_slice())
        })
        .or_else(|| snapshot.and_then(|p| p["redirectChain"].as_array().map(Vec::as_slice)));
    let has_timing = snapshot.is_some_and(|p| {
        observed_number(&p["loadTime"])
            .or_else(|| observed_number(&p["responseTime"]))
            .is_some()
    });
    if chain.is_some() || page.is_some() && has_timing {
        let chain = chain.unwrap_or_default();
        let mut list = Sample::new(12, REDIRECT_SAMPLE_BYTES);
        if chain.len() > 1 {
            for hop in chain {
                let address = hop["url"]
                    .as_str()
                    .and_then(|url| validate_url(url).ok())
                    .and_then(evidence_url);
                let status = valid_status(
                    hop["statusCode"]
                        .as_u64()
                        .or_else(|| hop["status"].as_u64()),
                );
                if let Some(address) = address {
                    list.observe(|| {
                        let mut item = Map::new();
                        with_url(&mut item, address);
                        if let Some(status) = status {
                            item.insert("status".into(), json!(status));
                        }
                        Value::Object(item)
                    });
                }
            }
            if list.items.len() < chain.len() {
                group.insert("redirectsTruncated".into(), json!(true));
            }
        }
        group.insert("redirects".into(), json!(list.items));
    }
    if record["redirectLoop"] == true {
        group.insert("redirectLoop".into(), json!(true));
    }
    (!group.is_empty()).then_some(Value::Object(group))
}

fn headings(page: &Context) -> Value {
    static SELECTOR: LazyLock<Selector> =
        LazyLock::new(|| Selector::parse("h1,h2,h3,h4,h5,h6").expect("fixed selector"));
    let mut list = Sample::new(24, HEADING_SAMPLE_BYTES);
    for node in page.document.select(&SELECTOR) {
        list.observe(|| {
            let level = node.value().name().as_bytes()[1] - b'0';
            let text = node
                .text()
                .flat_map(str::chars)
                .take(100)
                .collect::<String>();
            json!({"level": level, "text": compact_text(&text, 100)})
        });
    }
    list.finish()
}

fn record_type(types: &mut BTreeSet<String>, truncated: &mut bool, candidate: &str) {
    if candidate.is_empty()
        || candidate.len() > 64
        || !candidate
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:/-#".contains(&byte))
    {
        *truncated = true;
        return;
    }
    let new_size: usize =
        types.iter().map(|kind| kind.len() + 3).sum::<usize>() + candidate.len() + 3;
    if !types.contains(candidate) {
        if new_size <= TYPE_SAMPLE_BYTES {
            types.insert(candidate.into());
        } else {
            *truncated = true;
        }
    }
}

fn json_ld_types(value: &Value, types: &mut BTreeSet<String>, truncated: &mut bool) {
    match value {
        Value::Array(values) => values
            .iter()
            .for_each(|value| json_ld_types(value, types, truncated)),
        Value::Object(fields) => {
            if let Some(value) = fields.get("@type") {
                for kind in std::iter::once(value)
                    .filter_map(Value::as_str)
                    .chain(rows(value).iter().filter_map(Value::as_str))
                {
                    record_type(types, truncated, kind);
                }
            }
            for (name, value) in fields {
                if name != "@context" {
                    json_ld_types(value, types, truncated);
                }
            }
        }
        _ => {}
    }
}

fn localized_canonical(page: &Context) -> Option<Url> {
    match super::canonical_declarations(page, true)["state"].as_str()? {
        "Missing" => Some(page.document_url().into_owned()),
        "Self" | "Other target" => crate::rules::group1::observed_canonical(page),
        _ => None,
    }
}

fn localized_entities(
    page: &Context,
    node: &Value,
    checks: &mut Vec<Value>,
    preferred: Option<&Url>,
) {
    // Resolve only local graph references with a unique, explicit page URL.
    // Never fetch an identifier or treat a shared entity's @id as its page.
    fn nodes<'a>(value: &'a Value, items: &mut Vec<&'a Value>) {
        if let Some(array) = value.as_array() {
            for item in array {
                nodes(item, items);
            }
        } else if value.is_object() {
            items.push(value);
            if let Some(graph) = value.get("@graph") {
                nodes(graph, items);
            }
        }
    }
    let mut items = Vec::new();
    nodes(node, &mut items);
    let base = page.original_document_base();
    let mut references = std::collections::BTreeMap::new();
    for item in &items {
        if let Some(id) = item["@id"].as_str().and_then(|id| base.join(id).ok())
            && let Some(url) = item["url"].as_str().filter(|url| !url.is_empty())
        {
            references
                .entry(id)
                .and_modify(|prior| {
                    if *prior != Some(url) {
                        *prior = None
                    }
                })
                .or_insert(Some(url));
        }
    }
    for item in items {
        if checks.len() >= 16 {
            break;
        }
        localized_node(page, item, checks, preferred, &references);
        checks.truncate(16);
    }
}

fn localized_node(
    page: &Context,
    node: &Value,
    checks: &mut Vec<Value>,
    preferred: Option<&Url>,
    references: &std::collections::BTreeMap<Url, Option<&str>>,
) {
    let values = |v: &Value| v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
    let types = values(&node["@type"]);
    let Some(kind) = types
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|s| s.rsplit('/').next())
        .find(|s| {
            matches!(
                *s,
                "WebPage"
                    | "Article"
                    | "NewsArticle"
                    | "BlogPosting"
                    | "CreativeWork"
                    | "TechArticle"
                    | "FAQPage"
                    | "AboutPage"
                    | "CollectionPage"
            )
        })
    else {
        return;
    };
    if let Some(lang) = crate::context::document_language(&page.document) {
        let tags = values(&node["inLanguage"]);
        let valid = tags
            .iter()
            .filter_map(|v| v.as_str().or_else(|| v["alternateName"].as_str()))
            .filter_map(crate::context::language_identifier)
            .collect::<Vec<_>>();
        if !valid.is_empty()
            && valid.len() == tags.len()
            && !valid.iter().any(|id| id.language == lang.language)
        {
            let found = valid
                .iter()
                .take(6)
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            checks.push(json!({"entity":kind,"property":"inLanguage","observed":found.join(", "),"expected":lang.to_string(),"state":"Mismatch"}));
        }
    }
    let base = page.original_document_base();
    let Some(preferred) = preferred else {
        checks.push(
            json!({"entity":kind,"property":"canonical","state":"Ambiguous. URL checks skipped"}),
        );
        return;
    };
    for property in ["url", "mainEntityOfPage"] {
        let v = &node[property];
        let Some(mut raw) = v
            .as_str()
            .or_else(|| v["url"].as_str())
            .or_else(|| v["@id"].as_str())
        else {
            continue;
        };
        if property == "mainEntityOfPage"
            && v["url"].is_null()
            && let Ok(id) = base.join(raw)
            && let Some(reference) = references.get(&id)
        {
            let Some(url) = reference else {
                checks.push(json!({"entity":kind,"property":property,"state":"Conflicting referenced URLs"}));
                continue;
            };
            raw = url;
        }
        if raw.trim().is_empty() || raw.starts_with('#') {
            continue;
        }
        if let Ok(url) = base.join(raw)
            && page.normalize_site_url(url.as_str()) != page.normalize_site_url(preferred.as_str())
            && let (Some((observed, hidden)), Some((expected, preferred_hidden))) =
                (evidence_url(url), evidence_url(preferred.clone()))
        {
            checks.push(json!({"entity":kind,"property":property,"state":"Mismatch","observed":observed,"expected":expected,"queryRedacted":hidden || preferred_hidden}));
        }
    }
}

#[test]
fn localized_article_ignores_shared_author() {
    let ctx = Context::from_html("https://example.test/fa/", "<html lang=fa-IR>");
    let mut checks = vec![];
    localized_entities(
        &ctx,
        &json!({"@graph":[{"@type":"Article","inLanguage":["en","fa"],"url":"/en/"},{"@type":"Person","url":"/author/"}]}),
        &mut checks,
        localized_canonical(&ctx).as_ref(),
    );
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0]["expected"], "https://example.test/fa/");
    for language in ["en_US", "und", "mul", "zxx"] {
        let mut rows = vec![];
        localized_entities(
            &ctx,
            &json!({"@type":"Article","inLanguage":language}),
            &mut rows,
            localized_canonical(&ctx).as_ref(),
        );
        assert!(
            !rows
                .iter()
                .any(|v| v["property"] == "inLanguage" && v["state"] == "Mismatch")
        );
    }
}
#[test]
fn localized_references_resolve_without_following_external_links() {
    let ctx = Context::from_html("https://example.test/fa/", "<html lang=fa-IR>");
    let graph = json!({"@graph":[{"@type":"Article","inLanguage":"fa","mainEntityOfPage":{"@id":"#page"}},
        {"@id":"#page","url":"../en/"},{"@type":"Organization","url":"/shared/"}]});
    let mut checks = vec![];
    localized_entities(
        &ctx,
        &graph,
        &mut checks,
        localized_canonical(&ctx).as_ref(),
    );
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0]["property"], "mainEntityOfPage");
    assert_eq!(checks[0]["observed"], "https://example.test/en/");
}

#[test]
fn shared_and_conflicting_canonical_targets_for_schema() {
    let mut ctx = Context::from_html("https://example.test/a", "<link rel=canonical href='/b'>");
    ctx.headers
        .insert("link".into(), "</b>; rel=canonical".into());
    assert_eq!(localized_canonical(&ctx).unwrap().path(), "/b");
    ctx.headers
        .insert("link".into(), "</c>; rel=canonical".into());
    assert!(localized_canonical(&ctx).is_none());
}
fn structured_data(page: &Context) -> Value {
    static SCRIPTS: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("script[type='application/ld+json' i]").expect("fixed selector")
    });
    static ITEMS: LazyLock<Selector> =
        LazyLock::new(|| Selector::parse("[itemscope], [typeof]").expect("fixed selector"));
    let (mut total, mut valid, mut invalid, mut microdata, mut rdfa) = (0, 0, 0, 0, 0);
    let mut localized = Vec::new();
    let canonical = std::cell::LazyCell::new(|| localized_canonical(page));
    let mut remaining = JSON_LD_READ_LIMIT;
    let mut types = BTreeSet::new();
    let mut truncated = false;
    for script in page.document.select(&SCRIPTS) {
        total += 1;
        if total > JSON_LD_SCRIPT_LIMIT || remaining == 0 {
            continue;
        }
        let body = script.text().try_fold(String::new(), |mut body, part| {
            if part.len() > remaining {
                None
            } else {
                remaining -= part.len();
                body.push_str(part);
                Some(body)
            }
        });
        if let Some(body) = body {
            match crate::rules::group2::jsonld::parse(&body) {
                Ok(value) => {
                    valid += 1;
                    localized_entities(page, &value, &mut localized, canonical.as_ref());
                    json_ld_types(&value, &mut types, &mut truncated);
                }
                Err(error) if error.starts_with(crate::rules::group2::jsonld::SAFETY_PREFIX) => (),
                Err(_) => invalid += 1,
            }
        }
    }
    for node in page.document.select(&ITEMS) {
        let attrs = node.value();
        if attrs.attr("itemscope").is_some() {
            microdata += 1;
            for kind in attrs
                .attr("itemtype")
                .unwrap_or("")
                .split_ascii_whitespace()
            {
                record_type(&mut types, &mut truncated, kind);
            }
        }
        if let Some(kinds) = attrs.attr("typeof") {
            rdfa += 1;
            for kind in kinds.split_ascii_whitespace() {
                record_type(&mut types, &mut truncated, kind);
            }
        }
    }
    let mut group = json!({
        "jsonLdScripts": total, "validJsonLdScripts": valid, "invalidJsonLdScripts": invalid,
        "unmeasuredJsonLdScripts": total - valid - invalid, "types": types,
        "microdataItems": microdata, "rdfaItems": rdfa,
    });
    if !localized.is_empty() {
        group["localization"] = json!(localized);
    }
    if truncated {
        group["typesTruncated"] = json!(true);
    }
    group
}

fn external_links(page: &Context) -> Value {
    let mut list = Sample::new(24, EXTERNAL_LINK_SAMPLE_BYTES);
    for (url, anchor) in page.original_external_elements() {
        if let Some(address) = evidence_url(url) {
            list.observe(|| {
                let mut item = Map::new();
                with_url(&mut item, address);
                item.insert(
                    "anchor".into(),
                    json!(compact_text(&anchor_text(anchor), 88)),
                );
                item.insert("nofollow".into(), json!(has_link_rel(anchor, "nofollow")));
                Value::Object(item)
            });
        }
    }
    list.finish()
}

fn known_resource_type(raw: &str) -> Option<&'static str> {
    [
        "script",
        "stylesheet",
        "style",
        "image",
        "font",
        "audio",
        "video",
        "media",
        "document",
        "frame",
        "track",
        "object",
        "manifest",
        "fetch",
        "xhr",
        "eventsource",
        "websocket",
        "ping",
        "preflight",
    ]
    .into_iter()
    .find(|kind| raw.eq_ignore_ascii_case(kind))
}

fn declared_resource(element: ElementRef<'_>) -> Option<(&'static str, &str)> {
    let node = element.value();
    let (kind, href) = match node.name() {
        "link" => {
            let rel = node.attr("rel")?;
            let kind = rel.split_ascii_whitespace().find_map(|token| {
                if token.eq_ignore_ascii_case("stylesheet") {
                    Some("stylesheet")
                } else if token.eq_ignore_ascii_case("icon")
                    || token.eq_ignore_ascii_case("apple-touch-icon")
                {
                    Some("image")
                } else if token.eq_ignore_ascii_case("modulepreload") {
                    Some("script")
                } else if token.eq_ignore_ascii_case("manifest") {
                    Some("manifest")
                } else if token.eq_ignore_ascii_case("preload")
                    || token.eq_ignore_ascii_case("prefetch")
                {
                    Some(
                        node.attr("as")
                            .and_then(known_resource_type)
                            .unwrap_or("preload"),
                    )
                } else {
                    None
                }
            })?;
            (kind, node.attr("href")?)
        }
        "img" => (
            "image",
            node.attr("src")
                .filter(|src| !src.trim().is_empty())
                .or_else(|| node.attr("data-src"))?,
        ),
        "script" => ("script", node.attr("src")?),
        "video" => ("video", node.attr("src")?),
        "audio" => ("audio", node.attr("src")?),
        "source" => ("media", node.attr("src")?),
        "track" => ("track", node.attr("src")?),
        "iframe" => ("frame", node.attr("src")?),
        "embed" => ("object", node.attr("src")?),
        "object" => ("object", node.attr("data")?),
        _ => return None,
    };
    (!href.trim().is_empty() && !href.starts_with('#')).then_some((kind, href))
}

fn declared_resources(page: &Context) -> Value {
    static SOURCES: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("link[href],img[src],img[data-src],img[srcset],script[src],video[src],video[poster],audio[src],source[src],source[srcset],track[src],iframe[src],embed[src],object[data]")
            .expect("fixed selector")
    });
    let mut list = Sample::new(24, RESOURCE_SAMPLE_BYTES);
    let base = page.original_document_base();
    let mut add = |kind, raw: &str| {
        if let Some(address) = base.join(raw).ok().and_then(|url| {
            (url.as_str().len() <= 2048)
                .then_some(url)
                .and_then(evidence_url)
        }) {
            list.observe(|| {
                let mut item = Map::new();
                with_url(&mut item, address);
                item.insert("type".into(), json!(kind));
                Value::Object(item)
            });
        }
    };
    for node in page.document.select(&SOURCES) {
        if let Some((kind, href)) = declared_resource(node) {
            add(kind, href);
        }
        if node.value().name() == "video"
            && let Some(poster) = node
                .value()
                .attr("poster")
                .filter(|src| !src.trim().is_empty())
        {
            add("image", poster);
        }
        if let Some(srcset) = node.value().attr("srcset") {
            // Data URLs contain commas and aren't relevant to HTTP resource rows.
            if !srcset.to_ascii_lowercase().contains("data:") {
                for source in srcset
                    .split(',')
                    .filter_map(|item| item.split_ascii_whitespace().next())
                {
                    add("image", source);
                }
            }
        }
    }
    list.finish()
}

fn resource_mime(kind: &str, media: &str) -> Option<(&'static str, bool)> {
    let m = media
        .strip_prefix("application/")
        .or_else(|| media.strip_prefix("text/"));
    Some(match kind {
        "script" => (
            "JavaScript",
            matches!(
                m,
                Some("javascript" | "x-javascript" | "ecmascript" | "x-ecmascript")
            ) || matches!(
                media,
                "text/jscript"
                    | "text/livescript"
                    | "text/javascript1.0"
                    | "text/javascript1.1"
                    | "text/javascript1.2"
                    | "text/javascript1.3"
                    | "text/javascript1.4"
                    | "text/javascript1.5"
            ),
        ),
        "style" | "stylesheet" => ("text/css", media == "text/css"),
        "image" => ("image/*", media.starts_with("image/")),
        "font" => (
            "font/*",
            media.starts_with("font/")
                || matches!(
                    media,
                    "application/font-woff"
                        | "application/x-font-ttf"
                        | "application/x-font-opentype"
                        | "application/vnd.ms-fontobject"
                        | "application/font-sfnt"
                ),
        ),
        "track" => ("text/vtt", media == "text/vtt"),
        _ => return None,
    })
}

#[test]
fn observed_mime_uses_resource_role() {
    assert_eq!(
        resource_mime("stylesheet", "text/html"),
        Some(("text/css", false))
    );
    assert_eq!(
        resource_mime("script", "application/x-javascript"),
        Some(("JavaScript", true))
    );
    assert_eq!(
        resource_mime("image", "image/avif"),
        Some(("image/*", true))
    );
    assert!(resource_mime("document", "text/html").is_none());
}

/// Keep the inventory header bounded. Redacted queries cannot establish resource identity.
#[derive(Default)]
pub(super) struct Mismatches(Vec<Value>);

impl Mismatches {
    pub(super) fn observe(&mut self, source: &str, evidence: &Value) {
        let Some((page, _)) = validate_url(source).ok().and_then(evidence_url) else {
            return;
        };
        for item in super::rows(&evidence["resources"]["observed"]["items"]) {
            if item["mimeAssessment"] != "MIME mismatch"
                || item["queryRedacted"] == true
                || item["requestedQueryRedacted"] == true
            {
                continue;
            }
            let group = if let Some(row) = self.0.iter_mut().find(|row| {
                ["url", "requestedUrl", "expectedType", "contentType"]
                    .iter()
                    .all(|key| row[*key] == item[*key])
            }) {
                row
            } else {
                if self.0.len() >= 24 {
                    continue;
                }
                let mut row = item.clone();
                row["pages"] = json!([]);
                self.0.push(row);
                self.0.last_mut().unwrap()
            };
            let pages = group["pages"].as_array_mut().unwrap();
            if pages.len() < 5 && page.len() <= 512 && !pages.iter().any(|url| url == &page) {
                pages.push(json!(page));
            }
        }
    }

    pub(super) fn attach(self, coverage: &mut Value) {
        if !self.0.is_empty() {
            coverage["resourceMismatches"] = Value::Array(self.0)
        }
    }
}

#[test]
fn shared_resource_evidence_preserves_pages_without_queries() {
    let mut groups = Mismatches::default();
    let evidence = json!({"resources":{"observed":{"items":[{"url":"https://example.test/a","mimeAssessment":"MIME mismatch","contentType":"text/html","expectedType":"text/css"}]}}});
    for path in ["one?q=private", "two", "one"] {
        groups.observe(&format!("https://example.test/{path}"), &evidence);
    }
    assert_eq!(groups.0.len(), 1);
    assert_eq!(
        groups.0[0]["pages"],
        json!(["https://example.test/one", "https://example.test/two"])
    );
}

#[test]
fn mime_mismatch_survives_a_full_sample_of_valid_assets() {
    let mut page = Context::from_html("https://example.test/", "");
    let mut assets = vec![
        json!({"url":"https://example.test/a","statusCode":200,"resourceType":"image","headers":{"content-type":"image/png"}});
        25
    ];
    assets.push(json!({"url":"https://example.test/style","resourceType":"stylesheet","statusCode":200,"headers":{"content-type":"text/html"}}));
    page.assets = Some(assets);
    let sample = observed_resources(&page).unwrap();
    assert_eq!(sample["total"], 26);
    assert_eq!(sample["items"][0]["mimeAssessment"], "MIME mismatch");
    assert_eq!(sample["truncated"], true);
}

pub(super) fn weights(page: &Context) -> Option<Value> {
    let assets = page.assets.as_ref()?;
    let diag = page.render_diagnostics.as_ref()?;
    let document = diag["documentBodyBytes"].as_u64();
    let frames = diag["frameBodyBytes"].as_u64().unwrap_or_default();
    let mut totals = [document.unwrap_or_default().saturating_add(frames), 0, 0, 0];
    let mut examples: [Vec<Value>; 4] = Default::default();
    let partial = diag["captureState"] != "complete"
        || diag["renderError"].is_string()
        || assets.len() >= MAX_CAPTURED_ASSETS
        || !rows(&diag["failedRequests"]).is_empty()
        || !rows(&diag["blockedRequests"]).is_empty()
        || page.rendered_document_url().as_ref() != Some(&page.document_url());
    let mut incomplete = [partial; 4];
    incomplete[0] |= document.is_none() || diag["partialFrameBody"] == true;
    for a in assets {
        let kind = match a["resourceType"].as_str() {
            Some("image") => 1,
            Some("script") => 2,
            Some("stylesheet") => 3,
            _ => 4,
        };
        for i in [0, kind].into_iter().filter(|i| *i < 4) {
            let Some(bytes) = a["bodyBytes"].as_u64() else {
                incomplete[i] = true;
                continue;
            };
            incomplete[i] |=
                matches!(a["statusCode"].as_u64(), None | Some(206 | 304)) || a["failed"] == true;
            totals[i] = totals[i].saturating_add(bytes);
            if let Some((url, _)) = a["url"]
                .as_str()
                .and_then(|u| validate_url(u).ok())
                .and_then(evidence_url)
            {
                examples[i].push(json!({"url":compact_text(&url,120),"bytes":bytes}));
                examples[i].sort_by_key(|r| std::cmp::Reverse(r["bytes"].as_u64()));
                examples[i].truncate(3);
            }
        }
    }
    Some(
        json!({"bytes":totals,"partial":incomplete,"largest":examples,"document":document,"frames":frames}),
    )
}

fn observed_resources(page: &Context) -> Option<Value> {
    let assets = page.assets.as_ref()?;
    let failures = page
        .render_diagnostics
        .as_ref()
        .map(|doc| rows(&doc["failedRequests"]))
        .unwrap_or_default();
    let mut list = Sample::new(24, RESOURCE_SAMPLE_BYTES);
    fn request_identity(asset: &Value) -> Option<(&str, Option<u64>)> {
        Some((asset["url"].as_str()?, asset["statusCode"].as_u64()))
    }
    let responses: HashSet<_> = assets.iter().filter_map(request_identity).collect();
    let failed_responses: HashSet<_> = failures.iter().filter_map(request_identity).collect();
    let observations = assets
        .iter()
        .map(|asset| {
            (
                asset,
                request_identity(asset).is_some_and(|request| failed_responses.contains(&request)),
            )
        })
        .chain(failures.iter().filter_map(|asset| {
            (!responses.contains(&request_identity(asset)?)).then_some((asset, true))
        }));
    // Classify before the evidence byte cap so late failures displace ordinary responses.
    let mut ranked = observations
        .map(|(asset, failed)| {
            let kind = asset["resourceType"]
                .as_str()
                .and_then(known_resource_type)
                .unwrap_or("other");
            let media = asset["headers"]["content-type"]
                .as_str()
                .and_then(super::media_type)
                .map(str::to_ascii_lowercase);
            let assessment = resource_mime(kind, media.as_deref().unwrap_or("")).map(
                |(expected, compatible)| {
                    let state = match asset["statusCode"].as_u64() {
                        _ if failed => "Request failed",
                        Some(200..=299) if media.is_none() => "Header unavailable",
                        Some(200..=299) if !compatible => "MIME mismatch",
                        Some(200..=299) => "Compatible",
                        None => "Unmeasured",
                        Some(300..=399) => "Redirect or cached response",
                        _ => "Request failed",
                    };
                    (expected, state)
                },
            );
            (asset, failed, kind, media, assessment)
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|row| !matches!(row.4, Some((_, "MIME mismatch"))));
    for (asset, failed, kind, media, assessment) in ranked {
        let address = asset["url"]
            .as_str()
            .and_then(|url| validate_url(url).ok())
            .and_then(evidence_url);
        if let Some(address) = address {
            list.observe(|| {
                let mut item = Map::new();
                with_url(&mut item, address);
                item.insert("type".into(), json!(kind));
                if let Some(status) = valid_status(asset["statusCode"].as_u64()) {
                    item.insert("status".into(), json!(status));
                }
                if failed {
                    item.insert("failed".into(), json!(true));
                }
                if let Some(bytes) = asset["headers"]["content-length"]
                    .as_str()
                    .and_then(|raw| raw.parse::<u64>().ok())
                {
                    item.insert("sizeBytes".into(), json!(bytes));
                }
                if let Some(media) = media {
                    item.insert("contentType".into(), Value::String(media));
                }
                if let Some((original, redacted)) = asset["redirectChain"][0]["url"]
                    .as_str()
                    .and_then(|u| validate_url(u).ok())
                    .and_then(evidence_url)
                {
                    item.insert("requestedUrl".into(), json!(original));
                    if redacted {
                        item.insert("requestedQueryRedacted".into(), json!(true));
                    }
                }
                if let Some((expected, state)) = assessment {
                    item.insert("expectedType".into(), json!(expected));
                    item.insert("mimeAssessment".into(), json!(state));
                }
                Value::Object(item)
            });
        }
    }
    let browser_cap_reached =
        assets.len() >= MAX_CAPTURED_ASSETS || failures.len() >= MAX_CAPTURED_FAILED_REQUESTS;
    let mut group = list.finish();
    if browser_cap_reached {
        group["truncated"] = json!(true);
        group["totalIsLowerBound"] = json!(true);
    }
    Some(group)
}

fn performance(page: &Context) -> Option<Value> {
    let metrics = page.cwv.as_ref()?;
    let mut group = Map::new();
    for (source, key) in [
        ("fcp", "fcpMs"),
        ("ttfb", "ttfbMs"),
        ("tbt", "tbtMs"),
        ("lcp", "lcpMs"),
        ("cls", "cls"),
        ("inp", "inpMs"),
    ] {
        if let Some(value) = observed_number(&metrics[source]) {
            group.insert(key.into(), json!(value));
        }
    }
    if group.contains_key("inpMs") && metrics["inpSynthetic"] == true {
        group.insert("inpSynthetic".into(), json!(true));
    }
    let candidate = &metrics["lcpCandidate"];
    if let Some(kind) = candidate["type"].as_str().filter(|kind| {
        matches!(
            *kind,
            "image" | "video-poster" | "video-frame" | "background-image" | "text" | "unknown"
        )
    }) {
        group.insert("lcpCandidateType".into(), json!(kind));
    }
    if let Some((url, redacted)) = candidate["src"]
        .as_str()
        .and_then(|url| validate_url(url).ok())
        .and_then(evidence_url)
        .filter(|(url, _)| url.len() <= PERFORMANCE_URL_LIMIT)
    {
        group.insert("lcpResourceUrl".into(), json!(url));
        if redacted {
            group.insert("lcpResourceQueryRedacted".into(), json!(true));
        }
    }
    (!group.is_empty()).then_some(Value::Object(group))
}

// https://www.bing.com/webmasters/help/new-ai-preferences-2t1cc16d
fn bing_preferences(page: &Context) -> Value {
    let mut declarations = Vec::new();
    let mut collect = |agent: &str, source: &str, raw: &str| {
        let Some((name, value)) = raw.split_once(':') else {
            return;
        };
        let name = name.trim().to_ascii_lowercase();
        if !matches!(name.as_str(), "ai-training" | "ai-grounding") {
            return;
        }
        let value = compact_text(value.trim(), 40).to_ascii_lowercase();
        let valid = matches!(value.as_str(), "allow" | "disallow")
            || (name == "ai-grounding" && value == "disallowextended");
        declarations.push(json!({"source":source,"agent":agent,"name":name,"value":if valid{&value}else{"invalid"}}));
    };
    for name in ["robots", "bingbot"] {
        for tag in page.select(&format!("head meta[name={name} i]")) {
            for part in tag.attr("content").unwrap_or("").split(',') {
                collect(name, "meta", part)
            }
        }
    }
    for (agent, part) in
        crate::engine::robots_header_values(page.header("x-robots-tag").unwrap_or(""))
    {
        if agent.is_none_or(|a| a == "*" || a.eq_ignore_ascii_case("bingbot")) {
            collect(agent.unwrap_or("*"), "X-Robots-Tag", part);
        }
    }
    let site = match crate::crawler::diagnostics::robots(page) {
        Some(body) => {
            let matcher = crate::crawler::RobotsMatcher::for_product(body, "__usage_ai-training");
            if matcher.matched_agent.as_deref() != Some("__usage_ai-training") {
                "allow (default)"
            } else {
                match matcher.decision(page.document_url().as_str()) {
                    (_, None) => "allow (default)",
                    (true, _) => "allow",
                    (false, _) => "disallow",
                }
            }
        }
        None => "unavailable",
    };
    let effective = |name: &str, fallback: &str| {
        let values = declarations
            .iter()
            .filter(|v| v["name"] == name)
            .map(|v| v["value"].as_str().unwrap())
            .collect::<BTreeSet<_>>();
        match values.len() {
            0 => fallback.to_owned(),
            1 => values.first().unwrap().to_string(),
            _ => "conflict".to_owned(),
        }
    };
    json!({"training":effective("ai-training",site),"grounding":effective("ai-grounding","allow (default)"),"siteTraining":site,"declarations":declarations.iter().take(16).collect::<Vec<_>>(),"total":declarations.len()})
}

#[test]
fn bing_ignores_legacy_flags_and_distinguishes_invalid_and_conflicting_preferences() {
    let mut ctx = Context::from_html(
        "https://example.test/",
        "<meta name=robots content='noarchive,nocache'>",
    );
    let prefs = bing_preferences(&ctx);
    assert_eq!(prefs["training"], "unavailable");
    ctx.robots_response_status = Some(200);
    ctx.robots_txt = Some("<html>error</html>".into());
    assert_eq!(bing_preferences(&ctx)["siteTraining"], "unavailable");
    assert_eq!(prefs["total"], 0);
    ctx.headers.insert(
        "x-robots-tag".into(),
        "ai-training: allow, ai-grounding: invalid\nBingbot: ai-training:disallow".into(),
    );
    let prefs = bing_preferences(&ctx);
    assert_eq!(prefs["training"], "conflict");
    assert_eq!(prefs["grounding"], "invalid");
}

#[test]
fn bing_page_preferences_override_site_without_changing_crawl() {
    let mut page = Context::from_html(
        "https://example.test/",
        "<meta name=bingbot content='ai-training:allow'>",
    );
    page.robots_response_status = Some(200);
    page.robots_txt = Some("User-agent: __usage_ai-training\nDisallow: /".into());
    page.headers.insert(
        "x-robots-tag".into(),
        "Bingbot: ai-grounding:disallowextended\nGooglebot: ai-training:disallow".into(),
    );
    let pref = bing_preferences(&page);
    assert_eq!(pref["siteTraining"], "disallow");
    assert_eq!(pref["training"], "allow");
    assert_eq!(pref["grounding"], "disallowextended");
}
pub(super) fn capture(
    page: Option<&Context>,
    record: &Value,
    snapshot: Option<&Value>,
    html: bool,
) -> Option<Value> {
    let mut evidence = Map::new();
    if let Some(value) = response(page, record, snapshot) {
        evidence.insert("response".into(), value);
    }
    if let Some(page) = page {
        let mut resources = Map::new();
        if html {
            evidence.insert("bingPreferences".into(), bing_preferences(page));
            evidence.insert("headings".into(), headings(page));
            if !crate::captures::private_response(&page.headers) {
                let mut authors = Vec::new();
                if let Some(name) = page.attr("meta[name=author i]", "content") {
                    authors.push(
                        json!({"source":"meta author","name":super::compact_text(&name,180)}),
                    );
                }
                if let Some(entities) = super::history::schema_sample(page).as_object() {
                    for entity in entities.values() {
                        let author = &entity["author"];
                        if let Some(name) = author.as_str().or_else(|| author["name"].as_str()) {
                            authors.push(
                            json!({"source":"JSON-LD author","name":super::compact_text(name,180)}),
                        );
                        }
                    }
                }
                if !authors.is_empty() {
                    evidence.insert("authors".into(), json!(authors));
                }
            }
            evidence.insert("structuredData".into(), structured_data(page));
            evidence.insert("externalLinks".into(), external_links(page));
            resources.insert("declared".into(), declared_resources(page));
        }
        if let Some(observed) = observed_resources(page) {
            resources.insert("observed".into(), observed);
        }
        if !resources.is_empty() {
            evidence.insert("resources".into(), Value::Object(resources));
        }
        if let Some(value) = performance(page) {
            evidence.insert("performance".into(), value);
        }
    }
    (!evidence.is_empty()).then_some(Value::Object(evidence))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_existing_evidence_and_keeps_queries_credentials_and_raw_payloads_out() {
        let url = "https://example.test/entry";
        let mut page = Context::from_html(
            url,
            r#"
            <base href="https://cdn.example.test/files/">
            <h1>Overview</h1><h3> What <em>we offer</em> </h3>
            <script type="application/ld+json">{"@graph":[{"@type":["Product","Thing"],"sku":"do-not-store"}]}</script>
            <script type="application/ld+json">{broken}</script>
            <div itemscope itemtype="https://schema.org/Article"><span typeof="schema:Person"></span></div>
            <a href="guide?token=do-not-store#hidden-fragment" rel="UGC NOFOLLOW">Guide</a>
            <a href="https://user:password@other.test/hidden">Credentials</a>
            <a href="mailto:someone@example.test">Contact</a>
            <link rel="canonical" href="/destination">
            <link rel="stylesheet" href="theme.css">
            <img src="hero.png?token=do-not-store" srcset="hero-1x.png 1x, hero-2x.png 2x">
            <video poster="poster.webp"></video>
            <script src="javascript:alert(1)"></script>
            "#,
        );
        page.headers
            .insert("content-type".into(), "text/html; charset=utf-8".into());
        page.headers
            .insert("set-cookie".into(), "session=do-not-store".into());
        page.headers
            .insert("authorization".into(), "Bearer do-not-store".into());
        page.headers
            .insert("x-api-token".into(), "do-not-store".into());
        page.robots_response_status = Some(404);
        page.redirect_chain = vec![
            json!({"url":"https://example.test/entry?token=do-not-store","statusCode":301}),
            json!({"url":"https://example.test/destination","statusCode":200}),
        ];
        page.assets = Some(vec![
            json!({"url":"https://cdn.example.test/files/hero.png?token=do-not-store","resourceType":"image","statusCode":200,"headers":{"content-type":"IMAGE/PNG; charset=x","content-length":"2048","set-cookie":"do-not-store"}}),
            json!({"url":"https://cdn.example.test/files/bad.js","resourceType":"script","statusCode":404}),
        ]);
        page.render_diagnostics = Some(json!({"failedRequests":[
            {"url":"https://cdn.example.test/files/bad.js","resourceType":"script","statusCode":404,"failure":"do-not-store"},
            {"url":"https://cdn.example.test/files/network.js","resourceType":"script","failure":"do-not-store"}
        ]}));
        page.cwv = Some(
            json!({"fcp":430,"cls":0,"inp":12,"inpSynthetic":true,"tbt":-1,
            "lcpCandidate":{"type":"image","src":"https://cdn.example.test/files/hero.png?token=do-not-store","element":"do-not-store"}}),
        );
        let evidence = capture(Some(&page), &json!({}), None, true).unwrap();
        assert_eq!(
            evidence["response"]["headers"],
            json!([{"name":"content-type","value":"text/html; charset=utf-8"}])
        );
        assert_eq!(
            evidence["response"]["redirects"],
            json!([
                {"url":"https://example.test/entry","queryRedacted":true,"status":301},
                {"url":"https://example.test/destination","status":200}
            ])
        );
        assert_eq!(evidence["response"]["robotsStatus"], 404);
        assert_eq!(
            evidence["headings"],
            json!({"total":2,"truncated":false,"items":[{"level":1,"text":"Overview"},{"level":3,"text":"What we offer"}]})
        );
        assert_eq!(
            evidence["structuredData"],
            json!({"jsonLdScripts":2,"validJsonLdScripts":1,"invalidJsonLdScripts":1,
            "unmeasuredJsonLdScripts":0,"types":["Product","Thing","https://schema.org/Article","schema:Person"],"microdataItems":1,"rdfaItems":1})
        );
        assert_eq!(
            evidence["externalLinks"],
            json!({"total":1,"truncated":false,"items":[
                {"url":"https://cdn.example.test/files/guide","queryRedacted":true,"anchor":"Guide","nofollow":true}
            ]})
        );
        assert_eq!(evidence["resources"]["declared"]["total"], 5);
        assert_eq!(
            evidence["resources"]["declared"]["items"][0]["url"],
            "https://cdn.example.test/files/theme.css"
        );
        assert_eq!(evidence["resources"]["observed"]["total"], 3);
        assert_eq!(
            evidence["resources"]["observed"]["items"][0]["contentType"],
            "image/png"
        );
        assert_eq!(
            evidence["resources"]["observed"]["items"][0]["sizeBytes"],
            2048
        );
        assert_eq!(
            evidence["resources"]["observed"]["items"][1]["failed"],
            true
        );
        assert_eq!(
            evidence["resources"]["observed"]["items"][2]["failed"],
            true
        );
        assert_eq!(evidence["performance"]["cls"].as_f64(), Some(0.0));
        assert_eq!(evidence["performance"]["inpSynthetic"], true);
        assert_eq!(evidence["performance"]["lcpResourceQueryRedacted"], true);
        assert!(evidence["performance"].get("tbtMs").is_none());
        for secret in [
            "do-not-store",
            "hidden-fragment",
            "password",
            "set-cookie",
            "authorization",
            "javascript:",
        ] {
            assert!(!evidence.to_string().contains(secret), "retained {secret}");
        }
    }

    #[test]
    fn measured_empty_groups_and_failed_response_observations_are_distinct() {
        let mut page = Context::from_html("https://example.test/", "<title>Title</title>");
        let no_record = json!({});
        let nobody = capture(Some(&page), &no_record, None, true).unwrap();
        assert!(nobody.get("response").is_none());
        assert!(nobody.get("performance").is_none());
        assert!(nobody["resources"].get("observed").is_none());
        assert_eq!(nobody["headings"]["items"], json!([]));
        assert_eq!(nobody["externalLinks"]["total"], 0);
        page.assets = Some(vec![]);
        let snapshot = json!({"loadTime":0,"headers":{}});
        let observed = capture(Some(&page), &no_record, Some(&snapshot), true).unwrap();
        assert_eq!(observed["response"], json!({"headers":[],"redirects":[]}));
        assert_eq!(
            observed["resources"]["observed"],
            json!({"total":0,"truncated":false,"items":[]})
        );
        assert!(capture(None, &json!({"blocked":true}), None, false).is_none());
        let loop_record = json!({"redirectLoop":true,"redirectChain":[
            {"url":"https://example.test/first", "status":302},
            {"url":"https://example.test/second", "status":307},
            {"url":"https://example.test/first", "status":302}
        ]});
        let loop_evidence = capture(None, &loop_record, None, false).unwrap();
        assert_eq!(loop_evidence["response"]["redirectLoop"], true);
        assert_eq!(
            loop_evidence["response"]["redirects"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert!(loop_evidence.get("headings").is_none());
    }

    #[test]
    fn preserves_counts_and_flags_samples_when_evidence_reaches_limits() {
        let text = "📄".repeat(200);
        let mut html = (0..100).map(|i| format!(
            "<h2>{text}</h2><a href='https://external.test/{i}/{text}'>External</a><script src='/scripts/{i}.js'></script>"
        )).collect::<String>();
        html.push_str(&format!(
            "<script type='application/ld+json'>\"{}\"</script>",
            "x".repeat(JSON_LD_READ_LIMIT)
        ));
        html.push_str(&"<script type='application/ld+json'>{}</script>".repeat(20));
        let mut page = Context::from_html("https://example.test/", &html);
        page.assets = Some((0..MAX_CAPTURED_ASSETS).map(|i| json!({
            "url":format!("https://example.test/asset/{i}"),"resourceType":"script","statusCode":200,
        })).collect());
        let evidence = capture(Some(&page), &json!({}), None, true).unwrap();
        for group in [
            &evidence["headings"],
            &evidence["externalLinks"],
            &evidence["resources"]["declared"],
        ] {
            assert_eq!(group["total"], 100);
            assert_eq!(group["truncated"], true);
            assert!(group["items"].as_array().unwrap().len() < 24);
        }
        assert_eq!(
            evidence["resources"]["observed"]["total"],
            MAX_CAPTURED_ASSETS
        );
        assert_eq!(evidence["resources"]["observed"]["totalIsLowerBound"], true);
        assert_eq!(evidence["structuredData"]["jsonLdScripts"], 21);
        assert_eq!(evidence["structuredData"]["unmeasuredJsonLdScripts"], 6);
        assert!(serde_json::to_vec(&evidence).unwrap().len() < 7000);
    }
}

#[test]
fn resource_totals_include_document_and_omit_unknown_sizes() {
    let mut page = Context::from_html("https://site.test/", "<p>Text</p>");
    page.rendered_html = Some(page.html.clone());
    page.render_diagnostics = Some(json!({"captureState":"complete","documentBodyBytes":120}));
    page.assets = Some(vec![
        json!({"url":"https://site.test/style","resourceType":"stylesheet","bodyBytes":6,"statusCode":200}),
        json!({"url":"https://site.test/style","resourceType":"stylesheet","bodyBytes":6,"statusCode":200}),
        json!({"url":"https://site.test/art","resourceType":"image","statusCode":304}),
    ]);
    let result = weights(&page).unwrap();
    assert_eq!(result["bytes"], json!([132, 0, 0, 12]));
    assert_eq!(result["partial"], json!([true, true, false, false]));
    page.assets.as_mut().unwrap().pop();
    page.render_diagnostics.as_mut().unwrap()["frameBodyBytes"] = json!(1024);
    let result = weights(&page).unwrap();
    assert_eq!(result["bytes"], json!([1156, 0, 0, 12]));
    assert_eq!(result["partial"][0], false);
}
