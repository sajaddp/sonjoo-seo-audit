//! Bounded sitemap retrieval and shared validation evidence.
pub(crate) mod export;
mod rows;
use crate::context::{BodyLimitExceeded, FetchedPage, Fetcher, RequestOptions, validate_url};
use crate::resource::{MemoryBudget, OwnedDocument, Reservation};
use anyhow::Result;
use quick_xml::{
    NsReader,
    escape::resolve_xml_entity,
    events::Event,
    name::{Namespace, ResolveResult},
};
use regex::Regex;
pub(crate) use rows::{LastInventory, Rows};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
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
    #[serde(skip)]
    #[doc(hidden)]
    pub rows: Option<std::sync::Arc<Rows>>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Value>,
}
impl SitemapResult {
    // During discovery we hold one XML string. JSON decoding and report
    // assembly have separate, larger peaks on either side of this phase.
    pub(crate) fn account_discovery(&mut self, retained: &mut OwnedDocument) -> Result<()> {
        let xml = self.content.take();
        retained.remeasure(self)?;
        retained.retain_bytes(xml.as_ref().map_or(0, String::capacity))?;
        self.content = xml;
        retained.trim();
        Ok(())
    }

    fn index_gap(
        &mut self,
        retained: &mut OwnedDocument,
        kind: &str,
        url: &str,
        parent: &str,
    ) -> Result<()> {
        #[derive(Serialize)]
        struct Gap<'a> {
            kind: &'a str,
            url: &'a str,
            parent: &'a str,
        }
        let gap = Gap { kind, url, parent };
        // One child may occur thousands of times with the same long parent.
        if !self.gaps.is_empty() {
            std::io::Write::write_all(retained, b",")?;
        }
        serde_json::to_writer(retained, &gap)?;
        self.gaps.push(serde_json::to_value(gap)?);
        Ok(())
    }

    pub(crate) fn materialize(
        &mut self,
        retained: &mut crate::resource::OwnedDocument,
    ) -> Result<()> {
        let Some(rows) = self.rows.take() else {
            return Ok(());
        };
        let mut sources = Map::new();
        for i in 0..rows.len {
            let (entry, source) = rows.item(i)?;
            let loc = rows.url(i)?;
            serde_json::to_writer(&mut *retained, &(&entry, &loc, &source))?;
            if let Some(source) = source {
                let values = sources
                    .entry(loc.clone())
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                    .unwrap();
                if !values.iter().any(|v| v == &source) {
                    values.push(json!(source));
                }
                self.entry_sources.push(source);
            }
            self.urls.push(loc);
            self.entries.push(entry);
        }
        if !self.sources.is_empty() {
            self.url_sources = Some(sources);
        }
        Ok(())
    }
}

static INDEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<sitemapindex[\s>]").unwrap());
static URL_BLOCKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<url[\s>].*?</url>").unwrap());
static CHILD_BLOCKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<sitemap[\s>].*?</sitemap>").unwrap());
static LOC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<loc[^>]*>\s*(.*?)\s*</loc>").unwrap());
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
pub fn sitemap_entries(xml: &str) -> impl Iterator<Item = Value> + '_ {
    let mut entries = URL_BLOCKS
        .find_iter(xml)
        .filter_map(|block| {
            let loc = tag_text(block.as_str(), "loc").filter(|v| !v.is_empty())?;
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
            Some(entry)
        })
        .peekable();
    let fallback = entries
        .peek()
        .is_none()
        .then(|| LOC.captures_iter(xml))
        .into_iter()
        .flatten()
        .map(|capture| json!({"loc":decode_xml(capture[1].trim())}));
    entries.chain(fallback)
}
pub fn parse_sitemap_entries(xml: &str) -> Vec<Value> {
    sitemap_entries(xml).collect()
}
pub fn sitemap_children(xml: &str) -> impl Iterator<Item = String> + '_ {
    CHILD_BLOCKS
        .find_iter(xml)
        .filter_map(|block| tag_text(block.as_str(), "loc").filter(|s| !s.is_empty()))
}
pub fn parse_sitemap_index(xml: &str) -> Vec<String> {
    sitemap_children(xml).collect()
}
pub fn parse_sitemap_declarations(robots: &str) -> Vec<String> {
    sitemap_declarations(robots).collect()
}
pub fn sitemap_declarations(robots: &str) -> impl Iterator<Item = String> + '_ {
    crate::crawler::robots_lines(robots.trim_start_matches('\u{feff}')).filter_map(|line| {
        let (key, value) = line.split('#').next()?.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case("Sitemap")
            .then(|| value.trim().to_owned())
    })
}

fn absolute_sitemap_url(raw: &str) -> Option<Url> {
    let (scheme, rest) = raw.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || rest.starts_with('/')
        || raw.contains('\\')
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    validate_url(raw).ok()
}

pub(crate) fn sitemap_location(raw: &str) -> Option<Url> {
    absolute_sitemap_url(raw).filter(|url| url.fragment().is_none())
}

fn decode_document(
    fetcher: &Fetcher,
    url: &str,
    response: Result<FetchedPage>,
    buffers: &mut Reservation,
    gaps: &mut Vec<Value>,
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
            gaps.push(json!({"kind":"fetch-failed","url":url,"error":error.to_string()}));
            return Ok(None);
        }
    };
    if page.status == 206 {
        gaps.push(json!({"kind":"partial-response","url":url,"status":page.status}));
        return Ok(None);
    }
    if !(200..300).contains(&page.status) {
        gaps.push(json!({"kind":"fetch-failed","url":url,"status":page.status}));
        return Ok(None);
    }
    let bytes = if page.bytes.len() > 2 && page.bytes.starts_with(&[0x1f, 0x8b]) {
        // read_to_end grows geometrically and reads one extra byte to detect overflow.
        buffers.grow("gzip sitemap", (MAX_SITEMAP_BYTES + 1).next_power_of_two())?;
        let mut bytes = vec![];
        let decoded = flate2::read::MultiGzDecoder::new(page.bytes.as_slice())
            .take(MAX_SITEMAP_BYTES as u64 + 1)
            .read_to_end(&mut bytes);
        if bytes.len() > MAX_SITEMAP_BYTES {
            gaps.push(json!({"kind":"too-large","url":url,"bytesAtLeast":bytes.len()}));
            return Ok(None);
        }
        if decoded.is_err() {
            gaps.push(json!({"kind":"invalid","url":url,"reason":"Invalid gzip stream"}));
            return Ok(None);
        }
        bytes
    } else {
        page.bytes
    };
    Ok(match String::from_utf8(bytes) {
        Ok(xml) => Some(xml),
        Err(_) => {
            gaps.push(json!({"kind":"invalid","url":url,"reason":"Expected UTF-8"}));
            None
        }
    })
}

#[derive(Default)]
struct SitemapRequests {
    attempted: usize,
    requested: HashMap<Url, Option<Url>>,
    memoize: bool,
}

enum SitemapFetch {
    Document(String, Url, Reservation),
    PreviouslyRequested(Url),
    Unavailable,
}

fn crawl_document(
    fetcher: &Fetcher,
    url: &str,
    gaps: &mut Vec<Value>,
    deadline: Option<Instant>,
    requests: &mut SitemapRequests,
    budget: &MemoryBudget,
    allowed_document: &mut impl FnMut(&Url) -> Result<bool>,
) -> Result<SitemapFetch> {
    let Ok(mut current) = validate_url(url) else {
        gaps.push(json!({"kind":"invalid","url":url}));
        return Ok(SitemapFetch::Unavailable);
    };
    let mut request_deadline = None;
    let mut seen = HashSet::new();
    for redirects in 0..=MAX_SITEMAP_REDIRECTS {
        anyhow::ensure!(!fetcher.cancelled(), "aborted: Audit cancelled");
        current.set_fragment(None);
        if !seen.insert(current.clone()) {
            break;
        }
        if let Some(known_terminal) = requests.requested.get(&current) {
            let Some(terminal) = known_terminal.clone() else {
                return Ok(SitemapFetch::Unavailable);
            };
            for hop in seen {
                requests.requested.insert(hop, Some(terminal.clone()));
            }
            return Ok(SitemapFetch::PreviouslyRequested(terminal));
        }
        if deadline.is_some_and(|end| Instant::now() >= end) {
            gaps.push(json!({"kind":"deadline","url":url}));
            return Ok(SitemapFetch::Unavailable);
        }
        let allowed = allowed_document(&current)?;
        if deadline.is_some_and(|end| Instant::now() >= end) {
            gaps.push(json!({"kind":"deadline","url":url}));
            return Ok(SitemapFetch::Unavailable);
        }
        if !allowed {
            gaps.push(json!({"kind":"policy-blocked","url":url}));
            return Ok(SitemapFetch::Unavailable);
        }
        if redirects == 0 {
            requests.attempted += 1;
        }
        requests.requested.insert(current.clone(), None);
        let end = *request_deadline
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(SITEMAP_TIMEOUT_MS));
        let mut buffers = budget.acquire("sitemap transport", MAX_SITEMAP_BYTES)?;
        let response = fetcher.request(
            current.as_str(),
            RequestOptions {
                timeout_ms: Some(SITEMAP_TIMEOUT_MS),
                max_bytes: MAX_SITEMAP_BYTES,
                bytes_only: true,
                follow_redirects: false,
                retry_rate_limits: false,
                memoize: requests.memoize,
                scheduled: !requests.memoize,
                abandon_deadline: Some(deadline.map_or(end, |crawl_end| crawl_end.min(end))),
                ..Default::default()
            },
        );
        anyhow::ensure!(!fetcher.cancelled(), "aborted: Audit cancelled");
        if deadline.is_some_and(|end| Instant::now() >= end) {
            gaps.push(json!({"kind":"deadline","url":url}));
            return Ok(SitemapFetch::Unavailable);
        }
        let next = response
            .as_ref()
            .ok()
            .filter(|page| matches!(page.status, 301 | 302 | 303 | 307 | 308))
            .and_then(|page| page.header("location"))
            .and_then(|location| current.join(location).ok())
            .and_then(|target| validate_url(target.as_str()).ok());
        let Some(next) = next else {
            let Some(xml) =
                decode_document(fetcher, current.as_str(), response, &mut buffers, gaps)?
            else {
                return Ok(SitemapFetch::Unavailable);
            };
            // A later reference may reach an intermediate redirect hop rather
            // than the document URL. Reuse the observed terminal identity.
            for hop in seen {
                requests.requested.insert(hop, Some(current.clone()));
            }
            return Ok(SitemapFetch::Document(xml, current, buffers));
        };
        current = next;
    }
    gaps.push(json!({"kind":"redirect-limit","url":url}));
    Ok(SitemapFetch::Unavailable)
}

#[derive(Default)]
struct SitemapDocument {
    is_index: bool,
    rows: Option<Rows>,
    count: usize,
    invalid_locations: usize,
    invalid_lastmod: usize,
    invalid_elements: usize,
    namespaced: bool,
}

fn append_field(field: Option<usize>, values: &mut [Option<String>; 4], text: &str) {
    if let Some(slot) = field
        && let Some(value) = values[slot].as_mut()
    {
        let limit = if slot == 0 { 2047 } else { 256 };
        if text.len() <= limit - value.len() {
            value.push_str(text);
        } else {
            values[slot] = None;
        }
    }
}

impl SitemapDocument {
    fn add_location(&mut self, values: &[Option<String>; 4], field_seen: &[bool; 4]) -> Result<()> {
        self.count += 1;
        let Some(loc) = values[0].as_deref().map(str::trim).filter(|loc| {
            if self.is_index {
                sitemap_location(loc).is_some()
            } else {
                absolute_sitemap_url(loc).is_some()
            }
        }) else {
            self.invalid_locations += 1;
            return Ok(());
        };
        let rows = self.rows.as_mut().expect("initialized document");
        if self.is_index {
            if field_seen[1]
                && values[1]
                    .as_deref()
                    .and_then(|value| parse_lastmod(value.trim()))
                    .is_none()
            {
                self.invalid_lastmod += 1;
            }
            if rows.len < MAX_URLS {
                rows.append(loc, &Value::Null, None)?;
            }
        } else if rows.len < MAX_URLS {
            let mut entry = json!({"loc":loc});
            if field_seen[1] {
                entry["lastmod"] = json!(values[1].as_deref().map(str::trim).unwrap_or(""));
            }
            if let Some(text) = values[2]
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                entry["changefreq"] = json!(text);
            }
            if let Some(priority) = values[3].as_deref().map(str::trim).and_then(priority_field) {
                entry["priority"] = priority;
            }
            rows.append(loc, &entry, None)?;
        }
        Ok(())
    }
}

fn valid_xml_text(text: &str) -> bool {
    !text
        .bytes()
        .any(|byte| matches!(byte, 0..=8 | 11 | 12 | 14..=31))
        && !text.contains(['\u{fffe}', '\u{ffff}'])
}

pub(crate) fn parse_lastmod(text: &str) -> Option<jiff::Timestamp> {
    if text.len() == 10 {
        let date = text.parse::<jiff::civil::Date>().ok()?;
        return jiff::tz::Offset::UTC.to_timestamp(date.at(0, 0, 0, 0)).ok();
    }
    crate::engine::parse_timestamp(text).or_else(|| {
        // The W3C Datetime profile also permits a timezone-bearing time without seconds.
        let (time, zone) = text.split_at_checked(16)?;
        if !zone.starts_with(['Z', '+', '-']) {
            return None;
        }
        crate::engine::parse_timestamp(&format!("{time}:00{zone}"))
    })
}

fn parse_discovery_xml(xml: &str, deadline: Option<Instant>) -> Result<Option<SitemapDocument>> {
    parse_xml(
        xml,
        deadline,
        Some(Rows::new()?),
        SitemapDocument::add_location,
    )
}

pub(crate) fn visit_local(
    xml: &str,
    mut visit: impl FnMut(bool, &str, Value) -> Result<()>,
) -> Result<bool> {
    let doc = parse_xml(xml, None, None, |doc, values, _| {
        doc.count += 1;
        anyhow::ensure!(doc.count <= MAX_URLS, "Sitemap exceeds 50,000 entries");
        let mut data = json!({});
        for (key, value) in ["lastmod", "changefreq", "priority"]
            .iter()
            .zip(&values[1..])
        {
            if let Some(value) = value {
                data[*key] = json!(value.trim());
            }
        }
        visit(
            doc.is_index,
            values[0].as_deref().unwrap_or("").trim(),
            data,
        )
    })?
    .ok_or_else(|| anyhow::anyhow!("Malformed sitemap XML"))?;
    anyhow::ensure!(doc.invalid_elements == 0, "Invalid sitemap structure");
    Ok(doc.is_index)
}

fn parse_xml(
    xml: &str,
    deadline: Option<Instant>,
    mut rows: Option<Rows>,
    mut add: impl FnMut(&mut SitemapDocument, &[Option<String>; 4], &[bool; 4]) -> Result<()>,
) -> Result<Option<SitemapDocument>> {
    let mut staging = Ok(());
    let parsed = (|| -> Option<SitemapDocument> {
        const SITEMAP_NS: Namespace<'_> = Namespace("http://www.sitemaps.org/schemas/sitemap/0.9");
        const FIELDS: [&str; 4] = ["loc", "lastmod", "changefreq", "priority"];
        let mut reader = NsReader::from_str(xml.trim_start_matches('\u{feff}'));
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
            let position = reader.buffer_position();
            let (namespace, event) = reader.read_resolved_event().ok()?;
            if matches!(namespace, ResolveResult::Unknown(_)) {
                return None;
            }
            let namespaced = namespace == ResolveResult::Bound(SITEMAP_NS);
            let unbound = namespace == ResolveResult::Unbound;
            let sitemap_tag = if namespaced_root { namespaced } else { unbound };
            match event {
                Event::Start(tag) => {
                    depth += 1;
                    let mut expanded_names = HashSet::new();
                    if depth > 64
                        || tag.attributes().any(|attribute| {
                            let Ok(attribute) = attribute else {
                                return true;
                            };
                            let (namespace, local) =
                                reader.resolver().resolve_attribute(attribute.key);
                            let namespace = match namespace {
                                ResolveResult::Bound(value) => Some(value),
                                ResolveResult::Unbound => None,
                                ResolveResult::Unknown(_) => return true,
                            };
                            !expanded_names.insert((namespace, local))
                                || !attribute
                                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                    .is_ok_and(|value| valid_xml_text(&value))
                        })
                    {
                        return None;
                    }
                    let name = tag.local_name();
                    if depth == 1 {
                        if document.is_some()
                            || (!namespaced && !unbound)
                            || !matches!(name.as_ref(), "urlset" | "sitemapindex")
                        {
                            return None;
                        }
                        namespaced_root = namespaced;
                        document = Some(SitemapDocument {
                            rows: rows.take(),
                            is_index: name.as_ref() == "sitemapindex",
                            namespaced,
                            ..Default::default()
                        });
                    } else if depth == 2 {
                        let is_index = document.as_ref()?.is_index;
                        let entry_name = if is_index { "sitemap" } else { "url" };
                        entry = sitemap_tag && name.as_ref() == entry_name;
                        if !entry && (sitemap_tag || name.as_ref() == entry_name) {
                            document.as_mut()?.invalid_elements += 1;
                        }
                        values = Default::default();
                        fields_seen = [false; 4];
                    } else if depth == 3 && entry {
                        let is_index = document.as_ref()?.is_index;
                        let known_field = FIELDS
                            .iter()
                            .position(|name_bytes| *name_bytes == name.as_ref());
                        field = known_field.filter(|slot| sitemap_tag && (!is_index || *slot < 2));
                        if field.is_none() && (sitemap_tag || known_field == Some(0)) {
                            document.as_mut()?.invalid_elements += 1;
                        }
                        if let Some(slot) = field {
                            if fields_seen[slot] {
                                if slot != 0 {
                                    return None;
                                }
                                values[slot] = None;
                            } else {
                                fields_seen[slot] = true;
                                values[slot] = Some(String::new());
                            }
                        }
                    } else if field.is_some() {
                        return None;
                    }
                }
                Event::End(_) => {
                    if depth == 3 {
                        field = None;
                    } else if depth == 2 && entry {
                        staging = add(document.as_mut()?, &values, &fields_seen);
                        if staging.is_err() {
                            return None;
                        }
                        entry = false;
                    }
                    depth = depth.checked_sub(1)?;
                }
                Event::Text(text) => {
                    let text = text.xml10_content();
                    if !valid_xml_text(&text) || (depth <= 2 && !text.trim().is_empty()) {
                        return None;
                    }
                    append_field(field, &mut values, &text);
                }
                Event::CData(text) if depth > 0 => {
                    let text = text.xml10_content();
                    if !valid_xml_text(&text) || (depth <= 2 && !text.trim().is_empty()) {
                        return None;
                    }
                    append_field(field, &mut values, &text);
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
                    if depth <= 2 && !text.trim().is_empty() {
                        return None;
                    }
                    append_field(field, &mut values, text);
                }
                Event::Decl(decl) if position == 0 && document.is_none() && !declaration => {
                    if decl.version().ok()?.as_ref() != "1.0"
                        || decl.encoding().transpose().ok()?.is_some_and(|encoding| {
                            !encoding.as_ref().eq_ignore_ascii_case("UTF-8")
                        })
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
    })();
    staging?;
    Ok(parsed)
}
fn collect_entries(
    result: &mut SitemapResult,
    items: &mut Rows,
    source: &str,
    xml_bytes: usize,
    count: usize,
    entries: Rows,
) -> Result<()> {
    result
        .documents
        .push(json!({"url":source,"urlCount":count,"bytes":xml_bytes,"isIndex":false}));
    let remaining = MAX_URLS - items.len;
    if entries.len > remaining && !result.gaps.iter().any(|gap| gap["kind"] == "truncated") {
        result
            .gaps
            .push(json!({"kind":"truncated","limit":MAX_URLS}));
    }
    for i in 0..entries.len.min(remaining) {
        let (entry, _) = entries.item(i)?;
        items.append(entry["loc"].as_str().unwrap_or(""), &entry, Some(source))?;
    }
    Ok(())
}
fn report_document_issues(result: &mut SitemapResult, url: &str, document: &SitemapDocument) {
    if !document.namespaced {
        result
            .issues
            .push(json!({"kind":"missing-namespace","url":url}));
    }
    if document.count == 0 {
        result.issues.push(json!({"kind":"empty","url":url}));
    }
    if document.invalid_locations > 0 {
        result
            .gaps
            .push(json!({"kind":"invalid-location","url":url,"count":document.invalid_locations}));
    }
    if document.invalid_elements > 0 {
        result
            .gaps
            .push(json!({"kind":"invalid-element","url":url,"count":document.invalid_elements}));
    }
    if document.invalid_lastmod > 0 {
        result
            .issues
            .push(json!({"kind":"invalid-lastmod","url":url,"count":document.invalid_lastmod}));
    }
    if document.count > MAX_URLS {
        result
            .issues
            .push(json!({"kind":"too-many-entries","url":url,"count":document.count}));
    }
    if document.is_index
        && document.count - document.invalid_locations > document.rows.as_ref().unwrap().len
    {
        let unread =
            document.count - document.invalid_locations - document.rows.as_ref().unwrap().len;
        result.skipped_sitemaps += unread;
        result
            .gaps
            .push(json!({"kind":"unread","url":url,"count":unread}));
    }
}

/// Visit validated occurrences, including repeated locations, without building a URL array.
pub fn visit_sitemap(
    fetcher: &Fetcher,
    site_url: &str,
    robots: Option<&str>,
    mut visit: impl FnMut(&str, Value, Option<&str>) -> Result<()>,
) -> Result<SitemapResult> {
    let mut retained = OwnedDocument::default();
    let mut metadata = fetch_indexed(fetcher, site_url, robots, &mut retained)?;
    if let Some(rows) = metadata.rows.take() {
        for i in 0..rows.len {
            let (entry, source) = rows.item(i)?;
            visit(&rows.url(i)?, entry, source.as_deref())?;
        }
    }
    Ok(metadata)
}

pub fn fetch_sitemap(
    fetcher: &Fetcher,
    site_url: &str,
    robots: Option<&str>,
) -> Result<SitemapResult> {
    let mut retained = OwnedDocument::default();
    let mut result = fetch_indexed(fetcher, site_url, robots, &mut retained)?;
    retained.remeasure(&result)?;
    result.materialize(&mut retained)?;
    Ok(result)
}

pub(crate) fn fetch_indexed(
    fetcher: &Fetcher,
    site_url: &str,
    robots: Option<&str>,
    retained: &mut OwnedDocument,
) -> Result<SitemapResult> {
    let budget = retained.budget().clone();
    let origin = validate_url(site_url)?.origin();
    let policy =
        robots.map(|body| crate::crawler::RobotsMatcher::new(body, crate::AUDIT_USER_AGENT));
    let mut requests = SitemapRequests {
        memoize: true,
        ..Default::default()
    };
    fetch_inventory(
        site_url,
        Roots::Automatic(robots),
        None,
        retained,
        |url, gaps| {
            crawl_document(
                fetcher,
                url,
                gaps,
                None,
                &mut requests,
                &budget,
                &mut |target| {
                    Ok(target.origin() == origin
                        && policy
                            .as_ref()
                            .is_none_or(|policy| policy.is_allowed(target.as_str())))
                },
            )
        },
    )
}

pub(crate) enum Roots<'a> {
    Automatic(Option<&'a str>),
    Explicit,
}

/// The caller checks scope, robots policy and crawl pacing before each document request.
pub(crate) fn fetch_sitemap_for_crawl(
    fetcher: &Fetcher,
    site_url: &str,
    roots: Roots<'_>,
    deadline: Option<Instant>,
    retained: &mut OwnedDocument,
    mut allowed_document: impl FnMut(&Url) -> Result<bool>,
) -> Result<SitemapResult> {
    let mut requests = SitemapRequests::default();
    let budget = retained.budget().clone();
    let mut result = fetch_inventory(site_url, roots, deadline, retained, |url, gaps| {
        crawl_document(
            fetcher,
            url,
            gaps,
            deadline,
            &mut requests,
            &budget,
            &mut allowed_document,
        )
    })?;
    result.documents_attempted = Some(requests.attempted);
    Ok(result)
}

fn document_key(url: &str) -> Cow<'_, str> {
    sitemap_location(url).map_or(Cow::Borrowed(url), |url| Cow::Owned(url.into()))
}

fn document_gap(url: &str, xml: &str, deadline: Option<Instant>) -> Value {
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return json!({"kind":"deadline","url":url});
    }
    // Text sitemap lists can be valid but this inventory parses XML sitemap documents.
    if sitemap_location(
        xml.lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim(),
    )
    .is_some()
    {
        return json!({"kind":"unsupported-format","url":url});
    }
    let xml = xml.trim_start_matches('\u{feff}').trim_start();
    let reason = if xml.starts_with('<') {
        "Expected well-formed sitemap XML with a urlset or sitemapindex root and the sitemap namespace"
    } else {
        "Content does not appear to be valid XML"
    };
    json!({"kind":"invalid","url":url,"reason":reason})
}

pub(crate) fn sitemap_absent(gap: &Value) -> bool {
    gap["kind"] == "fetch-failed" && matches!(gap["status"].as_u64(), Some(404 | 410))
}

fn fetch_inventory(
    site_url: &str,
    roots: Roots<'_>,
    deadline: Option<Instant>,
    retained: &mut OwnedDocument,
    mut fetch_document: impl FnMut(&str, &mut Vec<Value>) -> Result<SitemapFetch>,
) -> Result<SitemapResult> {
    let base = validate_url(site_url)?;
    let robots_url = base.join("/robots.txt")?;
    let (robots, fallback) = match roots {
        Roots::Explicit => (None, base.to_string()),
        Roots::Automatic(body) => (body, base.join("/sitemap.xml")?.to_string()),
    };
    let mut result = SitemapResult::default();
    let roots = crate::resource::temporary_database()?;
    roots.execute_batch(
        "PRAGMA cache_size=-512; CREATE TABLE roots(url TEXT UNIQUE, referenced INTEGER DEFAULT 0); BEGIN;",
    )?;
    let mut add_root = roots.prepare("INSERT OR IGNORE INTO roots(url) VALUES(?1)")?;
    let mut root_len = 0usize;
    let mut invalid_declarations = 0;
    let mut unresolved_declarations = 0;
    for declaration in robots.into_iter().flat_map(sitemap_declarations) {
        let url = sitemap_location(&declaration).or_else(|| {
            // Recover only relative paths on this origin. Authority and scheme
            // changes belong to the explicit, validated HTTP(S) URL case.
            let relative = !declaration.starts_with("//")
                && !declaration.starts_with(['?', '#'])
                && !declaration.contains('\\')
                && !declaration.is_empty()
                && !declaration
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control())
                && Url::parse(&declaration).is_err();
            let recovered = relative
                .then(|| robots_url.join(&declaration).ok())
                .flatten()
                .filter(|url| url.origin() == base.origin())
                .and_then(|url| sitemap_location(url.as_str()));
            let value = Url::parse(&declaration)
                .ok()
                .filter(|url| !url.username().is_empty() || url.password().is_some())
                .map_or_else(
                    || declaration.chars().take(256).collect(),
                    |_| "[credentials omitted]".to_owned(),
                );
            invalid_declarations += 1;
            unresolved_declarations += usize::from(recovered.is_none());
            if invalid_declarations <= MAX_ROOT_SITEMAPS {
                result.issues.push(
                    json!({"kind":"invalid-declaration","url":robots_url,"value":value,
                    "recoveredUrl":recovered.as_ref().map(Url::as_str)}),
                );
            }
            recovered
        });
        if let Some(url) = url {
            root_len += add_root.execute([url.as_str()])?;
        }
    }
    if invalid_declarations > MAX_ROOT_SITEMAPS {
        result
            .issues
            .push(json!({"kind":"invalid-declaration","url":robots_url,
            "count":invalid_declarations - MAX_ROOT_SITEMAPS}));
    }
    if root_len == 0 {
        root_len += add_root.execute([&fallback])?;
    }
    let mut seen = HashSet::new();
    let mut items = Rows::new()?;
    let mut child_budget = MAX_CHILD_SITEMAPS;
    let mut root_count = 0;
    let mut root_index = 0;
    let mut document_kinds = HashMap::new();
    let mut pending = roots.prepare("SELECT 1 FROM roots WHERE url=?1 AND rowid>?2")?;
    while root_index < root_len {
        let (ref start, referenced) = roots.query_row(
            "SELECT url,referenced FROM roots WHERE rowid=?1",
            [root_index + 1],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
        )?;
        if root_count == MAX_ROOT_SITEMAPS || items.len >= MAX_URLS {
            let count = root_len - root_index;
            if count > 0 {
                result.skipped_sitemaps += count;
                result
                    .gaps
                    .push(json!({"kind":"unread","url":start,"count":count}));
            }
            break;
        }
        root_count += 1;
        root_index += 1;
        seen.insert(start.clone());
        let SitemapFetch::Document(xml, destination, buffers) =
            fetch_document(start, &mut result.gaps)?
        else {
            if root_index == root_len
                && result.sources.is_empty()
                && !result.gaps.is_empty()
                && result.gaps.iter().all(sitemap_absent)
            {
                root_len += add_root.execute([&fallback])?;
            }
            continue;
        };
        result.sources.push(start.clone());
        let destination = destination.as_str();
        let xml_bytes = xml.len();
        let parsed = parse_discovery_xml(&xml, deadline)?;
        if parsed.is_none() {
            result.gaps.push(document_gap(start, &xml, deadline));
        }
        if result.content.is_none() && parsed.is_some() {
            retained.retain_bytes(xml.len())?;
            result.content = Some(xml.into_boxed_str().into_string());
        } else {
            drop(xml);
        }
        drop(buffers);
        let Some(document) = parsed else {
            continue;
        };
        report_document_issues(&mut result, start, &document);
        document_kinds.insert(start.clone(), document.is_index);
        if destination != start {
            document_kinds.insert(destination.to_owned(), document.is_index);
        }
        if !document.is_index {
            collect_entries(
                &mut result,
                &mut items,
                start,
                xml_bytes,
                document.count,
                document.rows.unwrap(),
            )?;
            continue;
        }
        if referenced {
            result.gaps.push(json!({"kind":"nested-index","url":start}));
        }
        result.is_index = true;
        result.documents.push(json!({
            "url":start,"urlCount":0,"sitemapCount":document.count,"bytes":xml_bytes,"isIndex":true
        }));
        let children = document.rows.unwrap();
        for i in 0..children.len {
            let child = children.url(i)?;
            let key = document_key(&child);
            if key.as_ref() == start || key.as_ref() == destination {
                if !result
                    .gaps
                    .iter()
                    .any(|gap| gap["kind"] == "circular-index" && gap["url"] == child)
                {
                    result.index_gap(retained, "circular-index", &child, start)?;
                }
                continue;
            }
            if pending.exists(rusqlite::params![key.as_ref(), root_index])? {
                roots.execute("UPDATE roots SET referenced=1 WHERE url=?1", [key.as_ref()])?;
                continue;
            }
            if seen.contains(key.as_ref()) {
                if document_kinds.get(key.as_ref()) == Some(&true) {
                    result.index_gap(retained, "nested-index", &child, start)?;
                }
                continue;
            }
            if child_budget == 0 || items.len >= MAX_URLS {
                for j in i..children.len {
                    let url = children.url(j)?;
                    let key = document_key(&url);
                    if !seen.contains(key.as_ref())
                        && !pending.exists(rusqlite::params![key.as_ref(), root_index])?
                    {
                        children.remember(&key, &url)?;
                    }
                }
                let mut count = 0;
                children.history(|_| {
                    count += 1;
                    Ok(())
                })?;
                if count > 0 {
                    result.skipped_sitemaps += count;
                    result
                        .gaps
                        .push(json!({"kind":"unread","url":start,"count":count}));
                }
                break;
            }
            seen.insert(key.into_owned());
            child_budget -= 1;
            let (xml, child_destination, _buffers) = match fetch_document(&child, &mut result.gaps)?
            {
                SitemapFetch::Document(xml, destination, buffers) => (xml, destination, buffers),
                SitemapFetch::PreviouslyRequested(target) => {
                    let target = target.as_str();
                    let kind = if target == start || target == destination {
                        Some("circular-index")
                    } else if document_kinds.get(target) == Some(&true) {
                        Some("nested-index")
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        result.gaps.push(
                            json!({"kind":kind,"url":child,"parent":start,"redirectTarget":target}),
                        );
                    }
                    continue;
                }
                SitemapFetch::Unavailable => continue,
            };
            result.sources.push(child.clone());
            let Some(document) = parse_discovery_xml(&xml, deadline)? else {
                result.gaps.push(document_gap(&child, &xml, deadline));
                continue;
            };
            report_document_issues(&mut result, &child, &document);
            document_kinds.insert(child.clone(), document.is_index);
            if child_destination.as_str() != child {
                document_kinds.insert(child_destination.to_string(), document.is_index);
            }
            if document.is_index {
                let mut circular = false;
                document.rows.as_ref().unwrap().visit(|url| {
                    let key = document_key(url);
                    circular |= [start.as_str(), destination, child_destination.as_str()]
                        .contains(&key.as_ref());
                    Ok(())
                })?;
                let kind = if circular {
                    "circular-index"
                } else {
                    "nested-index"
                };
                result.index_gap(retained, kind, &child, start)?;
                continue;
            }
            collect_entries(
                &mut result,
                &mut items,
                &child,
                xml.len(),
                document.count,
                document.rows.unwrap(),
            )?;
        }
    }
    if !result.gaps.iter().any(|gap| gap["kind"] == "truncated")
        && result
            .documents
            .iter()
            .any(|doc| doc["urlCount"].as_u64().unwrap_or(0) > MAX_URLS as u64)
    {
        result
            .gaps
            .push(json!({"kind":"truncated","limit":MAX_URLS}));
    }
    result.rows = Some(std::sync::Arc::new(items));
    if unresolved_declarations > 0 {
        result.gaps.push(json!({"kind":"unresolved-declaration","url":robots_url,"count":unresolved_declarations}));
    }
    result.complete = result.gaps.is_empty() && !result.documents.is_empty();
    result.account_discovery(retained)?;
    Ok(result)
}
pub(crate) fn note_robots_status(inventory: &mut SitemapResult, status: Option<u16>) {
    if !matches!(status, Some(200 | 404 | 410)) {
        inventory.complete = false;
        inventory
            .gaps
            .push(json!({"kind":"robots-unavailable","status":status}));
    }
}

pub fn describe_sitemap_gaps(gaps: &[Value]) -> String {
    let mut parts = vec![];
    for (kind, suffix) in [
        ("fetch-failed", "could not be fetched"),
        (
            "partial-response",
            "returned only a partial HTTP representation",
        ),
        ("too-large", "exceeded the 50 MiB uncompressed byte limit"),
        ("invalid", "could not be parsed"),
        (
            "unsupported-format",
            "are in a format this audit does not parse",
        ),
        (
            "unresolved-declaration",
            "could not be located from invalid robots.txt declarations",
        ),
        ("invalid-element", "contain unsupported sitemap structure"),
        ("nested-index", "refer to nested sitemap indexes"),
        ("circular-index", "contain circular sitemap references"),
        (
            "robots-unavailable",
            "could not be fully discovered because robots.txt was unavailable",
        ),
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
    rows: Option<std::sync::Arc<Rows>>,
    content: Option<std::sync::Arc<str>>,
    urls: std::sync::Arc<Vec<String>>,
    entries: std::sync::Arc<Vec<Value>>,
    documents: std::sync::Arc<Vec<Value>>,
    metadata: std::sync::Arc<Value>,
}
pub fn share_inventory(mut inventory: SitemapResult) -> SharedSitemapInventory {
    let content = if inventory.rows.is_some() {
        inventory.content.take()
    } else {
        None
    };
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
        rows: inventory.rows,
        content: content.or(inventory.content).map(std::sync::Arc::from),
        urls: std::sync::Arc::new(inventory.urls),
        entries: std::sync::Arc::new(inventory.entries),
        documents: std::sync::Arc::new(inventory.documents),
        metadata,
    }
}
pub fn apply_inventory(context: &mut crate::context::Context, inventory: &SharedSitemapInventory) {
    context.sitemap_rows = inventory.rows.clone();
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
    fn lastmod_accepts_w3c_precision_but_rejects_extended_temporal_syntax() {
        let midnight = parse_lastmod("2024-02-29").unwrap();
        assert_eq!(parse_lastmod("2024-02-29T01:30+01:30"), Some(midnight));
        assert_eq!(parse_lastmod("2024-02-28T19:00:00-05:00"), Some(midnight));
        for invalid in [
            "2023-02-29",
            "2024-02-29T12:00",
            "2024-02-29T12:00:00Z[UTC]",
            "2024-02-29T12:00:00+2400",
            "2024-02-29T12:00:00+24:00",
        ] {
            assert!(parse_lastmod(invalid).is_none(), "{invalid}");
        }
    }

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
        let document = parse_discovery_xml(xml, None).unwrap().unwrap();
        assert_eq!(document.count, 2);
        assert_eq!(document.invalid_locations, 0);
        assert_eq!(
            {
                let rows = document.rows.unwrap();
                (0..rows.len)
                    .map(|i| rows.item(i).unwrap().0)
                    .collect::<Vec<_>>()
            },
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
            "<urlset/><urlset/>",
            "<urlset/> trailing text",
            "<urlset attr='&undefined;'/>",
            "<urlset missing:annotation='x'/>",
            "<urlset xmlns:a='urn:sample' xmlns:b='urn:sample' a:annotation='x' b:annotation='y'/>",
            "<urlset>unstructured</urlset>",
            "<urlset><url>unstructured</url></urlset>",
            "<urlset xmlns='urn:not-sitemap'/>",
            "<!DOCTYPE urlset><urlset/>",
            "<?xml version='1.0' encoding='UTF-16'?><urlset/>",
        ] {
            assert!(parse_discovery_xml(xml, None).unwrap().is_none(), "{xml}");
        }
        assert!(parse_discovery_xml("<urlset/>", None).unwrap().is_some());
        assert!(
            parse_discovery_xml("<sitemapindex/>", None)
                .unwrap()
                .unwrap()
                .is_index
        );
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
            "<urlset>{}<url><loc>https://example.test/ok#section</loc></url></urlset>",
            invalid
                .iter()
                .map(|loc| format!("<url><loc>{loc}</loc></url>"))
                .collect::<String>()
        );
        let document = parse_discovery_xml(&xml, None).unwrap().unwrap();
        assert_eq!(document.count, 5);
        assert_eq!(document.invalid_locations, 4);
        assert_eq!(
            {
                let rows = document.rows.unwrap();
                (0..rows.len)
                    .map(|i| rows.item(i).unwrap().0)
                    .collect::<Vec<_>>()
            },
            [json!({"loc":"https://example.test/ok#section"})]
        );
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
        let result = fetch_sitemap_for_crawl(
            &fetcher,
            site.as_str(),
            Roots::Automatic(None),
            None,
            &mut OwnedDocument::default(),
            |url| {
                checked.push(url.clone());
                Ok(*url != blocked)
            },
        )
        .unwrap();
        assert_eq!(checked, [root.clone(), blocked]);
        assert_eq!(fetcher.request_count(), 1);
        worker.join().unwrap();
        assert_eq!(result.documents_attempted, Some(1));
        assert_eq!(result.gaps, [json!({"kind":"policy-blocked","url":root})]);
        assert!(!result.complete);

        let expired = fetch_sitemap_for_crawl(
            &fetcher,
            site.as_str(),
            Roots::Automatic(None),
            Some(Instant::now()),
            &mut OwnedDocument::default(),
            |_| panic!("expired sitemap discovery must never check request policy"),
        )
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
        let result = fetch_inventory(
            base,
            Roots::Automatic(Some(&robots)),
            None,
            &mut OwnedDocument::default(),
            |url, _| {
                fetched.push(url.to_owned());
                let xml = if url.ends_with("/index.xml") {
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
                };
                Ok(SitemapFetch::Document(
                    xml,
                    Url::parse(url).unwrap(),
                    MemoryBudget::reader().acquire("fixture", 1024)?,
                ))
            },
        )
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

pub(crate) fn directories(inventory: &SitemapResult) -> Result<Value> {
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE declared(folder TEXT,url TEXT,hits INTEGER,PRIMARY KEY(folder,url)) WITHOUT ROWID;")?;
    let mut skipped = 0;
    {
        let mut insert = db.prepare(
            "INSERT INTO declared VALUES(?,?,1) ON CONFLICT(folder,url) DO UPDATE SET hits=hits+1",
        )?;
        let mut add = |raw: &str| -> Result<()> {
            let Some(url) = sitemap_location(raw) else {
                skipped += 1;
                return Ok(());
            };
            let folder = url.join(".")?;
            insert.execute([folder.as_str(), url.as_str()])?;
            Ok(())
        };
        if let Some(rows) = &inventory.rows {
            rows.visit(add)?
        } else {
            for url in &inventory.urls {
                add(url)?;
            }
        }
    }
    let mut groups = Vec::new();
    let mut total = 0usize;
    let mut distinct = 0usize;
    let mut duplicates = 0usize;
    let mut query=db.prepare("SELECT folder,count(*),sum(hits)-count(*) FROM declared GROUP BY folder ORDER BY count(*) DESC,folder")?;
    // Retain a deterministic, bounded slice of the declaration inventory, even
    // when an index contains more URLs than the page crawl budget.
    let mut remaining = 256 * 1024;
    let mut members =
        db.prepare("SELECT url FROM declared WHERE folder=? ORDER BY url LIMIT 1000")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let folder: String = row.get(0)?;
        let count: usize = row.get(1)?;
        let extra: usize = row.get(2)?;
        distinct += count;
        duplicates += extra;
        total += 1;
        if groups.len() >= 100 {
            continue;
        }
        let kind = match Url::parse(&folder)?
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
        {
            Some("blog" | "articles" | "news") => "Article",
            Some("product" | "products") => "Product",
            Some("category" | "categories") => "Category",
            _ => "Unknown",
        };
        let mut urls = Vec::new();
        let mut entries = members.query([&folder])?;
        while let Some(entry) = entries.next()? {
            let url = entry.get_ref(0)?.as_str()?;
            if urls.len() >= 3 {
                if remaining < url.len() + 4 {
                    break;
                }
                remaining -= url.len() + 4;
            }
            urls.push(url.to_owned());
        }
        groups.push(json!({"folder":folder,"distinct":count,"duplicates":extra,"estimatedType":kind,"membersLimited":urls.len()<count,"members":urls}));
    }
    Ok(
        json!({"groups":groups,"total":total,"distinct":distinct,"duplicates":duplicates,"invalid":skipped}),
    )
}
#[test]
fn sitemap_directory_duplicates_are_host_scoped() {
    let result = directories(&SitemapResult {
        urls: [
            "https://a.test/",
            "https://a.test/fa/blog/a",
            "https://a.test/fa/blog/a",
            "https://b.test/fa/blog/a",
        ]
        .map(String::from)
        .to_vec(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(result["total"], 3);
    assert_eq!(result["distinct"], 3);
    assert_eq!(result["duplicates"], 1);
}

#[test]
fn sitemap_directory_member_limits_do_not_change_totals() {
    let result = directories(&SitemapResult {
        urls: (0..1002)
            .rev()
            .map(|n| format!("https://example.test/products/{n:04}"))
            .collect(),
        ..Default::default()
    })
    .unwrap();
    let group = &result["groups"][0];
    assert_eq!(group["distinct"], 1002);
    assert_eq!(group["membersLimited"], true);
    assert_eq!(group["members"].as_array().unwrap().len(), 1000);
    assert_eq!(group["members"][0], "https://example.test/products/0000");
}
