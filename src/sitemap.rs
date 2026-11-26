//! Bounded sitemap traversal and complete inventory evidence from the pinned reference.
use crate::context::{BodyLimitExceeded, Fetcher, RequestOptions};
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    sync::LazyLock,
};
use url::Url;
pub const MAX_CHILD_SITEMAPS: usize = 10;
pub const MAX_URLS: usize = 50_000;
pub const MAX_SITEMAP_BYTES: usize = 50 * 1024 * 1024;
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
        if let Some(priority) = tag_text(block.as_str(), "priority") {
            if let Some(m) = FLOAT_PREFIX.find(&priority) {
                if let Ok(value) = m.as_str().parse::<f64>() {
                    entry["priority"] = if value.is_finite()
                        && value.fract() == 0.
                        && value >= i64::MIN as f64
                        && value < i64::MAX as f64
                    {
                        json!(value as i64)
                    } else {
                        json!(value)
                    };
                }
            }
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
    let request = RequestOptions {
        timeout_ms: Some(10000),
        max_bytes: MAX_SITEMAP_BYTES,
        retry_rate_limits: false,
        scheduled: false,
        ..Default::default()
    };
    let page = match fetcher.request(url, request) {
        Ok(page) => page,
        Err(error) => {
            if fetcher.cancelled() {
                return Err(error);
            }
            let exceeded = error.chain().find_map(|cause| {
                cause.downcast_ref::<BodyLimitExceeded>().or_else(|| {
                    cause
                        .downcast_ref::<std::io::Error>()?
                        .get_ref()?
                        .downcast_ref::<BodyLimitExceeded>()
                })
            });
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
        return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
    }
    Ok(Some(page.html))
}
fn collect_entries(
    result: &mut SitemapResult,
    source_by_loc: &mut Map<String, Value>,
    source: &str,
    xml: &str,
) {
    if !URLSET.is_match(xml) {
        result.gaps.push(json!({"kind":"invalid","url":source}));
        return;
    }
    let entries = parse_sitemap_entries(xml);
    result
        .documents
        .push(json!({"url":source,"urlCount":entries.len(),"bytes":xml.len(),"isIndex":false}));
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
pub fn fetch_sitemap(
    fetcher: &Fetcher,
    site_url: &str,
    robots: Option<&str>,
) -> Result<SitemapResult> {
    let Ok(base) = Url::parse(site_url) else {
        return Ok(Default::default());
    };
    let declarations = robots.map(parse_sitemap_declarations).unwrap_or_default();
    let starts = if declarations.is_empty() {
        vec![base.join("/sitemap.xml")?.to_string()]
    } else {
        declarations
    };
    let mut result = SitemapResult::default();
    let mut source_by_loc = Map::new();
    let mut seen = HashSet::new();
    let mut budget = MAX_CHILD_SITEMAPS;
    for (index, start) in starts.iter().enumerate() {
        if seen.contains(start) {
            continue;
        }
        if result.entries.len() >= MAX_URLS {
            for unread in &starts[index..] {
                if !seen.contains(unread) {
                    result.gaps.push(json!({"kind":"unread","url":unread}));
                }
            }
            break;
        }
        seen.insert(start.clone());
        let Some(xml) = fetch_document(fetcher, start, &mut result.gaps)? else {
            continue;
        };
        result.sources.push(start.clone());
        if result.content.is_none() {
            result.content = Some(xml.clone())
        }
        if is_sitemap_index(&xml) {
            result.is_index = true;
            let children = parse_sitemap_index(&xml);
            result.documents.push(json!({
                "url":start,"urlCount":0,"sitemapCount":children.len(),"bytes":xml.len(),"isIndex":true
            }));
            for child in children {
                if seen.contains(&child) {
                    continue;
                }
                if budget == 0 || result.entries.len() >= MAX_URLS {
                    result.skipped_sitemaps += 1;
                    result.gaps.push(json!({"kind":"unread","url":child}));
                    continue;
                }
                seen.insert(child.clone());
                budget -= 1;
                let Some(child_xml) = fetch_document(fetcher, &child, &mut result.gaps)? else {
                    continue;
                };
                result.sources.push(child.clone());
                collect_entries(&mut result, &mut source_by_loc, &child, &child_xml);
            }
        } else {
            collect_entries(&mut result, &mut source_by_loc, start, &xml);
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
    ] {
        let count = gaps.iter().filter(|gap| gap["kind"] == kind).count();
        if count > 0 {
            parts.push(format!(
                "{count} sitemap{} {suffix}",
                if count == 1 { "" } else { "s" }
            ));
        }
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
