//! Bounded sitemap traversal and complete inventory evidence from the pinned reference.
use crate::context::{validate_url, BodyLimitExceeded, FetchedPage, Fetcher, RequestOptions};
use anyhow::Result;
use quick_xml::{
    escape::resolve_xml_entity,
    events::Event,
    name::{Namespace, ResolveResult},
    NsReader,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    io::Read,
    sync::LazyLock,
    time::{Duration, Instant},
};
use url::Url;
pub const MAX_CHILD_SITEMAPS: usize = 10;
pub const MAX_URLS: usize = 50_000;
pub const MAX_SITEMAP_BYTES: usize = 50 * 1024 * 1024;
const MAX_ROOT_SITEMAPS: usize = 10;
const MAX_SITEMAP_REDIRECTS: usize = 5;
const SITEMAP_TIMEOUT_MS: u64 = 10_000;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SitemapResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    pub urls: Vec<String>,
    pub entries: Vec<Value>,
    pub sources: Vec<String>,
    pub is_index: bool,
    pub skipped_sitemaps: usize,
    pub documents: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_sources: Option<Map<String, Value>>,
    pub complete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documents_attempted: Option<usize>,
    #[serde(skip)]
    pub entry_sources: Vec<String>,
    pub gaps: Vec<Value>,
}
static INDEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<sitemapindex[\s>]").unwrap());
static URLSET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<urlset[\s>]").unwrap());
static URL_BLOCKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<url[\s>].*?</url>").unwrap());
static CHILD_BLOCKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<sitemap[\s>].*?</sitemap>").unwrap());
static LOC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<loc[^>]*>\s*(.*?)\s*</loc>").unwrap());
static DECLARATIONS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^\s*Sitemap:\s*(\S+)\s*$").unwrap());
static TAGS: LazyLock<HashMap<&'static str, Regex>> = LazyLock::new(|| {
    ["loc", "lastmod", "changefreq", "priority"]
        .into_iter()
        .map(|tag| {
            (
                tag,
                Regex::new(&format!(r"(?is)<{tag}[^>]*>\s*(.*?)\s*</{tag}>")).unwrap(),
            )
        })
        .collect()
});
static FLOAT_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[+-]?(?:Infinity|(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)").unwrap()
});
pub fn decode_xml(value: &str) -> String {
    static CDATA: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<!\[CDATA\[(.*?)\]\]>").unwrap());
    static NUMERIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#([0-9]+);").unwrap());
    let value = CDATA
        .replace_all(value, "$1")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    NUMERIC
        .replace_all(&value, |c: &regex::Captures<'_>| {
            c[1].parse::<u64>()
                .ok()
                .and_then(|n| char::from_u32((n % 65536) as u32))
                .unwrap_or('\u{fffd}')
                .to_string()
        })
        .replace("&amp;", "&")
}
fn tag_text(fragment: &str, tag: &str) -> Option<String> {
    TAGS.get(tag)?
        .captures(fragment)
        .map(|c| decode_xml(c[1].trim()))
}
fn priority_field(text: &str) -> Option<Value> {
    let value = FLOAT_PREFIX.find(text)?.as_str().parse::<f64>().ok()?;
    Some(
        if value.is_finite()
            && value.fract() == 0.
            && value >= i64::MIN as f64
            && value < i64::MAX as f64
        {
            json!(value as i64)
        } else {
            json!(value)
        },
    )
}
pub fn is_sitemap_index(xml: &str) -> bool {
    INDEX.is_match(xml)
}
pub fn parse_sitemap_entries(xml: &str) -> Vec<Value> {
    let mut entries = vec![];
    for block in URL_BLOCKS.find_iter(xml) {
        let Some(loc) = tag_text(block.as_str(), "loc").filter(|v| !v.is_empty()) else {
            continue;
        };
        let mut entry = json!({"loc":loc});
        for tag in ["lastmod", "changefreq"] {
            if let Some(value) = tag_text(block.as_str(), tag).filter(|v| !v.is_empty()) {
                entry[tag] = json!(value)
            }
        }
        if let Some(priority) =
            tag_text(block.as_str(), "priority").and_then(|text| priority_field(&text))
        {
            entry["priority"] = priority;
        }
        entries.push(entry)
    }
    if entries.is_empty() {
        for capture in LOC.captures_iter(xml) {
            entries.push(json!({"loc":decode_xml(capture[1].trim())}));
        }
    }
    entries
}
pub fn parse_sitemap_index(xml: &str) -> Vec<String> {
    CHILD_BLOCKS
        .find_iter(xml)
        .filter_map(|block| tag_text(block.as_str(), "loc").filter(|s| !s.is_empty()))
        .collect()
}
pub fn parse_sitemap_declarations(robots: &str) -> Vec<String> {
    DECLARATIONS
        .captures_iter(robots)
        .map(|c| c[1].trim().to_owned())
        .collect()
}
fn fetch_document(fetcher: &Fetcher, url: &str, gaps: &mut Vec<Value>) -> Result<Option<String>> {
    let response = fetcher.request(
        url,
        RequestOptions {
            timeout_ms: Some(SITEMAP_TIMEOUT_MS),
            max_bytes: MAX_SITEMAP_BYTES,
            retry_rate_limits: false,
            scheduled: false,
            ..Default::default()
        },
    );
    decode_document(fetcher, url, response, gaps, false)
}

fn decode_document(
    fetcher: &Fetcher,
    url: &str,
    response: Result<FetchedPage>,
    gaps: &mut Vec<Value>,
    require_utf8: bool,
) -> Result<Option<String>> {
    let page = match response {
        Ok(page) => page,
        Err(error) => {
            if fetcher.cancelled() {
                return Err(error);
            }
            let exceeded = BodyLimitExceeded::from_error(&error);
            let opaque_gzip = Url::parse(url)
                .is_ok_and(|candidate| candidate.path().to_ascii_lowercase().ends_with(".gz"));
            if let Some(exceeded) = exceeded.filter(|limit| limit.decoded && !opaque_gzip) {
                gaps.push(json!({"kind":"too-large","url":url,"bytesAtLeast":exceeded.limit + 1}));
                return Ok(None);
            }
            gaps.push(json!({"kind":"fetch-failed","url":url}));
            return Ok(None);
        }
    };
    if !(200..300).contains(&page.status) {
        gaps.push(json!({"kind":"fetch-failed","url":url,"status":page.status}));
        return Ok(None);
    }
    if page.bytes.len() > 2 && page.bytes.starts_with(&[0x1f, 0x8b]) {
        let mut bytes = vec![];
        let decoded = flate2::read::MultiGzDecoder::new(page.bytes.as_slice())
            .take(MAX_SITEMAP_BYTES as u64 + 1)
            .read_to_end(&mut bytes);
        if bytes.len() > MAX_SITEMAP_BYTES {
            gaps.push(json!({"kind":"too-large","url":url,"bytesAtLeast":bytes.len()}));
            return Ok(None);
        }
        if decoded.is_err() {
            gaps.push(json!({"kind":"fetch-failed","url":url}));
            return Ok(None);
        }
        return Ok(if require_utf8 {
            match String::from_utf8(bytes) {
                Ok(xml) => Some(xml),
                Err(_) => {
                    gaps.push(json!({"kind":"invalid","url":url}));
                    None
                }
            }
        } else {
            Some(String::from_utf8_lossy(&bytes).into_owned())
        });
    }
    if require_utf8 && std::str::from_utf8(&page.bytes).is_err() {
        gaps.push(json!({"kind":"invalid","url":url}));
        return Ok(None);
    }
    Ok(Some(page.html))
}

fn crawl_document(
    fetcher: &Fetcher,
    url: &str,
    gaps: &mut Vec<Value>,
    deadline: Option<Instant>,
    attempted: &mut usize,
    allowed_document: &mut impl FnMut(&Url) -> Result<bool>,
) -> Result<Option<String>> {
    let Ok(mut current) = validate_url(url) else {
        gaps.push(json!({"kind":"invalid","url":url}));
        return Ok(None);
    };
    let mut request_deadline = None;
    let mut seen = HashSet::new();
    for redirects in 0..=MAX_SITEMAP_REDIRECTS {
        anyhow::ensure!(!fetcher.cancelled(), "aborted: Audit cancelled");
        current.set_fragment(None);
        if !seen.insert(current.clone()) {
            break;
        }
        if deadline.is_some_and(|end| Instant::now() >= end) {
            gaps.push(json!({"kind":"deadline","url":url}));
            return Ok(None);
        }
        let allowed = allowed_document(&current)?;
        if deadline.is_some_and(|end| Instant::now() >= end) {
            gaps.push(json!({"kind":"deadline","url":url}));
            return Ok(None);
        }
        if !allowed {
            gaps.push(json!({"kind":"policy-blocked","url":url}));
            return Ok(None);
        }
        if redirects == 0 {
            *attempted += 1;
        }
        let end = *request_deadline
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(SITEMAP_TIMEOUT_MS));
        let response = fetcher.request(
            current.as_str(),
            RequestOptions {
                timeout_ms: Some(SITEMAP_TIMEOUT_MS),
                max_bytes: MAX_SITEMAP_BYTES,
                follow_redirects: false,
                retry_rate_limits: false,
                memoize: false,
                abandon_deadline: Some(deadline.map_or(end, |crawl_end| crawl_end.min(end))),
                ..Default::default()
            },
        );
        anyhow::ensure!(!fetcher.cancelled(), "aborted: Audit cancelled");
        if deadline.is_some_and(|end| Instant::now() >= end) {
            gaps.push(json!({"kind":"deadline","url":url}));
            return Ok(None);
        }
        let next = response
            .as_ref()
            .ok()
            .filter(|page| matches!(page.status, 301 | 302 | 303 | 307 | 308))
            .and_then(|page| page.header("location"))
            .and_then(|location| current.join(location).ok())
            .and_then(|target| validate_url(target.as_str()).ok());
        let Some(next) = next else {
            return decode_document(fetcher, current.as_str(), response, gaps, true);
        };
        current = next;
    }
    gaps.push(json!({"kind":"redirect-limit","url":url}));
    Ok(None)
}

#[derive(Default)]
struct SitemapDocument {
    is_index: bool,
    entries: Vec<Value>,
    children: Vec<String>,
    count: usize,
    invalid_locations: usize,
}

fn append_field(field: Option<usize>, values: &mut [Option<String>; 4], text: &str) {
    if let Some(slot) = field {
        if let Some(value) = values[slot].as_mut() {
            let limit = if slot == 0 { 2047 } else { 256 };
            if text.len() <= limit - value.len() {
                value.push_str(text);
            } else {
                values[slot] = None;
            }
        }
    }
}

impl SitemapDocument {
    fn add_location(&mut self, values: &[Option<String>; 4]) {
        self.count += 1;
        let Some(loc) = values[0].as_deref().map(str::trim).filter(|loc| {
            !loc.chars().any(|c| c.is_whitespace() || c.is_control()) && validate_url(loc).is_ok()
        }) else {
            self.invalid_locations += 1;
            return;
        };
        if self.is_index {
            if self.children.len() < MAX_URLS {
                self.children.push(loc.to_owned());
            }
        } else if self.entries.len() < MAX_URLS {
            let mut entry = json!({"loc":loc});
            for (name, value) in ["lastmod", "changefreq"].into_iter().zip(&values[1..3]) {
                if let Some(text) = value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    entry[name] = json!(text);
                }
            }
            if let Some(priority) = values[3].as_deref().map(str::trim).and_then(priority_field) {
                entry["priority"] = priority;
            }
            self.entries.push(entry);
        }
    }
}

// XML that drives network requests must have a real sitemap root, entry and loc.
// Keep the permissive legacy audit parser for runs that use only its evidence.
fn parse_discovery_xml(xml: &str, deadline: Option<Instant>) -> Option<SitemapDocument> {
    const SITEMAP_NS: Namespace<'_> = Namespace("http://www.sitemaps.org/schemas/sitemap/0.9");
    const FIELDS: [&str; 4] = ["loc", "lastmod", "changefreq", "priority"];
    let mut reader = NsReader::from_str(xml);
    reader.config_mut().check_comments = true;
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0usize;
    let mut document = None::<SitemapDocument>;
    let mut entry = false;
    let mut declaration = false;
    let mut namespaced_root = false;
    let mut field = None;
    let mut fields_seen = [false; 4];
    let mut values: [Option<String>; 4] = Default::default();
    loop {
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return None;
        }
        let (namespace, event) = reader.read_resolved_event().ok()?;
        if matches!(namespace, ResolveResult::Unknown(_)) {
            return None;
        }
        let namespaced = namespace == ResolveResult::Bound(SITEMAP_NS);
        let sitemap_tag = if namespaced_root {
            namespaced
        } else {
            namespace == ResolveResult::Unbound
        };
        match event {
            Event::Start(tag) => {
                depth += 1;
                if depth > 64 || tag.attributes().any(|attribute| attribute.is_err()) {
                    return None;
                }
                let name = tag.local_name();
                if depth == 1 {
                    if document.is_some()
                        || (!namespaced && namespace != ResolveResult::Unbound)
                        || !matches!(name.as_ref(), "urlset" | "sitemapindex")
                    {
                        return None;
                    }
                    namespaced_root = namespaced;
                    document = Some(SitemapDocument {
                        is_index: name.as_ref() == "sitemapindex",
                        ..Default::default()
                    });
                } else if depth == 2 {
                    let is_index = document.as_ref()?.is_index;
                    let entry_name = if is_index { "sitemap" } else { "url" };
                    entry = sitemap_tag && name.as_ref() == entry_name;
                    values = Default::default();
                    fields_seen = [false; 4];
                } else if depth == 3 && sitemap_tag && entry {
                    field = FIELDS
                        .iter()
                        .position(|name_bytes| *name_bytes == name.as_ref());
                    if let Some(slot) = field {
                        if fields_seen[slot] {
                            return None;
                        }
                        fields_seen[slot] = true;
                        values[slot] = Some(String::new());
                    }
                } else if field.is_some() {
                    return None;
                }
            }
            Event::End(_) => {
                if depth == 3 {
                    field = None;
                } else if depth == 2 && entry {
                    document.as_mut()?.add_location(&values);
                    entry = false;
                }
                depth = depth.checked_sub(1)?;
            }
            Event::Text(text) => {
                let text = text.xml10_content();
                if depth == 0 && !text.trim().is_empty() {
                    return None;
                }
                append_field(field, &mut values, &text);
            }
            Event::CData(text) if depth > 0 => {
                append_field(field, &mut values, &text.xml10_content());
            }
            Event::GeneralRef(reference) if depth > 0 => {
                let mut character = [0; 4];
                let text = match reference.resolve_char_ref().ok()? {
                    Some(value) if matches!(value, '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}') => {
                        value.encode_utf8(&mut character)
                    }
                    Some(_) => return None,
                    None => resolve_xml_entity(reference.as_ref())?,
                };
                append_field(field, &mut values, text);
            }
            Event::Decl(decl) if document.is_none() && !declaration => {
                if decl.version().ok()?.as_ref() != "1.0"
                    || decl
                        .encoding()
                        .transpose()
                        .ok()?
                        .is_some_and(|encoding| !encoding.as_ref().eq_ignore_ascii_case("UTF-8"))
                {
                    return None;
                }
                declaration = true;
            }
            Event::Comment(_) | Event::PI(_) => {}
            Event::Eof if depth == 0 => return document,
            _ => return None,
        }
    }
}
fn collect_entries(
    result: &mut SitemapResult,
    source_by_loc: &mut Map<String, Value>,
    source: &str,
    xml_bytes: usize,
    count: usize,
    entries: Vec<Value>,
) {
    result
        .documents
        .push(json!({"url":source,"urlCount":count,"bytes":xml_bytes,"isIndex":false}));
    for entry in entries {
        let loc = entry["loc"].as_str().unwrap_or("");
        let sources = source_by_loc
            .entry(loc.to_owned())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap();
        if !sources.iter().any(|v| v == source) {
            sources.push(json!(source))
        }
        result.entry_sources.push(source.to_owned());
        result.entries.push(entry);
    }
}

fn parse_document(
    xml: &str,
    scoped: bool,
    root: bool,
    deadline: Option<Instant>,
) -> Option<SitemapDocument> {
    let document = if scoped {
        parse_discovery_xml(xml, deadline)?
    } else if root && is_sitemap_index(xml) {
        let children = parse_sitemap_index(xml);
        SitemapDocument {
            is_index: true,
            count: children.len(),
            children,
            ..Default::default()
        }
    } else if URLSET.is_match(xml) {
        let entries = parse_sitemap_entries(xml);
        SitemapDocument {
            count: entries.len(),
            entries,
            ..Default::default()
        }
    } else {
        return None;
    };
    (root || !document.is_index).then_some(document)
}

fn report_location_issues(result: &mut SitemapResult, source: &str, document: &SitemapDocument) {
    let count = document.invalid_locations;
    if count > 0 {
        result
            .gaps
            .push(json!({"kind":"invalid-location","url":source,"count":count}));
    }
    if document.is_index && document.count - count > document.children.len() {
        let unread = document.count - count - document.children.len();
        result.skipped_sitemaps += unread;
        result
            .gaps
            .push(json!({"kind":"unread","url":source,"count":unread}));
    }
    if !document.is_index && document.count - count > document.entries.len() {
        result
            .gaps
            .push(json!({"kind":"truncated","limit":MAX_URLS}));
    }
}
pub fn fetch_sitemap(
    fetcher: &Fetcher,
    site_url: &str,
    robots: Option<&str>,
) -> Result<SitemapResult> {
    fetch_inventory(site_url, robots, false, None, |url, gaps| {
        fetch_document(fetcher, url, gaps)
    })
}

/// Collect the sitemap once for both the crawl frontier and its rule evidence.
/// The caller checks scope and robots policy before every document request.
pub(crate) fn fetch_sitemap_for_crawl(
    fetcher: &Fetcher,
    site_url: &str,
    robots: Option<&str>,
    deadline: Option<Instant>,
    mut allowed_document: impl FnMut(&Url) -> Result<bool>,
) -> Result<SitemapResult> {
    let mut attempted = 0;
    let mut result = fetch_inventory(site_url, robots, true, deadline, |url, gaps| {
        crawl_document(
            fetcher,
            url,
            gaps,
            deadline,
            &mut attempted,
            &mut allowed_document,
        )
    })?;
    result.documents_attempted = Some(attempted);
    Ok(result)
}

fn document_key(url: &str, scoped: bool) -> Cow<'_, str> {
    if scoped {
        if let Ok(mut parsed) = validate_url(url) {
            parsed.set_fragment(None);
            return Cow::Owned(parsed.into());
        }
    }
    Cow::Borrowed(url)
}

fn count_unread_documents<'a>(
    urls: impl Iterator<Item = &'a str>,
    seen: &HashSet<String>,
    pending_roots: &HashSet<Cow<'_, str>>,
) -> usize {
    urls.map(|url| document_key(url, true))
        .filter(|url| !seen.contains(url.as_ref()) && !pending_roots.contains(url.as_ref()))
        .collect::<HashSet<_>>()
        .len()
}

fn document_gap(url: &str, deadline: Option<Instant>) -> Value {
    let kind = if deadline.is_some_and(|end| Instant::now() >= end) {
        "deadline"
    } else {
        "invalid"
    };
    json!({"kind":kind,"url":url})
}

fn fetch_inventory(
    site_url: &str,
    robots: Option<&str>,
    scoped: bool,
    deadline: Option<Instant>,
    mut fetch_document: impl FnMut(&str, &mut Vec<Value>) -> Result<Option<String>>,
) -> Result<SitemapResult> {
    let Ok(base) = Url::parse(site_url) else {
        return Ok(Default::default());
    };
    let declarations = robots
        .map(|body| {
            if scoped {
                body.lines()
                    .filter_map(|line| {
                        let (key, value) = line.split('#').next()?.split_once(':')?;
                        let value = value.trim();
                        (key.trim().eq_ignore_ascii_case("Sitemap") && !value.is_empty())
                            .then(|| value.to_owned())
                    })
                    .collect()
            } else {
                parse_sitemap_declarations(body)
            }
        })
        .unwrap_or_default();
    let starts = if declarations.is_empty() {
        vec![base.join("/sitemap.xml")?.to_string()]
    } else {
        declarations
    };
    let mut pending_roots = HashSet::new();
    if scoped {
        pending_roots.extend(starts.iter().map(|url| document_key(url, true)));
    }
    let mut result = SitemapResult::default();
    let mut source_by_loc = Map::new();
    let mut seen = HashSet::new();
    let mut budget = MAX_CHILD_SITEMAPS;
    let mut roots = 0;
    for (index, start) in starts.iter().enumerate() {
        let key = document_key(start, scoped);
        pending_roots.remove(key.as_ref());
        if seen.contains(key.as_ref()) {
            continue;
        }
        if scoped && (roots >= MAX_ROOT_SITEMAPS || result.entries.len() >= MAX_URLS) {
            let count = count_unread_documents(
                starts[index..].iter().map(String::as_str),
                &seen,
                &HashSet::new(),
            );
            result.skipped_sitemaps += count;
            result
                .gaps
                .push(json!({"kind":"unread","url":start,"count":count}));
            break;
        }
        if result.entries.len() >= MAX_URLS {
            for unread in &starts[index..] {
                if !seen.contains(unread) {
                    result.gaps.push(json!({"kind":"unread","url":unread}));
                }
            }
            break;
        }
        roots += 1;
        seen.insert(key.into_owned());
        let Some(xml) = fetch_document(start, &mut result.gaps)? else {
            continue;
        };
        result.sources.push(start.clone());
        let xml_bytes = xml.len();
        let parsed = parse_document(&xml, scoped, true, deadline);
        if result.content.is_none() && (!scoped || parsed.is_some()) {
            result.content = Some(xml);
        }
        let Some(document) = parsed else {
            result.gaps.push(document_gap(start, deadline));
            continue;
        };
        if scoped {
            report_location_issues(&mut result, start, &document);
        }
        if document.is_index {
            result.is_index = true;
            result.documents.push(json!({
                "url":start,"urlCount":0,"sitemapCount":document.count,"bytes":xml_bytes,"isIndex":true
            }));
            let mut children = document.children.into_iter();
            while let Some(child) = children.next() {
                let key = document_key(&child, scoped);
                if seen.contains(key.as_ref()) {
                    continue;
                }
                if budget == 0 || result.entries.len() >= MAX_URLS {
                    if scoped {
                        let count = count_unread_documents(
                            std::iter::once(child.as_str())
                                .chain(children.as_slice().iter().map(String::as_str)),
                            &seen,
                            &pending_roots,
                        );
                        if count > 0 {
                            result.skipped_sitemaps += count;
                            result
                                .gaps
                                .push(json!({"kind":"unread","url":start,"count":count}));
                        }
                        break;
                    }
                    result.skipped_sitemaps += 1;
                    result.gaps.push(json!({"kind":"unread","url":child}));
                    continue;
                }
                seen.insert(key.into_owned());
                budget -= 1;
                let Some(child_xml) = fetch_document(&child, &mut result.gaps)? else {
                    continue;
                };
                result.sources.push(child.clone());
                let Some(document) = parse_document(&child_xml, scoped, false, deadline) else {
                    result.gaps.push(document_gap(&child, deadline));
                    continue;
                };
                if scoped {
                    report_location_issues(&mut result, &child, &document);
                }
                collect_entries(
                    &mut result,
                    &mut source_by_loc,
                    &child,
                    child_xml.len(),
                    document.count,
                    document.entries,
                );
            }
        } else {
            collect_entries(
                &mut result,
                &mut source_by_loc,
                start,
                xml_bytes,
                document.count,
                document.entries,
            );
        }
    }
    if result.entries.len() > MAX_URLS {
        result
            .gaps
            .push(json!({"kind":"truncated","limit":MAX_URLS}));
        result.entries.truncate(MAX_URLS);
        result.entry_sources.truncate(MAX_URLS);
    }
    let mut sources = Map::new();
    for entry in &result.entries {
        let loc = entry["loc"].as_str().unwrap_or("");
        sources.insert(
            loc.into(),
            source_by_loc.get(loc).cloned().unwrap_or_else(|| json!([])),
        );
    }
    result.urls = result
        .entries
        .iter()
        .filter_map(|entry| entry["loc"].as_str().map(str::to_owned))
        .collect();
    if !result.sources.is_empty() {
        result.url_sources = Some(sources)
    }
    result.complete = result.gaps.is_empty() && !result.sources.is_empty();
    Ok(result)
}
pub fn describe_sitemap_gaps(gaps: &[Value]) -> String {
    let mut parts = vec![];
    for (kind, suffix) in [
        ("fetch-failed", "could not be fetched"),
        ("too-large", "exceeded the 50 MiB uncompressed byte limit"),
        ("invalid", "could not be parsed"),
        ("unread", "were not read (limit reached)"),
        ("policy-blocked", "were skipped by crawl policy"),
        (
            "deadline",
            "were skipped or interrupted at the crawl deadline",
        ),
        ("redirect-limit", "encountered a redirect loop or limit"),
    ] {
        let count = gaps
            .iter()
            .filter(|gap| gap["kind"] == kind)
            .map(|gap| gap["count"].as_u64().unwrap_or(1))
            .sum::<u64>();
        if count > 0 {
            parts.push(format!(
                "{count} sitemap{} {suffix}",
                if count == 1 { "" } else { "s" }
            ));
        }
    }
    let invalid_locations = gaps
        .iter()
        .filter(|gap| gap["kind"] == "invalid-location")
        .filter_map(|gap| gap["count"].as_u64())
        .sum::<u64>();
    if invalid_locations > 0 {
        parts.push(format!(
            "{invalid_locations} invalid sitemap URL(s) were skipped"
        ));
    }
    if gaps.iter().any(|gap| gap["kind"] == "truncated") {
        parts.push("URLs past 50,000 were dropped".into());
    }
    parts.join(", ")
}
/// Immutable per-run sitemap data, prepared once and shared by page contexts.
pub struct SharedSitemapInventory {
    content: Option<std::sync::Arc<str>>,
    urls: std::sync::Arc<Vec<String>>,
    entries: std::sync::Arc<Vec<Value>>,
    documents: std::sync::Arc<Vec<Value>>,
    metadata: std::sync::Arc<Value>,
}
pub fn share_inventory(mut inventory: SitemapResult) -> SharedSitemapInventory {
    let metadata = std::sync::Arc::new(serde_json::to_value(&inventory).unwrap_or(Value::Null));
    for (index, entry) in inventory.entries.iter_mut().enumerate() {
        if let Some(source) = inventory.entry_sources.get(index) {
            entry["source"] = json!(source);
        } else if let Some(source) = inventory
            .url_sources
            .as_ref()
            .and_then(|sources| sources.get(entry["loc"].as_str().unwrap_or("")))
            .and_then(Value::as_array)
            .and_then(|sources| sources.first())
        {
            entry["source"] = source.clone();
        }
    }
    SharedSitemapInventory {
        content: inventory.content.map(std::sync::Arc::from),
        urls: std::sync::Arc::new(inventory.urls),
        entries: std::sync::Arc::new(inventory.entries),
        documents: std::sync::Arc::new(inventory.documents),
        metadata,
    }
}
pub fn apply_inventory(context: &mut crate::context::Context, inventory: &SharedSitemapInventory) {
    context.sitemap_content = inventory.content.clone();
    context.sitemap_urls = std::sync::Arc::clone(&inventory.urls);
    context.sitemap_entries = std::sync::Arc::clone(&inventory.entries);
    context.sitemap_documents = std::sync::Arc::clone(&inventory.documents);
    context.sitemap_inventory = Some(std::sync::Arc::clone(&inventory.metadata));
}

#[cfg(test)]
mod shared_inventory_tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn attachment_shares_all_large_fields_and_augments_sources_once() {
        let source = "https://example.com/sitemap.xml";
        let raw = SitemapResult {
            content: Some("x".repeat(65536)),
            urls: vec!["https://example.com/".into()],
            entries: vec![json!({"loc":"https://example.com/","lastmod":"2026-01-01"})],
            documents: vec![json!({"url":source,"content":"document"})],
            entry_sources: vec![source.into()],
            complete: true,
            ..SitemapResult::default()
        };
        let expected_metadata = serde_json::to_value(&raw).unwrap();
        let shared = share_inventory(raw);
        let mut pages = (0..3)
            .map(|index| {
                crate::context::Context::from_html(
                    &format!("https://example.com/{index}"),
                    "<title>Page</title>",
                )
            })
            .collect::<Vec<_>>();
        for page in &mut pages {
            apply_inventory(page, &shared);
        }
        for page in &pages {
            assert!(Arc::ptr_eq(
                pages[0].sitemap_content.as_ref().unwrap(),
                page.sitemap_content.as_ref().unwrap()
            ));
            assert!(Arc::ptr_eq(&pages[0].sitemap_urls, &page.sitemap_urls));
            assert!(Arc::ptr_eq(
                &pages[0].sitemap_entries,
                &page.sitemap_entries
            ));
            assert!(Arc::ptr_eq(
                &pages[0].sitemap_documents,
                &page.sitemap_documents
            ));
            assert!(Arc::ptr_eq(
                pages[0].sitemap_inventory.as_ref().unwrap(),
                page.sitemap_inventory.as_ref().unwrap()
            ));
            assert_eq!(page.sitemap_entries[0]["source"], source);
            assert_eq!(page.sitemap_inventory.as_deref(), Some(&expected_metadata));
        }
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    #[test]
    fn reads_prefixed_sitemaps_and_only_direct_locations() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
            <s:urlset xmlns:s="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:img="urn:images">
                <!-- <s:url><s:loc>https://example.test/comment</s:loc></s:url> -->
                <s:url>
                    <s:loc>https://example.test/page?a=1&amp;b=&#x32;</s:loc>
                    <s:lastmod>2026-12-01</s:lastmod>
                    <s:priority>0.5</s:priority>
                    <img:loc>https://example.test/image</img:loc>
                    <img:image><s:loc>https://example.test/nested</s:loc></img:image>
                </s:url>
                <s:url><s:loc><![CDATA[https://example.test/cdata?a=1&b=2]]></s:loc></s:url>
                <img:url><s:loc>https://example.test/extension</s:loc></img:url>
            </s:urlset>"#;
        let document = parse_discovery_xml(xml, None).unwrap();
        assert_eq!(document.count, 2);
        assert_eq!(document.invalid_locations, 0);
        assert_eq!(
            document.entries,
            [
                json!({"loc":"https://example.test/page?a=1&b=2","lastmod":"2026-12-01","priority":0.5}),
                json!({"loc":"https://example.test/cdata?a=1&b=2"}),
            ],
        );
    }

    #[test]
    fn malformed_or_unsupported_xml_cannot_contribute_candidates() {
        for xml in [
            "<html><urlset><url><loc>https://example.test/a</loc></url></urlset></html>",
            "<urlset><url><loc>https://example.test/a</loc></broken></urlset>",
            "<urlset><url><loc>https://example.test/a</loc></url>",
            "<urlset><url><loc>https://example.test/a&undefined;</loc></url></urlset>",
            "<urlset><url><loc>https://example.test/a</loc><loc>https://example.test/b</loc></url></urlset>",
            "<urlset/><urlset/>",
            "<urlset/> trailing text",
            "<urlset xmlns='urn:not-sitemap'/>",
            "<!DOCTYPE urlset><urlset/>",
            "<?xml version='1.0' encoding='UTF-16'?><urlset/>",
        ] {
            assert!(parse_discovery_xml(xml, None).is_none(), "{xml}");
        }
        assert!(parse_discovery_xml("<urlset/>", None).is_some());
        assert!(parse_document("<sitemapindex/>", true, false, None).is_none());
    }

    #[test]
    fn invalid_locations_do_not_discard_valid_locations() {
        let invalid = [
            String::from("/relative"),
            String::from("file:///non-http"),
            String::from("https://user:password@example.test/private"),
            format!("https://example.test/{}", "a".repeat(2048)),
        ];
        let xml = format!(
            "<urlset>{}<url><loc>https://example.test/ok</loc></url></urlset>",
            invalid
                .iter()
                .map(|loc| format!("<url><loc>{loc}</loc></url>"))
                .collect::<String>()
        );
        let document = parse_discovery_xml(&xml, None).unwrap();
        assert_eq!(document.count, 5);
        assert_eq!(document.invalid_locations, 4);
        assert_eq!(document.entries, [json!({"loc":"https://example.test/ok"})]);
    }

    #[test]
    fn documents_and_redirects_check_policy_and_deadline_before_transport() {
        use std::{io::Write, net::TcpListener};
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Url::parse(&format!("http://{}/", server.local_addr().unwrap())).unwrap();
        let root = site.join("/sitemap.xml").unwrap();
        let blocked = site.join("/disallowed.xml").unwrap();
        let worker = std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&mut client);
            let mut first_line = String::new();
            std::io::BufRead::read_line(&mut reader, &mut first_line).unwrap();
            assert!(first_line.starts_with("GET /sitemap.xml HTTP/1.1"));
            loop {
                let mut header = String::new();
                std::io::BufRead::read_line(&mut reader, &mut header).unwrap();
                if header == "\r\n" || header.is_empty() {
                    break;
                }
            }
            client
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: /disallowed.xml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let fetcher = Fetcher::new(&site, 1000);
        let mut checked = Vec::new();
        let result = fetch_sitemap_for_crawl(&fetcher, site.as_str(), None, None, |url| {
            checked.push(url.clone());
            Ok(*url != blocked)
        })
        .unwrap();
        assert_eq!(checked, [root.clone(), blocked]);
        assert_eq!(fetcher.request_count(), 1);
        worker.join().unwrap();
        assert_eq!(result.documents_attempted, Some(1));
        assert_eq!(result.gaps, [json!({"kind":"policy-blocked","url":root})]);
        assert!(!result.complete);

        let expired =
            fetch_sitemap_for_crawl(&fetcher, site.as_str(), None, Some(Instant::now()), |_| {
                panic!("expired sitemap discovery must never check request policy")
            })
            .unwrap();
        assert_eq!(fetcher.request_count(), 1);
        assert_eq!(expired.documents_attempted, Some(0));
        assert_eq!(expired.gaps, [json!({"kind":"deadline","url":root})]);
    }

    #[test]
    fn bounds_unique_roots_and_children_without_hiding_a_declared_root() {
        let base = "https://example.test";
        let robots = format!(
            "sitemap: {base}/index.xml # known declaration\nsitemap: {base}/child-10.xml\n{}",
            (0..20)
                .map(|index| format!("Sitemap: {base}/root-{index}.xml\n"))
                .collect::<String>()
        );
        let mut fetched = Vec::new();
        let result = fetch_inventory(base, Some(&robots), true, None, |url, _| {
            fetched.push(url.to_owned());
            Ok(Some(if url.ends_with("/index.xml") {
                format!(
                    "<sitemapindex>{}</sitemapindex>",
                    (0..12)
                        .map(|index| format!(
                            "<sitemap><loc>{base}/child-{index}.xml</loc></sitemap>"
                        ))
                        .collect::<String>(),
                )
            } else {
                "<urlset/>".to_owned()
            }))
        })
        .unwrap();
        assert_eq!(fetched.len(), MAX_CHILD_SITEMAPS + MAX_ROOT_SITEMAPS);
        assert!(fetched.contains(&format!("{base}/child-10.xml")));
        assert!(!fetched.contains(&format!("{base}/child-11.xml")));
        assert!(!fetched.contains(&format!("{base}/root-8.xml")));
        assert_eq!(result.documents.len(), fetched.len());
        assert_eq!(result.skipped_sitemaps, 13);
        assert!(result.gaps.iter().all(|gap| gap["kind"] == "unread"));
        assert!(!result.complete);
    }
}
