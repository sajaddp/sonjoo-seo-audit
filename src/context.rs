//! Parsed page and a per-audit, bounded HTTP cache. Requests pin DNS and validate every redirect.
use anyhow::{Context as _, Result, bail};
use scraper::{ElementRef, Html, Selector};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use url::Url;

static ANCHORS: std::sync::LazyLock<Selector> =
    std::sync::LazyLock::new(|| Selector::parse("a[href]").unwrap());
static PRIMARY_TEXT_EXCLUDED: std::sync::LazyLock<Selector> = std::sync::LazyLock::new(|| {
    Selector::parse(
        "script,style,noscript,template,nav,footer,header,aside,[hidden],[role=navigation],[role=banner],[role=contentinfo],[aria-hidden=true],.nav,.navigation,.footer,.header,.sidebar"
    ).unwrap()
});

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    pub href: String,
    pub text: String,
    pub is_internal: bool,
    pub is_no_follow: bool,
    pub in_chrome: bool,
}

pub(crate) fn link_info(url: Url, element: ElementRef<'_>, is_internal: bool) -> LinkInfo {
    LinkInfo {
        href: url.into(),
        text: anchor_text(element).chars().take(200).collect(),
        is_internal,
        is_no_follow: has_link_rel(element, "nofollow"),
        in_chrome: element
            .ancestors()
            .filter_map(ElementRef::wrap)
            .any(|ancestor| {
                matches!(ancestor.value().name(), "nav" | "header" | "footer")
                    || matches!(
                        ancestor.value().attr("role"),
                        Some("navigation" | "banner" | "contentinfo")
                    )
            }),
    }
}

// Reuse the assembled buffer. Preserve whitespace between adjacent DOM nodes.
fn trim_text(mut text: String) -> String {
    text.truncate(text.trim_end().len());
    let leading = text.len() - text.trim_start().len();
    if leading != 0 {
        text.drain(..leading);
    }
    text
}

pub(crate) fn trimmed_text(element: ElementRef<'_>) -> Cow<'_, str> {
    let mut fragments = element.text().peekable();
    let first = fragments.next().unwrap_or_default();
    if fragments.peek().is_none() {
        return Cow::Borrowed(first.trim());
    }
    // Whitespace between adjacent text nodes is significant.
    let mut text = first.to_owned();
    text.extend(fragments);
    Cow::Owned(trim_text(text))
}

pub(crate) fn anchor_text(link: ElementRef<'_>) -> Cow<'_, str> {
    static IMAGES: std::sync::LazyLock<Selector> =
        std::sync::LazyLock::new(|| Selector::parse("img[alt]").unwrap());
    let label = trimmed_text(link);
    if !label.is_empty() {
        return label;
    }
    let alternatives = link
        .select(&IMAGES)
        .filter_map(|image| image.value().attr("alt"))
        .map(str::trim)
        .filter(|alt| !alt.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !alternatives.is_empty() {
        return Cow::Owned(alternatives);
    }
    Cow::Borrowed(link.attr("title").unwrap_or_default())
}

pub(crate) fn has_link_rel(link: ElementRef<'_>, token: &str) -> bool {
    link.value().attr("rel").is_some_and(|rel| {
        rel.split_ascii_whitespace()
            .any(|part| part.eq_ignore_ascii_case(token))
    })
}

pub(crate) fn image_source(image: ElementRef<'_>, document_url: &Url) -> Option<String> {
    let source = image
        .value()
        .attr("src")
        .filter(|source| !source.is_empty())
        .or_else(|| image.value().attr("data-src"))?;
    if source.is_empty() || source.starts_with("data:") {
        return None;
    }
    Some(
        document_url
            .join(source)
            .map(|url| url.to_string())
            .unwrap_or_else(|_| source.to_owned()),
    )
}

#[derive(Clone, Debug)]
pub struct ImageInfo {
    pub src: String,
    pub alt: String,
    pub has_alt: bool,
    pub width: Option<String>,
    pub height: Option<String>,
    pub is_lazy_loaded: bool,
}
// A zero timing denotes missing evidence. Keep positive sub-millisecond samples.
pub(crate) fn response_millis(elapsed: std::time::Duration) -> f64 {
    elapsed.as_nanos() as f64 / 1_000_000.
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FetchedPage {
    pub url: Url,
    pub html: String,
    pub bytes: Vec<u8>,
    pub headers: HashMap<String, String>,
    pub status: u16,
    pub response_time_ms: f64,
    pub redirect_chain: Vec<Value>,
}
impl FetchedPage {
    pub(crate) fn parser_cost(&self) -> Result<usize> {
        crate::resource::html_cost(
            &self.html,
            final_response_url(&self.url, &self.redirect_chain).as_str(),
        )
    }

    pub fn content_length(&self) -> Option<u64> {
        self.header("content-range")
            .and_then(|v| v.rsplit_once('/'))
            .and_then(|(_, n)| n.parse().ok())
            .or_else(|| self.header("content-length").and_then(|n| n.parse().ok()))
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}
#[path = "context_transport.rs"]
mod transport;

pub(crate) use transport::{BodyLimitExceeded, page_headers, rejected_head};
pub(crate) use transport::{CrawlRedirectDenied, RedirectLoop, SlotGuard};
pub use transport::{
    Fetcher, RequestOptions, StatusCache, TlsObservation, TransportOptions, parse_retry_after,
};
pub fn is_blocked_address(ip: IpAddr) -> bool {
    private_ip(ip)
}
fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_documentation()
                || v.is_multicast()
                || v.octets()[0] == 0
                || v.octets()[0] >= 240
                || v.octets()[0] == 127
                || (v.octets()[0] == 100 && (64..128).contains(&v.octets()[1]))
                || (v.octets()[0] == 192 && v.octets()[1] == 0 && v.octets()[2] == 0)
                || (v.octets()[0] == 198 && (18..=19).contains(&v.octets()[1]))
        }
        IpAddr::V6(v) => {
            v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80
                || (v.segments()[0] == 0x64 && v.segments()[1] == 0xff9b && v.segments()[2] == 1)
                || embedded_ipv4(v).is_some_and(|a| private_ip(IpAddr::V4(a)))
        }
    }
}
/// Decode IPv4 transition forms before applying the same address policy.
fn embedded_ipv4(v: std::net::Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let g = v.segments();
    let compatible = g[..6].iter().all(|n| *n == 0);
    let nat64 = g[0] == 0x64 && g[1] == 0xff9b && g[2..6].iter().all(|n| *n == 0);
    let translated = g[..4].iter().all(|n| *n == 0) && g[4] == 0xffff && g[5] == 0;
    if v.to_ipv4_mapped().is_some() || compatible || nat64 || translated {
        return Some(std::net::Ipv4Addr::new(
            (g[6] >> 8) as u8,
            g[6] as u8,
            (g[7] >> 8) as u8,
            g[7] as u8,
        ));
    }
    if g[0] == 0x2002 {
        return Some(std::net::Ipv4Addr::new(
            (g[1] >> 8) as u8,
            g[1] as u8,
            (g[2] >> 8) as u8,
            g[2] as u8,
        ));
    }
    None
}
const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;
fn check_cancellation(cancel: Option<&AtomicBool>) -> Result<()> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        bail!("aborted: Audit cancelled");
    }
    Ok(())
}
#[cfg(test)]
fn decode_body(bytes: Vec<u8>, encoding: &str) -> Result<Vec<u8>> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(transport::decode_reader(
            Box::new(std::io::Cursor::new(bytes)),
            encoding,
            MAX_BODY_BYTES,
            None,
        ))
}
pub(crate) const MAX_URL_BYTES: usize = 2048;

pub fn validate_url(input: &str) -> Result<Url> {
    let u = Url::parse(input).context("Invalid URL; use an absolute http:// or https:// URL")?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        bail!("URL must use http or https");
    }
    if !u.username().is_empty() || u.password().is_some() {
        bail!("Credentials in URLs are not supported");
    }
    if input.len() > MAX_URL_BYTES {
        bail!("URL exceeds 2048 characters");
    }
    Ok(u)
}
fn parse_cookie(header: &str) -> Option<Value> {
    let mut segments = header.split(';');
    let pair = segments.next()?;
    let (name, value) = pair.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut c = json!({"name":name,"valueLength":value.trim().encode_utf16().count(),"secure":false,"httpOnly":false});
    for segment in segments {
        let (k, v) = segment
            .trim()
            .split_once('=')
            .unwrap_or((segment.trim(), ""));
        match k.to_ascii_lowercase().as_str() {
            "secure" => c["secure"] = json!(true),
            "httponly" => c["httpOnly"] = json!(true),
            "samesite" => {
                let v = match v.trim().to_ascii_lowercase().as_str() {
                    "strict" => "Strict",
                    "lax" => "Lax",
                    "none" => "None",
                    _ => continue,
                };
                c["sameSite"] = json!(v);
            }
            "max-age" => {
                if let Ok(n) = v.trim().parse::<i64>() {
                    c["maxAge"] = json!(n);
                }
            }
            "expires" => c["expires"] = json!(v.trim()),
            "path" => c["path"] = json!(v.trim()),
            "domain" => c["domain"] = json!(v.trim()),
            _ => {}
        }
    }
    Some(c)
}

/// Match JavaScript whitespace used by the pinned visible-text normalizer.
pub fn normalize_whitespace(value: &str) -> String {
    use crate::rules::group2::jsonld::is_js_whitespace;

    let value = value.trim_matches(is_js_whitespace);
    let mut out = String::with_capacity(value.len());
    for word in value.split(is_js_whitespace).filter(|s| !s.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

pub(crate) fn declared_language(element: ElementRef<'_>) -> Option<icu_locale::LanguageIdentifier> {
    std::iter::once(element)
        .chain(element.ancestors().filter_map(ElementRef::wrap))
        .find_map(|e| {
            e.value()
                .attr("lang")
                .or_else(|| e.value().attr("xml:lang"))
        })
        .and_then(language_identifier)
}

pub(crate) fn language_identifier(tag: &str) -> Option<icu_locale::LanguageIdentifier> {
    if tag.contains('_') {
        return None;
    }
    tag.trim()
        .parse::<icu_locale::Locale>()
        .ok()
        .map(|locale| locale.id)
        .filter(|id| !matches!(id.language.as_str(), "und" | "mul" | "zxx"))
}

pub(crate) fn document_language(document: &Html) -> Option<icu_locale::LanguageIdentifier> {
    declared_language(document.root_element())
}

// UAX #29 default boundaries are not dictionary-based word segmentation.
pub(crate) fn needs_word_dictionary(text: &str) -> bool {
    !text.is_ascii()
        && crate::rules::compiled_regex(
            r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Thai}\p{Lao}\p{Khmer}\p{Myanmar}]",
        )
        .is_match(text)
}

pub(crate) fn fold_text(value: &str) -> String {
    if value.is_ascii() {
        return value.to_ascii_lowercase();
    }
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(&value.to_lowercase())
        .into_owned()
}

pub(crate) fn english_document(document: &Html) -> bool {
    document_language(document).is_some_and(|id| id.language.as_str() == "en")
        && matching_body_language(document, "en")
}

pub(crate) fn matching_body_language(document: &Html, language: &str) -> bool {
    static LANG: std::sync::LazyLock<Selector> = std::sync::LazyLock::new(|| {
        Selector::parse(r"body [lang], body [xml\:lang], body[lang], body[xml\:lang]").unwrap()
    });
    document.select(&LANG).all(|e| {
        declared_language(e).is_some_and(|id| id.language.as_str() == language)
            || e.text().all(|text| !text.chars().any(char::is_alphabetic))
    })
}

fn html_title_elements(document: &Html) -> impl Iterator<Item = ElementRef<'_>> {
    const HTML_NAMESPACE: &str = "http://www.w3.org/1999/xhtml";
    static TITLES: std::sync::LazyLock<Selector> =
        std::sync::LazyLock::new(|| Selector::parse("title").unwrap());
    document.select(&TITLES).filter(|title| {
        title.value().name.ns.as_str() == HTML_NAMESPACE
            && !title
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|ancestor| {
                    ancestor.value().name.ns.as_str() == HTML_NAMESPACE
                        && ancestor.value().name() == "template"
                })
    })
}

pub(crate) fn document_title(document: &Html) -> Option<String> {
    html_title_elements(document)
        .next()
        .map(|title| trimmed_text(title).into_owned())
}

pub(crate) fn final_response_url<'a>(url: &'a Url, chain: &[Value]) -> Cow<'a, Url> {
    chain
        .last()
        .and_then(|hop| hop["url"].as_str())
        .filter(|last| *last != url.as_str())
        .and_then(|last| Url::parse(last).ok())
        .map_or(Cow::Borrowed(url), Cow::Owned)
}

pub(crate) fn discovery_base(document: &Html, url: &Url) -> Url {
    static BASE: std::sync::LazyLock<Selector> =
        std::sync::LazyLock::new(|| Selector::parse("base[href]").unwrap());
    document
        .select(&BASE)
        .find(|element| element.value().name.ns.as_str() == "http://www.w3.org/1999/xhtml")
        .and_then(|element| element.value().attr("href"))
        .and_then(|href| url.join(href).ok())
        .filter(|base| !matches!(base.scheme(), "data" | "javascript"))
        .unwrap_or_else(|| url.clone())
}

pub(crate) fn discovery_links(
    document: &Html,
    base: Url,
) -> impl Iterator<Item = (Url, ElementRef<'_>)> + '_ {
    document.select(&ANCHORS).filter_map(move |link| {
        let href = link.value().attr("href")?;
        if href.is_empty() || href == "#" {
            return None;
        }
        let url = base.join(href).ok()?;
        matches!(url.scheme(), "http" | "https").then_some((url, link))
    })
}

#[derive(Default)]
pub(crate) struct PeerHtml<'a> {
    pub(crate) text: Cow<'a, str>,
    pub(crate) _lease: Option<crate::resource::Reservation>,
}
// A parsed peer may outlive its temporary source string. Transfer the
// charge to the returned document or context until its tree is dropped.
pub(crate) struct PeerDocument {
    document: Html,
    _lease: Option<crate::resource::Reservation>,
}
impl std::ops::Deref for PeerDocument {
    type Target = Html;
    fn deref(&self) -> &Html {
        &self.document
    }
}
impl PeerHtml<'_> {
    pub(crate) fn into_document(self) -> PeerDocument {
        PeerDocument {
            document: Html::parse_document(&self.text),
            _lease: self._lease,
        }
    }
    pub(crate) fn into_context(self, url: &str) -> Context {
        let mut page = Context::from_html(url, &self.text);
        page.capture_lease = self._lease;
        page
    }
}
impl std::ops::Deref for PeerHtml<'_> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}
impl<'a> From<&'a str> for PeerHtml<'a> {
    fn from(text: &'a str) -> Self {
        Self {
            text: text.into(),
            _lease: None,
        }
    }
}

pub(crate) trait CrawlBodySource: Send + Sync {
    fn read_body(&self, ordinal: usize) -> anyhow::Result<PeerHtml<'static>>;
}

pub(crate) trait ContextAccess {
    fn len(&self) -> usize;
    fn url(&self, index: usize) -> Result<String>;
    fn with_context<T>(&self, index: usize, use_context: impl FnOnce(&Context) -> T) -> Result<T>;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl ContextAccess for [Context] {
    fn len(&self) -> usize {
        <[Context]>::len(self)
    }

    fn url(&self, index: usize) -> Result<String> {
        Ok(self[index].url.to_string())
    }

    fn with_context<T>(&self, index: usize, use_context: impl FnOnce(&Context) -> T) -> Result<T> {
        Ok(use_context(&self[index]))
    }
}

pub(crate) struct CrawlBodies {
    source: Arc<dyn CrawlBodySource>,
    error: Mutex<Option<anyhow::Error>>,
}

impl CrawlBodies {
    pub(crate) fn new(source: Arc<dyn CrawlBodySource>) -> Self {
        Self {
            source,
            error: Mutex::default(),
        }
    }

    pub(crate) fn check(&self) -> anyhow::Result<()> {
        if let Some(error) = self
            .error
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            return Err(error);
        }
        Ok(())
    }
}

/// A CSS query that can be reused across pages.
pub struct CssSelector(Selector);

impl CssSelector {
    pub fn parse(css: &str) -> Result<Self> {
        Selector::parse(css)
            .map(Self)
            .map_err(|error| anyhow::anyhow!("Invalid CSS selector: {error}"))
    }
}

/// A borrowed match in a page's DOM.
#[derive(Clone, Copy)]
pub struct Element<'a>(ElementRef<'a>);

impl<'a> Element<'a> {
    pub fn attr(self, name: &str) -> Option<&'a str> {
        self.0.attr(name)
    }

    pub fn text(self) -> impl Iterator<Item = &'a str> {
        self.0.text()
    }
}

pub struct Context {
    pub url: Url,
    pub html: String,
    pub(crate) document: Html,
    pub headers: HashMap<String, String>,
    pub status: u16,
    pub response_time_ms: f64,
    pub links: Vec<LinkInfo>,
    pub images: Vec<ImageInfo>,
    pub robots_txt: Option<String>,
    pub(crate) robots_response_status: Option<u16>,
    pub sitemap_content: Option<Arc<str>>,
    pub(crate) sitemap_rows: Option<Arc<crate::sitemap::Rows>>,
    pub sitemap_urls: Arc<Vec<String>>,
    pub redirect_chain: Vec<Value>,
    /// Shared immutable crawl records; all pages in a run reference one allocation.
    pub(crate) peers: Option<Arc<crate::peers::Peers>>,
    pub site_pages: Arc<Vec<Value>>,
    pub(crate) crawl_links: Option<Arc<crate::rules::group1::CrawlLinksCache>>,
    pub(crate) crawl_bodies: Option<Arc<CrawlBodies>>,
    pub(crate) crawl_body_ordinal: Option<usize>,
    pub rendered_html: Option<String>,
    pub(crate) expects_rendered_document: bool,
    pub(crate) crawl_rendered_links: Option<Vec<LinkInfo>>,
    pub mobile_html: Option<String>,
    pub cwv: Option<Value>,
    pub tls_observation: Option<TlsObservation>,
    pub(crate) collect_tls: bool,
    pub coverage: Option<Value>,
    pub assets: Option<Vec<Value>>,
    pub probes: Option<Value>,
    pub cookies: Option<Vec<Value>>,
    pub render_diagnostics: Option<Value>,
    pub sitemap_entries: Arc<Vec<Value>>,
    pub sitemap_documents: Arc<Vec<Value>>,
    pub fetcher: Fetcher,
    pub rule_options: Value,
    pub active_rule_ids: Option<HashSet<String>>,
    pub now: Option<i64>,
    pub url_filter_options: crate::url_filter::UrlFilterOptions,
    pub site_analysis_cache: Arc<Mutex<HashMap<String, Value>>>,
    pub(crate) private_snapshot: bool,
    pub(crate) comparable_text: std::cell::Cell<Option<[u8; 32]>>,
    pub(crate) link_responses: std::cell::RefCell<HashMap<String, Value>>,
    pub external_link_check: Arc<Value>,
    pub sitemap_inventory: Option<Arc<Value>>,
    pub(crate) inventory_lease: Option<Arc<crate::resource::OwnedDocument>>,
    pub(crate) json_ld: std::sync::OnceLock<crate::rules::group2::JsonScripts>,
    parser_error: std::sync::OnceLock<String>,
    pub(crate) capture_lease: Option<crate::resource::Reservation>,
    pub(crate) browser_memory: Option<crate::browser::CaptureMemory>,
}
impl Context {
    pub(crate) fn private_response(&self) -> bool {
        self.private_snapshot || crate::captures::private_response(&self.headers)
    }

    pub(crate) fn restore_privacy(&mut self, snapshot: &Value) {
        self.private_snapshot = snapshot["privateResponse"] == true
            || self
                .cookies
                .as_ref()
                .is_some_and(|cookies| !cookies.is_empty());
    }

    pub(crate) fn peer_html<'a>(&'a self, row: &'a Value) -> Option<PeerHtml<'a>> {
        if let Some(html) = row["html"].as_str() {
            let lease = self
                .reserve_tree("peer HTML", || {
                    crate::resource::html_cost(html, row["url"].as_str().unwrap_or_default())
                })
                .ok()?;
            return Some(PeerHtml {
                text: html.into(),
                _lease: lease,
            });
        }
        let bodies = self.crawl_bodies.as_ref()?;
        let ordinal = usize::try_from(row["_sonjooBodyOrdinal"].as_u64()?).ok()?;
        let read = || -> Result<PeerHtml<'a>> {
            let mut body = if self.crawl_body_ordinal == Some(ordinal) {
                // Reuse the text but account for the second tree.
                PeerHtml::from(self.html.as_str())
            } else {
                bodies.source.read_body(ordinal)?
            };
            let size = crate::resource::html_cost(&body, row["url"].as_str().unwrap_or_default())?;
            if let Some(lease) = &mut body._lease {
                // The body source already reserved the decoded string.
                lease.grow("peer HTML", size.saturating_sub(body.text.len()))?;
            } else if let Some(parent) = &self.capture_lease {
                body._lease = Some(parent.budget.acquire("peer HTML", size)?);
            }
            Ok(body)
        };
        match read() {
            Ok(body) => Some(body),
            Err(error) => {
                bodies
                    .error
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get_or_insert_with(|| error.context(format!("Reading crawl body {ordinal}")));
                None
            }
        }
    }

    pub(crate) fn peer_has_nonblank_html(&self, row: &Value) -> bool {
        if self.crawl_bodies.is_some() && row["_sonjooBodyOrdinal"].is_u64() {
            return row["_sonjooBodyNonBlank"] == true;
        }
        row["html"]
            .as_str()
            .is_some_and(|html| !html.trim().is_empty())
    }

    /// Memoize a crawl-wide result shared by the page contexts in this audit.
    pub(crate) fn crawl_result(&self, key: &str, compute: impl FnOnce() -> Value) -> Value {
        if !self
            .crawl_links
            .as_ref()
            .is_some_and(|cache| cache.matches(self))
        {
            return compute();
        }
        self.site_analysis_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .entry(key.into())
            .or_insert_with(compute)
            .clone()
    }

    // Rules return findings, so preserve the first admission error for
    // the engine to propagate before accepting any of the category's rows.
    pub(crate) fn admit_probe(
        &self,
        page: &FetchedPage,
    ) -> Result<Option<crate::resource::Reservation>, ()> {
        self.reserve_tree("probe HTML parser", || page.parser_cost())
    }

    pub(crate) fn reserve_tree(
        &self,
        phase: &str,
        cost: impl FnOnce() -> Result<usize>,
    ) -> Result<Option<crate::resource::Reservation>, ()> {
        let Some(parent) = &self.capture_lease else {
            return Ok(None);
        };
        cost()
            .and_then(|bytes| parent.budget.acquire(phase, bytes))
            .map(Some)
            .map_err(|error| {
                let _ = self.parser_error.set(error.to_string());
            })
    }

    pub(crate) fn check_parser_memory(&self) -> Result<()> {
        if let Some(error) = self.parser_error.get() {
            anyhow::bail!("{error}");
        }
        Ok(())
    }

    pub(crate) fn admit_rendered_document(&mut self, html: &str) -> Result<()> {
        if !html.is_empty() {
            let cost = crate::resource::html_cost(html, self.document_url().as_str())?;
            if let Some(lease) = &mut self.capture_lease {
                lease.grow("rendered HTML parser", cost)?;
            }
        }
        Ok(())
    }

    /// Attach measurements and DOM snapshots from the production renderer.
    pub fn apply_browser_result(&mut self, result: crate::browser::BrowserResult) {
        self.rendered_html = (!result.html.is_empty()).then_some(result.html);
        self.mobile_html = result.mobile_html;
        self.cwv = (!result.cwv.is_null()).then_some(result.cwv);
        self.assets = Some(result.assets);
        self.probes = Some(result.probes);
        self.coverage = result.coverage;
        self.render_diagnostics = Some(result.diagnostics);
    }

    pub fn from_html(url: &str, html: &str) -> Self {
        let url = Url::parse(url).expect("test URL must parse");
        let fetcher = Fetcher::offline(&url, 30000);
        Self::from_page(
            FetchedPage {
                url,
                html: html.into(),
                bytes: Vec::new(),
                headers: HashMap::new(),
                status: 200,
                response_time_ms: 0.,
                redirect_chain: vec![],
            },
            fetcher,
        )
    }
    pub fn from_page(p: FetchedPage, fetcher: Fetcher) -> Self {
        static IMAGES: std::sync::LazyLock<Selector> =
            std::sync::LazyLock::new(|| Selector::parse("img").unwrap());
        // Only decoded HTML is needed while building the DOM.
        drop(p.bytes);
        let mut ctx = Self {
            url: p.url,
            document: Html::parse_document(&p.html),
            html: p.html,
            headers: p.headers,
            status: p.status,
            response_time_ms: p.response_time_ms,
            links: vec![],
            images: vec![],
            robots_txt: None,
            robots_response_status: None,
            sitemap_content: None,
            sitemap_rows: None,
            sitemap_urls: Arc::new(vec![]),
            redirect_chain: p.redirect_chain,
            site_pages: Arc::new(vec![]),
            peers: None,
            crawl_links: None,
            crawl_bodies: None,
            crawl_body_ordinal: None,
            inventory_lease: None,
            json_ld: Default::default(),
            parser_error: Default::default(),
            capture_lease: None,
            browser_memory: None,
            rendered_html: None,
            expects_rendered_document: false,
            crawl_rendered_links: None,
            mobile_html: None,
            cwv: None,
            tls_observation: None,
            collect_tls: false,
            coverage: None,
            assets: None,
            probes: None,
            cookies: Some(vec![]),
            render_diagnostics: None,
            sitemap_entries: Arc::new(vec![]),
            sitemap_documents: Arc::new(vec![]),
            private_snapshot: fetcher.login.is_some(),
            fetcher,
            rule_options: json!({}),
            active_rule_ids: None,
            now: None,
            url_filter_options: Default::default(),
            site_analysis_cache: Arc::new(Mutex::new(HashMap::new())),

            comparable_text: Default::default(),
            link_responses: Default::default(),
            external_link_check: Arc::new(Value::Null),
            sitemap_inventory: None,
        };
        ctx.links = ctx.links_with_elements().map(|(link, _)| link).collect();
        ctx.cookies = Some(
            ctx.headers
                .get("set-cookie")
                .map(|s| s.lines().filter_map(parse_cookie).collect())
                .unwrap_or_default(),
        );
        let document_url = ctx.document_url();
        ctx.images = ctx
            .document
            .select(&IMAGES)
            .filter_map(|e| {
                Some(ImageInfo {
                    src: image_source(e, &document_url)?,
                    alt: e.value().attr("alt").unwrap_or("").into(),
                    has_alt: e.value().attr("alt").is_some(),
                    width: e.value().attr("width").map(str::to_owned),
                    height: e.value().attr("height").map(str::to_owned),
                    is_lazy_loaded: e.value().attr("loading") == Some("lazy")
                        || e.value().attr("data-src").is_some(),
                })
            })
            .collect();
        ctx
    }
    pub(crate) fn anchors(&self) -> impl Iterator<Item = ElementRef<'_>> {
        self.document.select(&ANCHORS)
    }
    pub(crate) fn links_with_elements(
        &self,
    ) -> impl Iterator<Item = (LinkInfo, ElementRef<'_>)> + '_ {
        let document_url = self.document_url();
        self.anchors().filter_map(move |link| {
            let href = link.value().attr("href")?;
            if href.is_empty() || href == "#" {
                return None;
            }
            let url = document_url.join(href).ok()?;
            if ["javascript", "mailto", "tel", "data"].contains(&url.scheme()) {
                return None;
            }
            let is_internal = url.host_str() == document_url.host_str();
            let info = link_info(url, link, is_internal);
            Some((info, link))
        })
    }
    pub fn document_url(&self) -> Cow<'_, Url> {
        final_response_url(&self.url, &self.redirect_chain)
    }

    /// Resolve the original anchors against the original HTML base for render comparison.
    #[cfg(test)]
    pub(crate) fn raw_discovery_links(&self) -> impl Iterator<Item = (Url, bool)> + '_ {
        self.raw_discovery_elements()
            .map(|(url, element)| (url, has_link_rel(element, "nofollow")))
    }

    pub(crate) fn raw_discovery_anchors(&self) -> impl Iterator<Item = LinkInfo> + '_ {
        self.raw_discovery_elements()
            .map(|(url, element)| link_info(url, element, true))
    }

    pub(crate) fn crawl_discovery_anchors(&self) -> impl Iterator<Item = LinkInfo> + '_ {
        self.raw_discovery_anchors()
            .chain(self.crawl_rendered_links.iter().flatten().cloned())
    }

    pub(crate) fn raw_discovery_elements(
        &self,
    ) -> impl Iterator<Item = (Url, ElementRef<'_>)> + '_ {
        let url = self.document_url();
        let base = discovery_base(&self.document, &url);
        discovery_links(&self.document, base)
            .filter(move |(target, _)| target.host_str() == url.host_str())
    }

    pub(crate) fn original_external_elements(
        &self,
    ) -> impl Iterator<Item = (Url, ElementRef<'_>)> + '_ {
        let url = self.document_url();
        let base = self.original_document_base();
        discovery_links(&self.document, base)
            .filter(move |(target, _)| target.host_str() != url.host_str())
    }

    pub(crate) fn original_document_base(&self) -> Url {
        discovery_base(&self.document, &self.document_url())
    }

    pub(crate) fn rendered_document_url(&self) -> Option<Cow<'_, Url>> {
        self.rendered_html.as_ref()?;
        let diagnostics = self.render_diagnostics.as_ref();
        let status = diagnostics
            .and_then(|value| value["documentStatus"].as_u64())
            .unwrap_or(u64::from(self.status));
        if !(200..300).contains(&status) {
            return None;
        }
        if let Some(value) = diagnostics.and_then(|value| value.get("documentUrl")) {
            Some(Cow::Owned(validate_url(value.as_str()?).ok()?))
        } else {
            Some(self.document_url())
        }
    }

    pub(crate) fn trusted_mobile_layout(&self) -> Option<&Value> {
        let layout = self.probes.as_ref()?.get("mobileLayout")?;
        let status = layout["documentStatus"].as_u64()?;
        if !(200..300).contains(&status) {
            return None;
        }
        let url = Url::parse(layout["documentUrl"].as_str()?).ok()?;
        (url.origin() == self.document_url().origin()).then_some(layout)
    }

    /// Keep a single resolved anchor live, even when a short relative href
    /// expands against a long browser-supplied base. False means unmeasured.
    pub(crate) fn visit_rendered_anchors(
        &self,
        mut visit: impl FnMut(Url, ElementRef<'_>) -> Result<()>,
    ) -> Result<bool> {
        let document = self.document_url();
        self.visit_rendered_links(|url, element| {
            if url.host_str() == document.host_str() {
                visit(url, element)?;
            }
            Ok(())
        })
    }

    pub(crate) fn visit_rendered_links(
        &self,
        mut visit: impl FnMut(Url, ElementRef<'_>) -> Result<()>,
    ) -> Result<bool> {
        let (Some(html), Some(url)) = (&self.rendered_html, self.rendered_document_url()) else {
            return Ok(false);
        };
        if url.host_str() != self.document_url().host_str() {
            return Ok(false);
        }
        let document = Html::parse_document(html);
        let base = self
            .render_diagnostics
            .as_ref()
            .and_then(|value| value["documentBaseUrl"].as_str())
            .and_then(|base| Url::parse(base).ok())
            .unwrap_or_else(|| discovery_base(&document, &url));
        for (target, element) in discovery_links(&document, base) {
            visit(target, element)?;
        }
        Ok(true)
    }

    #[cfg(test)]
    pub(crate) fn rendered_discovery_links(&self) -> Option<Vec<(Url, bool)>> {
        let mut anchors = Vec::new();
        self.visit_rendered_anchors(|url, element| {
            anchors.push((url, has_link_rel(element, "nofollow")));
            Ok(())
        })
        .unwrap()
        .then_some(anchors)
    }

    pub fn rule_enabled(&self, id: &str) -> bool {
        self.active_rule_ids
            .as_ref()
            .is_none_or(|ids| ids.contains(id))
    }
    pub fn any_rule_enabled(&self, ids: &[&str]) -> bool {
        ids.iter().any(|id| self.rule_enabled(id))
    }
    pub fn category_enabled(&self, category: &str) -> bool {
        self.active_rule_ids.as_ref().is_none_or(|ids| {
            ids.iter().any(|id| {
                id.starts_with(&format!("{category}-"))
                    || category == "perf" && id.starts_with("cwv-")
            })
        })
    }
    pub fn normalize_site_url(&self, url: &str) -> String {
        crate::url_filter::UrlFilter::normalize_with_options(url, &self.url_filter_options)
    }

    pub(crate) fn exact_crawl_record(&self) -> Option<Value> {
        self.lookup_peer(crate::peers::Identity::Exact, self.url.as_str())
    }
    pub(crate) fn normalized_crawl_record(&self, key: &str) -> Option<Value> {
        self.lookup_peer(crate::peers::Identity::Normalized, key)
    }

    pub(crate) fn tls_peer(&self) -> Option<TlsObservation> {
        let url = self.document_url();
        if url.scheme() != "https" {
            return None;
        }
        self.tls_observation.clone().or_else(|| {
            self.collect_tls
                .then(|| self.fetcher.observe_tls(&url).ok())
                .flatten()
        })
    }
    /// Iterate over matches without collecting the DOM nodes.
    pub fn elements<'a>(&'a self, selector: &CssSelector) -> impl Iterator<Item = Element<'a>> {
        self.document.select(&selector.0).map(Element)
    }

    pub(crate) fn select(&self, s: &str) -> Vec<ElementRef<'_>> {
        Selector::parse(s)
            .map(|s| self.document.select(&s).collect())
            .unwrap_or_default()
    }
    pub(crate) fn first(&self, css: &str) -> Option<ElementRef<'_>> {
        let selector = Selector::parse(css).ok()?;
        self.document.select(&selector).next()
    }
    pub(crate) fn has(&self, css: &str) -> bool {
        self.first(css).is_some()
    }
    pub fn text(&self, s: &str) -> String {
        self.first(s)
            .map(|e| trimmed_text(e).into_owned())
            .unwrap_or_default()
    }
    pub(crate) fn html_title_elements(&self) -> impl Iterator<Item = ElementRef<'_>> {
        html_title_elements(&self.document)
    }
    pub fn document_title(&self) -> Option<String> {
        document_title(&self.document)
    }
    pub(crate) fn open_graph(&self, key: &str) -> Option<(String, &'static str)> {
        for attr in ["property", "name"] {
            let mut selector = format!("head meta[{attr}='{key}' i]");
            if key == "og:image" {
                selector.push_str(&format!(", head meta[{attr}='og:image:url' i]"));
            }
            if let Some(tag) = self.first(&selector) {
                return Some((
                    tag.attr("content").unwrap_or_default().trim().to_owned(),
                    attr,
                ));
            }
        }
        None
    }

    pub fn attr(&self, s: &str, n: &str) -> Option<String> {
        self.first(s)?.attr(n).map(str::to_owned)
    }
    pub fn count(&self, s: &str) -> usize {
        Selector::parse(s).map_or(0, |selector| self.document.select(&selector).count())
    }
    pub fn header(&self, n: &str) -> Option<&str> {
        self.headers
            .get(&n.to_ascii_lowercase())
            .map(String::as_str)
    }
    pub fn resolve(&self, h: &str) -> Option<Url> {
        self.url.join(h).ok()
    }
    pub fn body_text(&self) -> String {
        static EXCLUDED: std::sync::LazyLock<Selector> = std::sync::LazyLock::new(|| {
            Selector::parse("script,style,noscript,template:not([shadowrootmode])").unwrap()
        });
        normalize_whitespace(&self.visible_text(&EXCLUDED, false))
    }

    pub(crate) fn analysis_sample(root: ElementRef<'_>) -> String {
        static EXCLUDED: std::sync::LazyLock<Selector> = std::sync::LazyLock::new(|| {
            Selector::parse("script,style,noscript,template:not([shadowrootmode]),[hidden],[aria-hidden=true i]").unwrap()
        });
        if EXCLUDED.matches(&root) {
            return String::new();
        }
        let mut out = String::new();
        Self::visit_visible_text(root, &EXCLUDED, true, &|_| false, &mut |fragment| {
            out.push_str(fragment.unwrap_or(" "));
            true
        });
        normalize_whitespace(&out)
    }
    pub fn main_text(&self) -> String {
        static EXCLUDED: std::sync::LazyLock<Selector> = std::sync::LazyLock::new(|| {
            Selector::parse(
            "script,style,noscript,nav,footer,header,aside,[role=navigation],[role=banner],[role=contentinfo],[aria-hidden=true],.nav,.navigation,.footer,.header,.sidebar"
        ).unwrap()
        });
        self.visible_text(&EXCLUDED, false)
    }
    pub(crate) fn main_text_with_block_boundaries(&self) -> String {
        Self::main_text_from_document(&self.document)
    }
    pub(crate) fn text_with_block_boundaries(&self, excluded: &Selector) -> String {
        self.visible_text(excluded, true)
    }
    fn visible_text(&self, excluded: &Selector, break_blocks: bool) -> String {
        Self::visible_document_text(&self.document, excluded, break_blocks)
    }
    pub(crate) fn main_text_from_document(document: &Html) -> String {
        Self::visible_document_text(document, &PRIMARY_TEXT_EXCLUDED, true)
    }

    /// Visit primary text with the same exclusions and boundaries as prose extraction.
    /// A unique visible main landmark confines the sample to the page's primary content.
    pub(crate) fn visit_primary_text(
        document: &Html,
        visit: impl FnMut(Option<&str>) -> bool,
    ) -> bool {
        Self::visit_filtered_primary_text(document, |_| false, visit)
    }

    pub(crate) fn visit_filtered_primary_text(
        document: &Html,
        skip: impl Fn(ElementRef<'_>) -> bool,
        mut visit: impl FnMut(Option<&str>) -> bool,
    ) -> bool {
        static MAIN: std::sync::LazyLock<Selector> =
            std::sync::LazyLock::new(|| Selector::parse("main,[role=main]").unwrap());
        static BODY: std::sync::LazyLock<Selector> =
            std::sync::LazyLock::new(|| Selector::parse("body").unwrap());
        let mut landmarks = document.select(&MAIN).filter(|element| {
            std::iter::once(*element)
                .chain(element.ancestors().filter_map(ElementRef::wrap))
                .all(|ancestor| !PRIMARY_TEXT_EXCLUDED.matches(&ancestor))
        });
        if let Some(main) = landmarks.next().filter(|_| landmarks.next().is_none()) {
            return Self::visit_visible_text(main, &PRIMARY_TEXT_EXCLUDED, true, &skip, &mut visit);
        }
        document.select(&BODY).all(|body| {
            Self::visit_visible_text(body, &PRIMARY_TEXT_EXCLUDED, true, &skip, &mut visit)
        })
    }

    fn visible_document_text(document: &Html, excluded: &Selector, break_blocks: bool) -> String {
        static BODY: std::sync::LazyLock<Selector> =
            std::sync::LazyLock::new(|| Selector::parse("body").unwrap());
        let mut out = String::new();
        for body in document.select(&BODY) {
            Self::visit_visible_text(body, excluded, break_blocks, &|_| false, &mut |fragment| {
                if let Some(text) = fragment {
                    out.push_str(text);
                } else {
                    out.push(' ');
                }
                true
            });
        }
        trim_text(out)
    }

    fn visit_visible_text(
        root: ElementRef<'_>,
        excluded: &Selector,
        break_blocks: bool,
        skip: &impl Fn(ElementRef<'_>) -> bool,
        visit: &mut impl FnMut(Option<&str>) -> bool,
    ) -> bool {
        static BLOCKS: std::sync::LazyLock<Selector> = std::sync::LazyLock::new(|| {
            Selector::parse(
            "address,article,aside,blockquote,caption,dd,details,div,dt,figcaption,figure,footer,form,h1,h2,h3,h4,h5,h6,header,li,main,nav,p,pre,section,summary,td,th"
        ).unwrap()
        });
        if break_blocks
            && (root.value().attr("hidden").is_some()
                || root.value().attr("aria-hidden") == Some("true"))
        {
            return true;
        }
        let mut previous = root.id();
        for node in root.descendants() {
            let text = node.value().as_text();
            let line_break =
                break_blocks && ElementRef::wrap(node).is_some_and(|e| e.value().name() == "br");
            if text.is_none() && !line_break {
                continue;
            }
            let mut ancestors = node.ancestors().filter_map(ElementRef::wrap);
            let mut block = None;
            if ancestors.any(|e| {
                if break_blocks && block.is_none() && BLOCKS.matches(&e) {
                    block = Some(e.id());
                }
                (e.id() != root.id() && excluded.matches(&e)) || skip(e)
            }) {
                continue;
            }
            let block = block.unwrap_or(root.id());
            if (line_break || block != previous) && !visit(None) {
                return false;
            }
            if let Some(text) = text
                && !visit(Some(text))
            {
                return false;
            }
            previous = block;
        }
        true
    }
    pub fn fetch_raw_head(&self, u: &str) -> Result<FetchedPage> {
        self.fetcher.fetch_raw_head(u)
    }
    pub fn fetch_status(&self, u: &str) -> Result<FetchedPage> {
        self.fetcher.fetch_status(u)
    }
    pub fn fetch_url(&self, u: &str) -> Result<FetchedPage> {
        self.fetcher.fetch_rule_body(u)
    }
    pub fn fetch_url_with_headers(&self, u: &str, h: &[(&str, &str)]) -> Result<FetchedPage> {
        self.fetcher.fetch_headers(u, h)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimming_reuses_the_text_buffer_and_preserves_internal_spaces() {
        let text = String::from("\u{2003}  متن  فارسی\nEnglish\u{a0}");
        let buffer = text.as_ptr();
        let trimmed = trim_text(text);
        assert_eq!(trimmed, "متن  فارسی\nEnglish");
        assert_eq!(trimmed.as_ptr(), buffer);
        assert!(trim_text(" \n\u{2003}".into()).is_empty());
    }

    #[test]
    fn response_timing_preserves_fast_samples_and_thresholds() {
        use std::time::Duration;

        assert_eq!(response_millis(Duration::ZERO), 0.);
        assert_eq!(response_millis(Duration::from_nanos(1)), 0.000001);
        assert_eq!(response_millis(Duration::from_micros(125)), 0.125);
        assert_eq!(response_millis(Duration::from_micros(500_001)), 500.001);
    }

    #[test]
    fn css_queries_borrow_attributes_and_text_across_pages() {
        let links = CssSelector::parse("main a[href]").unwrap();
        for href in ["/one", "/two"] {
            let html = format!(r#"<main><a href="{href}">Read <b>more</b></a><a>Other</a></main>"#);
            let page = Context::from_html("https://example.test/", &html);
            let mut matches = page.elements(&links);
            let link = matches.next().unwrap();
            assert_eq!(link.attr("href"), Some(href));
            assert_eq!(link.text().collect::<String>(), "Read more");
            assert!(matches.next().is_none());
        }
        assert!(CssSelector::parse("[").is_err());
    }

    #[test]
    fn first_match_does_not_skip_missing_attributes_or_empty_text() {
        let page = Context::from_html(
            "https://example.test/",
            r#"<a> </a><a href="/two">  یک <b>دو</b> سه  </a>"#,
        );
        assert!(page.has("a"));
        assert_eq!(page.count("a"), 2);
        assert_eq!(page.attr("a", "href"), None);
        assert_eq!(page.text("a"), "");
        assert_eq!(page.text("a[href]"), "یک دو سه");
        for css in ["video", "["] {
            assert!(!page.has(css));
            assert_eq!(page.count(css), 0);
            assert_eq!(page.attr(css, "href"), None);
            assert_eq!(page.text(css), "");
        }
    }

    #[test]
    fn link_labels_preserve_fallback_order_and_unicode_limit() {
        let prefix = "ب".repeat(199);
        let html = format!(
            r#"<a href="one" title="unused">  {prefix}🌱x  </a>
               <a href="two" title="unused"> <img src="a" alt=" A ">
                 <img data-src="b" alt=" "><img alt=" B "></a>
               <a href="three" title=" Title "><img alt=""></a>"#,
        );
        let page = Context::from_html("https://example.test/path/", &html);
        assert_eq!(page.links.len(), 3);
        assert_eq!(page.links[0].text, format!("{prefix}🌱"));
        assert_eq!(page.links[1].text, "A B");
        assert_eq!(page.links[2].text, " Title ");
        assert_eq!(page.images.len(), 2);
        assert_eq!(page.images[0].src, "https://example.test/path/a");
        assert_eq!(page.images[1].src, "https://example.test/path/b");
        assert!(page.images[1].is_lazy_loaded);
    }

    #[test]
    fn content_excludes_chrome() {
        let c = Context::from_html(
            "https://example.com",
            "<body><header>Ignored</header><main>Hello <b>world</b></main><script>ignored</script></body>",
        );
        assert_eq!(c.main_text(), "Hello world");
    }

    #[test]
    fn malformed_table_keeps_metadata_and_separates_raw_and_rendered_links() {
        let mut page = Context::from_html(
            "https://example.test/",
            r#"<title>One &amp; Two</title><base href="/raw/">
               <link rel="canonical" href="/preferred">
               <table><tr><td>First<td><a href="next" rel="NOFOLLOW">Next</a></tr>
               <div id="outside">Moved out of the table</div></table>"#,
        );
        page.rendered_html = Some(r#"<base href="/dom/"><a href="next">Next</a>"#.into());
        assert_eq!(page.document_title().as_deref(), Some("One & Two"));
        assert_eq!(
            page.attr("link[rel=canonical]", "href").as_deref(),
            Some("/preferred")
        );
        assert_eq!(
            page.text("table > tbody > tr > td:nth-child(2) > a"),
            "Next"
        );
        assert_eq!(page.count("body > #outside"), 1);
        assert_eq!(
            page.raw_discovery_links().collect::<Vec<_>>(),
            [(Url::parse("https://example.test/raw/next").unwrap(), true)]
        );
        assert_eq!(
            page.rendered_discovery_links().unwrap(),
            [(Url::parse("https://example.test/dom/next").unwrap(), false)]
        );
    }

    #[test]
    fn raw_discovery_links_resolve_against_the_first_base_at_the_final_response_url() {
        let mut context = Context::from_html(
            "https://example.com/start",
            r#"<base href="../static/"><base href="/later/">
                <a href="item#section" rel="ugc NOFOLLOW">Article</a>
                <a href="mailto:team@example.com">Contact</a>
                <a href="https://elsewhere.test/item">Different host</a>"#,
        );
        context.redirect_chain = vec![json!({"url":"https://example.com/final/nested/page"})];

        assert_eq!(
            context.raw_discovery_links().collect::<Vec<_>>(),
            [(
                Url::parse("https://example.com/final/static/item#section").unwrap(),
                true,
            )]
        );
    }

    #[test]
    fn rendered_discovery_uses_the_captured_base_and_rejects_error_documents() {
        let mut context = Context::from_html("https://example.com/start", "");
        context.rendered_html = Some(
            r##"<base href="/serialized-base/"><a href="item">Article</a>
                <a href="#">Empty fragment</a><a href="">Empty address</a>
                <a href="https://elsewhere.test/item">Different host</a>"##
                .into(),
        );
        context.render_diagnostics = Some(json!({
            "documentUrl": "https://example.com/history/page",
            "documentBaseUrl": "https://example.com/runtime-base/",
            "documentStatus": 200,
        }));

        assert_eq!(
            context.rendered_discovery_links().unwrap(),
            [(
                Url::parse("https://example.com/runtime-base/item").unwrap(),
                false,
            )]
        );

        let mut diagnostics = context.render_diagnostics.take().unwrap();
        diagnostics["documentStatus"] = json!(404);
        context.render_diagnostics = Some(diagnostics.clone());
        assert!(context.rendered_discovery_links().is_none());

        diagnostics["documentStatus"] = json!(200);
        for url in [
            "chrome-error://chromewebdata/",
            "https://elsewhere.test/page",
        ] {
            diagnostics["documentUrl"] = json!(url);
            context.render_diagnostics = Some(diagnostics.clone());
            assert!(context.rendered_discovery_links().is_none());
        }

        context.render_diagnostics = None;
        assert_eq!(
            context.rendered_discovery_links().unwrap(),
            [(
                Url::parse("https://example.com/serialized-base/item").unwrap(),
                false,
            )]
        );
        context.rendered_html = Some("<main>Rendered without anchors</main>".into());
        assert_eq!(context.rendered_discovery_links(), Some(Vec::new()));
    }

    #[test]
    fn reject_unsafe_urls() {
        assert!(validate_url("file:///etc/passwd").is_err());
        assert!(validate_url("https://user:pass@example.com").is_err());
    }
    #[test]
    fn private_ranges() {
        for s in [
            "127.0.0.1",
            "169.254.169.254",
            "10.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(private_ip(s.parse().unwrap()));
        }
        assert!(!private_ip("8.8.8.8".parse().unwrap()));
    }
}

#[cfg(test)]
mod crawl_record_tests {
    use super::*;

    #[test]
    fn crawl_record_indexes_respect_first_match_inventory_and_normalization() {
        let url = "https://example.test/article";
        let mut context = Context::from_html(url, "");
        context.site_pages = Arc::new(vec![
            json!({"url":42,"record":"missing URL"}),
            json!({"url":format!("{url}?utm_source=first"),"record":"first normalized"}),
            json!({"url":url,"record":"first exact"}),
            json!({"url":url,"record":"second exact"}),
        ]);
        context.crawl_links = Some(Arc::new(crate::rules::group1::CrawlLinksCache::new(
            &context.site_pages,
        )));
        let exact = |context: &Context| context.exact_crawl_record().unwrap()["record"].clone();
        let normalized = |context: &Context| {
            let key = context.normalize_site_url(context.url.as_str());
            context.normalized_crawl_record(&key).unwrap()["record"].clone()
        };
        assert_eq!(exact(&context), "first exact");
        assert_eq!(normalized(&context), "first normalized");
        assert!(context.normalized_crawl_record("missing").is_none());

        context.url_filter_options.allow_query_params = vec!["utm_source".into()];
        assert_eq!(normalized(&context), "first exact");
        context.url_filter_options.allow_query_params.clear();
        let drop_prefixes = std::mem::take(&mut context.url_filter_options.drop_query_prefixes);
        assert_eq!(normalized(&context), "first exact");
        context.url_filter_options.drop_query_prefixes = drop_prefixes;
        assert_eq!(normalized(&context), "first normalized");

        Arc::make_mut(&mut context.site_pages).reverse();
        assert_eq!(exact(&context), "second exact");
        assert_eq!(normalized(&context), "second exact");
        context.url.set_path("/missing");
        assert!(context.exact_crawl_record().is_none());
    }
}

#[cfg(test)]
mod transport_audit_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn embedded_private_addresses_cannot_escape_policy() {
        for s in [
            "64:ff9b::a00:1",
            "64:ff9b:1::1",
            "::a00:1",
            "::ffff:0:a00:1",
            "2002:0a00:0001::",
            "198.18.0.1",
            "192.0.0.192",
        ] {
            assert!(private_ip(s.parse().unwrap()), "{s}");
        }
        assert!(!private_ip("64:ff9b::808:808".parse().unwrap()));
    }
    #[test]
    fn decoding_limits_compression_layers_before_reading_the_body() {
        let mut bytes = b"hello".to_vec();
        for _ in 0..5 {
            let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            gzip.write_all(&bytes).unwrap();
            bytes = gzip.finish().unwrap();
        }
        assert_eq!(
            decode_body(bytes, "gzip, Identity, gzip, x-gzip, gzip, GZIP").unwrap(),
            b"hello"
        );
        let error = decode_body(Vec::new(), "gzip, gzip, gzip, gzip, gzip, deflate").unwrap_err();
        assert!(error.to_string().contains("limit of 5 compression layers"));
    }
    #[test]
    fn decoding_is_bounded_and_keeps_supported_codings() {
        let original = b"<p>compressed content</p>";
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(original).unwrap();
        assert_eq!(
            decode_body(gzip.finish().unwrap(), "gzip").unwrap(),
            original
        );
        let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        zlib.write_all(original).unwrap();
        assert_eq!(
            decode_body(zlib.finish().unwrap(), "deflate").unwrap(),
            original
        );
        let mut raw =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        raw.write_all(original).unwrap();
        assert_eq!(
            decode_body(raw.finish().unwrap(), "deflate").unwrap(),
            original
        );
        let mut br = Vec::new();
        {
            let mut writer = brotli::CompressorWriter::new(&mut br, 4096, 5, 22);
            writer.write_all(original).unwrap();
        }
        assert_eq!(decode_body(br, "br").unwrap(), original);
        let mut bomb = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        bomb.write_all(&vec![b'a'; MAX_BODY_BYTES + 1]).unwrap();
        assert!(
            decode_body(bomb.finish().unwrap(), "gzip")
                .unwrap_err()
                .to_string()
                .contains("10485760 byte")
        );
        assert!(decode_body(b"bad stream".to_vec(), "gzip").is_err());
    }
    #[test]
    fn compressed_fetch_preserves_wire_evidence_and_cache_ignores_fragments() {
        let html = b"<html><body><p>Compressed response fixture</p></body></html>";
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(html).unwrap();
        let body = gzip.finish().unwrap();
        let wire_len = body.len();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let target = format!("http://{}/fixture", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 8192];
            assert!(stream.read(&mut request).unwrap() > 0);
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nSet-Cookie: sid=PRIVATE_VALUE; HttpOnly; SameSite=Lax\r\nSet-Cookie: pref=another; Expires=Wed, 09 Jun 2027 10:18:14 GMT\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            stream.write_all(&body).unwrap();
        });
        let url = Url::parse(&target).unwrap();
        let fetcher = Fetcher::new(&url, 1000);
        let page = fetcher.fetch(&target).unwrap();
        worker.join().unwrap();
        assert_eq!(page.bytes, html);
        assert_eq!(page.header("Content-Encoding"), Some("gzip"));
        assert_eq!(
            page.header("content-length")
                .unwrap()
                .parse::<usize>()
                .unwrap(),
            wire_len
        );
        assert_eq!(
            fetcher.fetch(&format!("{target}#section")).unwrap().bytes,
            html
        );
        let c = Context::from_page(page, fetcher);
        let cookies = c.cookies.as_ref().unwrap();
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies[0]["name"], "sid");
        assert_eq!(cookies[1]["expires"], "Wed, 09 Jun 2027 10:18:14 GMT");
        assert!(
            !serde_json::to_string(cookies)
                .unwrap()
                .contains("PRIVATE_VALUE")
        );
    }
    #[test]
    fn redirect_hops_reject_credentials_and_non_http_targets() {
        for location in [
            "http://user:password@127.0.0.1/secret",
            "file:///etc/passwd",
        ] {
            let location = location.to_string();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let target = format!("http://{}/redirect", listener.local_addr().unwrap());
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 8192];
                assert!(stream.read(&mut request).unwrap() > 0);
                write!(stream,"HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            });
            assert!(
                Fetcher::new(&Url::parse(&target).unwrap(), 1000)
                    .fetch(&target)
                    .is_err()
            );
            worker.join().unwrap();
        }
    }
    #[test]
    fn parsed_links_preserve_schemes_and_match_nofollow_tokens() {
        let c = Context::from_html(
            "https://example.com/",
            "<body class='nav'><div role='navigation'><a href='ftp://files.example.com/pub' rel='nofollowed'>Download</a><a href='/guide' rel='ugc NOFOLLOW'>Guide</a></div><a href='mailto:person@example.com'>Email</a><a href='javascript:alert(1)'>Action</a><main>Article</main></body>",
        );
        assert_eq!(c.links.len(), 2);
        assert_eq!(c.links[0].href, "ftp://files.example.com/pub");
        assert!(!c.links[0].is_no_follow);
        assert!(c.links[0].in_chrome);
        assert_eq!(c.links[1].href, "https://example.com/guide");
        assert!(c.links[1].is_no_follow);
        assert!(c.links[1].in_chrome);
        assert_eq!(c.main_text(), "EmailActionArticle");
        assert_eq!(c.main_text_with_block_boundaries(), "EmailAction Article");
    }
}

#[cfg(test)]
mod status_probe_tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    #[test]
    fn head_failure_is_confirmed_without_downloading_and_page_cache_is_separate() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let target = format!("http://{}/asset", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for (index, expected) in ["HEAD", "GET", "GET"].into_iter().enumerate() {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 8192];
                let n = stream.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                assert!(request.starts_with(expected));
                if expected == "HEAD" {
                    stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else if index == 1 {
                    // Status probes must not download this deliberately incomplete body.
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 1000000000\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\nfixture").unwrap();
                }
            }
        });
        let f = Fetcher::new(&Url::parse(&target).unwrap(), 1000);
        let status = f.fetch_status(&target).unwrap();
        assert_eq!(status.status, 200);
        assert!(status.bytes.is_empty());
        assert_eq!(f.fetch(&target).unwrap().bytes, b"fixture");
        worker.join().unwrap();
    }
    #[test]
    fn cancellation_stops_cache_and_reader_work() {
        let cancel = Arc::new(AtomicBool::new(true));
        let f = Fetcher::new(&Url::parse("http://127.0.0.1:1/").unwrap(), 1000)
            .with_cancel(cancel.clone());
        assert!(
            f.fetch("http://127.0.0.1:1/")
                .unwrap_err()
                .to_string()
                .contains("aborted")
        );
    }
}

#[cfg(test)]
mod whitespace_regressions {
    use super::*;
    #[test]
    fn normalized_text_does_not_retain_outer_padding() {
        let padding = "\u{feff} \t".repeat(8192);
        assert_eq!(normalize_whitespace(&padding).capacity(), 0);
        let text = normalize_whitespace(&format!("{padding}عنوان  صفحه{padding}"));
        assert_eq!(text, "عنوان صفحه");
        assert!(text.capacity() < padding.len());
    }

    #[test]
    fn whitespace_matches_javascript_including_bom_but_not_next_line() {
        assert_eq!(
            normalize_whitespace("\u{0085}alpha\u{FEFF}beta\u{00A0} gamma\u{2028}"),
            "\u{0085}alpha beta gamma"
        );
        assert_eq!(normalize_whitespace("\u{FEFF}\t  "), "");
    }
}
