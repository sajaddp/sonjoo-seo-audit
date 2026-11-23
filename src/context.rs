//! Parsed page and a per-audit, bounded HTTP cache. Requests pin DNS and validate every redirect.
use anyhow::{anyhow, bail, Context as _, Result};
use reqwest::blocking::Client;
use scraper::{ElementRef, Html, Selector};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    net::{IpAddr, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone, Debug)]
pub struct LinkInfo {
    pub href: String,
    pub text: String,
    pub is_internal: bool,
    pub is_no_follow: bool,
    pub in_chrome: bool,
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
#[derive(Clone, Debug)]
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
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}
#[derive(Clone)]
pub struct Fetcher {
    pub timeout_ms: u64,
    pinned_host: String,
    pinned_ips: Vec<IpAddr>,
    cache: Arc<Mutex<HashMap<String, Result<FetchedPage, String>>>>,
    cancel: Arc<AtomicBool>,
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
fn read_capped_checked(mut reader: impl Read, cancel: Option<&AtomicBool>) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 65536];
    loop {
        check_cancellation(cancel)?;
        let count = reader.read(&mut buffer)?;
        check_cancellation(cancel)?;
        if count == 0 {
            return Ok(bytes);
        }
        if bytes.len() + count > MAX_BODY_BYTES {
            bail!("Response exceeded 10 MiB limit");
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
}
/// Retain wire headers while bounding both transfer size and every decoded layer.
#[cfg(test)]
fn decode_body(bytes: Vec<u8>, encoding: &str) -> Result<Vec<u8>> {
    decode_body_checked(bytes, encoding, None)
}
fn decode_body_checked(
    mut bytes: Vec<u8>,
    encoding: &str,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<u8>> {
    for coding in encoding
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .rev()
    {
        bytes = match coding.to_ascii_lowercase().as_str() {
            "identity" => bytes,
            "gzip" | "x-gzip" => {
                read_capped_checked(flate2::read::MultiGzDecoder::new(bytes.as_slice()), cancel)?
            }
            "br" => read_capped_checked(brotli::Decompressor::new(bytes.as_slice(), 4096), cancel)?,
            "deflate" => {
                read_capped_checked(flate2::read::ZlibDecoder::new(bytes.as_slice()), cancel)
                    .or_else(|_| {
                        read_capped_checked(
                            flate2::read::DeflateDecoder::new(bytes.as_slice()),
                            cancel,
                        )
                    })?
            }
            other => bail!("Unsupported content encoding: {other}"),
        };
    }
    Ok(bytes)
}

fn addresses(url: &Url) -> Result<Vec<std::net::SocketAddr>> {
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("URL has no host"))?
        .trim_matches(['[', ']']);
    (host, url.port_or_known_default().unwrap_or(80))
        .to_socket_addrs()
        .map(|a| a.collect())
        .context("DNS lookup failed")
}
pub fn validate_url(input: &str) -> Result<Url> {
    let u = Url::parse(input).context("Invalid URL; use an absolute http:// or https:// URL")?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        bail!("URL must use http or https");
    }
    if !u.username().is_empty() || u.password().is_some() {
        bail!("Credentials in URLs are not supported");
    }
    if input.len() > 2048 {
        bail!("URL exceeds 2048 characters");
    }
    Ok(u)
}
impl Fetcher {
    pub fn new(target: &Url, timeout_ms: u64) -> Self {
        let ips = addresses(target)
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.ip())
            .collect::<Vec<_>>();
        let pinned_ips = if !ips.is_empty() && ips.iter().all(|i| private_ip(*i)) {
            ips
        } else {
            vec![]
        };
        Self {
            timeout_ms,
            pinned_host: target.host_str().unwrap_or("").to_string(),
            pinned_ips,
            cache: Arc::new(Mutex::new(HashMap::new())),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = cancel;
        self
    }
    pub fn fetch(&self, input: &str) -> Result<FetchedPage> {
        self.fetch_headers(input, &[])
    }
    pub fn fetch_headers(&self, input: &str, extra: &[(&str, &str)]) -> Result<FetchedPage> {
        self.cached_request(input, extra, false, true, true)
    }
    pub fn fetch_raw_head(&self, input: &str) -> Result<FetchedPage> {
        self.cached_request(input, &[], true, false, false)
    }
    /// A status probe uses HEAD first; only an unsuccessful HEAD is confirmed with GET.
    /// Both paths discard the body, independently of cached page-body requests.
    pub fn fetch_status(&self, input: &str) -> Result<FetchedPage> {
        let head = self.cached_request(input, &[], true, true, false);
        if head.as_ref().is_ok_and(|p| p.status != 0 && p.status < 400) {
            return head;
        }
        self.cached_request(input, &[], false, true, false).or(head)
    }
    fn cached_request(
        &self,
        input: &str,
        extra: &[(&str, &str)],
        head: bool,
        follow: bool,
        read_body: bool,
    ) -> Result<FetchedPage> {
        check_cancellation(Some(&self.cancel))?;
        let mut canonical = validate_url(input)?;
        canonical.set_fragment(None);
        let input = canonical.as_str();
        let key = format!("{input}{extra:?}{head}{follow}{read_body}");
        if let Some(v) = self
            .cache
            .lock()
            .map_err(|_| anyhow!("HTTP cache poisoned"))?
            .get(&key)
        {
            return v.clone().map_err(|e| anyhow!(e));
        }
        if self
            .cache
            .lock()
            .map_err(|_| anyhow!("HTTP cache poisoned"))?
            .len()
            >= 512
        {
            bail!("Per-audit request budget exhausted");
        }
        let out = self.request(input, extra, head, follow, read_body);
        self.cache
            .lock()
            .map_err(|_| anyhow!("HTTP cache poisoned"))?
            .insert(key, out.as_ref().cloned().map_err(|e| e.to_string()));
        out
    }
    fn request(
        &self,
        input: &str,
        extra: &[(&str, &str)],
        head: bool,
        follow: bool,
        read_body: bool,
    ) -> Result<FetchedPage> {
        let mut url = validate_url(input)?;
        url.set_fragment(None);
        let start = Instant::now();
        let mut chain = vec![];
        for _ in 0..=20 {
            check_cancellation(Some(&self.cancel))?;
            let addr = addresses(&url)?;
            if addr.is_empty() {
                bail!("DNS returned no addresses");
            }
            let pinned =
                url.host_str() == Some(self.pinned_host.as_str()) && !self.pinned_ips.is_empty();
            if addr
                .iter()
                .any(|a| private_ip(a.ip()) && !(pinned && self.pinned_ips.contains(&a.ip())))
            {
                bail!("private-address: destination is not the pinned audit target");
            }
            let remaining = Duration::from_millis(self.timeout_ms)
                .checked_sub(start.elapsed())
                .filter(|d| !d.is_zero())
                .ok_or_else(|| anyhow!("Request timed out after {} ms", self.timeout_ms))?;
            let client = Client::builder()
                .no_proxy()
                .gzip(false)
                .brotli(false)
                .deflate(false)
                .timeout(remaining)
                .redirect(reqwest::redirect::Policy::none())
                .resolve_to_addrs(url.host_str().unwrap(), &addr)
                .user_agent("SEOmatorBot/3.0 (+https://github.com/seo-skills/seo-audit-skill)")
                .build()?;
            let mut request = if head {
                client.head(url.clone())
            } else {
                client.get(url.clone())
            };
            request = request
                .header(
                    "Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                )
                .header("Accept-Language", "en-US,en;q=0.5")
                .header("Accept-Encoding", "gzip, deflate, br");
            for (k, v) in extra {
                request = request.header(*k, *v);
            }
            check_cancellation(Some(&self.cancel))?;
            let response = request.send()?;
            check_cancellation(Some(&self.cancel))?;
            let status = response.status().as_u16();
            if follow && matches!(status, 301 | 302 | 303 | 307 | 308) {
                if let Some(loc) = response.headers().get("location") {
                    let next = validate_url(url.join(loc.to_str()?)?.as_str())?;
                    chain.push(json!({"url":url.as_str(),"statusCode":status}));
                    if chain.iter().any(|h| h["url"] == next.as_str()) {
                        bail!("Redirect loop");
                    }
                    url = next;
                    continue;
                }
            }
            let mut headers = HashMap::new();
            for (k, v) in response.headers() {
                headers
                    .entry(k.as_str().to_owned())
                    .and_modify(|s: &mut String| {
                        s.push_str(if k.as_str() == "set-cookie" {
                            "\n"
                        } else {
                            ", "
                        });
                        s.push_str(v.to_str().unwrap_or(""));
                    })
                    .or_insert_with(|| v.to_str().unwrap_or("").to_owned());
            }
            // Fetch timing ends at response headers, as in upstream fetchPage.
            let response_time_ms = start.elapsed().as_secs_f64().mul_add(1000.0, 0.0).round();
            let bytes = if read_body {
                let wire_bytes = read_capped_checked(response, Some(&self.cancel))?;
                decode_body_checked(
                    wire_bytes,
                    headers
                        .get("content-encoding")
                        .map(String::as_str)
                        .unwrap_or(""),
                    Some(&self.cancel),
                )?
            } else {
                Vec::new()
            };
            chain.push(json!({"url":url.as_str(),"statusCode":status}));
            return Ok(FetchedPage {
                url,
                html: String::from_utf8_lossy(&bytes).into_owned(),
                bytes,
                headers,
                status,
                response_time_ms,
                redirect_chain: chain,
            });
        }
        bail!("Too many redirects")
    }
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

pub struct Context {
    pub url: Url,
    pub html: String,
    pub document: Html,
    pub headers: HashMap<String, String>,
    pub status: u16,
    pub response_time_ms: f64,
    pub links: Vec<LinkInfo>,
    pub images: Vec<ImageInfo>,
    pub robots_txt: Option<String>,
    pub sitemap_content: Option<String>,
    pub sitemap_urls: Vec<String>,
    pub redirect_chain: Vec<Value>,
    pub site_pages: Vec<Value>,
    pub rendered_html: Option<String>,
    pub mobile_html: Option<String>,
    pub cwv: Option<Value>,
    pub coverage: Option<Value>,
    pub assets: Option<Vec<Value>>,
    pub probes: Option<Value>,
    pub cookies: Option<Vec<Value>>,
    pub render_diagnostics: Option<Value>,
    pub sitemap_entries: Vec<Value>,
    pub sitemap_documents: Vec<Value>,
    pub fetcher: Fetcher,
}
impl Context {
    pub fn from_html(url: &str, html: &str) -> Self {
        let url = Url::parse(url).expect("test URL must parse");
        let fetcher = Fetcher::new(&url, 30000);
        Self::from_page(
            FetchedPage {
                url,
                html: html.into(),
                bytes: html.as_bytes().into(),
                headers: HashMap::new(),
                status: 200,
                response_time_ms: 0.,
                redirect_chain: vec![],
            },
            fetcher,
        )
    }
    pub fn from_page(p: FetchedPage, fetcher: Fetcher) -> Self {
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
            sitemap_content: None,
            sitemap_urls: vec![],
            redirect_chain: p.redirect_chain,
            site_pages: vec![],
            rendered_html: None,
            mobile_html: None,
            cwv: None,
            coverage: None,
            assets: None,
            probes: None,
            cookies: Some(vec![]),
            render_diagnostics: None,
            sitemap_entries: vec![],
            sitemap_documents: vec![],
            fetcher,
        };
        ctx.links = ctx
            .select("a[href]")
            .into_iter()
            .filter_map(|e| {
                let href = e.value().attr("href")?;
                if href.is_empty() || href == "#" {
                    return None;
                }
                let u = ctx.url.join(href).ok()?;
                if ["javascript", "mailto", "tel", "data"].contains(&u.scheme()) {
                    return None;
                }
                Some(LinkInfo {
                    is_internal: u.host_str() == ctx.url.host_str(),
                    href: u.to_string(),
                    text: {
                        let text = e.text().collect::<String>();
                        let text = if text.trim().is_empty() {
                            e.value().attr("title").unwrap_or("")
                        } else {
                            text.trim()
                        };
                        text.chars().take(200).collect()
                    },
                    is_no_follow: e
                        .value()
                        .attr("rel")
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains("nofollow"),
                    in_chrome: e.ancestors().filter_map(ElementRef::wrap).any(|a| {
                        matches!(a.value().name(), "nav" | "header" | "footer")
                            || matches!(
                                a.value().attr("role"),
                                Some("navigation" | "banner" | "contentinfo")
                            )
                    }),
                })
            })
            .collect();
        ctx.cookies = Some(
            ctx.headers
                .get("set-cookie")
                .map(|s| s.lines().filter_map(parse_cookie).collect())
                .unwrap_or_default(),
        );
        ctx.images = ctx
            .select("img")
            .into_iter()
            .filter_map(|e| {
                let src = e
                    .value()
                    .attr("src")
                    .filter(|s| !s.is_empty())
                    .or_else(|| e.value().attr("data-src"))
                    .unwrap_or("");
                if src.is_empty() || src.starts_with("data:") {
                    return None;
                }
                Some(ImageInfo {
                    src: ctx
                        .url
                        .join(src)
                        .map(|u| u.to_string())
                        .unwrap_or_else(|_| src.into()),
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
    pub fn select(&self, s: &str) -> Vec<ElementRef<'_>> {
        Selector::parse(s)
            .map(|s| self.document.select(&s).collect())
            .unwrap_or_default()
    }
    pub fn text(&self, s: &str) -> String {
        self.select(s)
            .first()
            .map(|e| e.text().collect::<String>().trim().into())
            .unwrap_or_default()
    }
    pub fn attr(&self, s: &str, n: &str) -> Option<String> {
        self.select(s)
            .first()
            .and_then(|e| e.value().attr(n))
            .map(str::to_owned)
    }
    pub fn count(&self, s: &str) -> usize {
        self.select(s).len()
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
        self.visible_text(false)
    }
    pub fn main_text(&self) -> String {
        self.visible_text(true)
    }
    fn visible_text(&self, main: bool) -> String {
        let exclusions = if main {
            "script,style,noscript,nav,footer,header,aside,[role=navigation],[role=banner],[role=contentinfo],[aria-hidden=true],.nav,.navigation,.footer,.header,.sidebar"
        } else {
            "script,style,noscript,template:not([shadowrootmode])"
        };
        let selector = Selector::parse(exclusions).unwrap();
        let mut out = String::new();
        for body in self.select("body") {
            for n in body.descendants() {
                if let Some(t) = n.value().as_text() {
                    if n.ancestors()
                        .filter_map(ElementRef::wrap)
                        .any(|e| e.value().name() != "body" && selector.matches(&e))
                    {
                        continue;
                    }
                    out.push_str(t);
                }
            }
        }
        if main {
            out.trim().to_string()
        } else {
            out.split_whitespace().collect::<Vec<_>>().join(" ")
        }
    }
    pub fn fetch_raw_head(&self, u: &str) -> Result<FetchedPage> {
        self.fetcher.fetch_raw_head(u)
    }
    pub fn fetch_status(&self, u: &str) -> Result<FetchedPage> {
        self.fetcher.fetch_status(u)
    }
    pub fn fetch_url(&self, u: &str) -> Result<FetchedPage> {
        self.fetcher.fetch(u)
    }
    pub fn fetch_url_with_headers(&self, u: &str, h: &[(&str, &str)]) -> Result<FetchedPage> {
        self.fetcher.fetch_headers(u, h)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn content_excludes_chrome() {
        let c=Context::from_html("https://example.com","<body><header>Ignored</header><main>Hello <b>world</b></main><script>ignored</script></body>");
        assert_eq!(c.main_text(), "Hello world");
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
mod transport_audit_tests {
    use super::*;
    use std::io::Write;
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
        assert!(decode_body(bomb.finish().unwrap(), "gzip")
            .unwrap_err()
            .to_string()
            .contains("10 MiB"));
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
        assert!(!serde_json::to_string(cookies)
            .unwrap()
            .contains("PRIVATE_VALUE"));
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
            assert!(Fetcher::new(&Url::parse(&target).unwrap(), 1000)
                .fetch(&target)
                .is_err());
            worker.join().unwrap();
        }
    }
    #[test]
    fn parsed_links_match_reference_schemes_nofollow_and_chrome_roles() {
        let c=Context::from_html("https://example.com/","<body class='nav'><div role='navigation'><a href='ftp://files.example.com/pub' rel='nofollowed'>Download</a></div><a href='mailto:person@example.com'>Email</a><a href='javascript:alert(1)'>Action</a><main>Article</main></body>");
        assert_eq!(c.links.len(), 1);
        assert_eq!(c.links[0].href, "ftp://files.example.com/pub");
        assert!(c.links[0].is_no_follow);
        assert!(c.links[0].in_chrome);
        // Upstream removes matching descendants from a cloned body; not the body itself.
        assert_eq!(c.main_text(), "EmailActionArticle");
    }
}

#[cfg(test)]
mod status_probe_tests {
    use super::*;
    use std::{io::Write, net::TcpListener};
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
        assert!(f
            .fetch("http://127.0.0.1:1/")
            .unwrap_err()
            .to_string()
            .contains("aborted"));
        assert!(read_capped_checked(b"fixture".as_slice(), Some(&cancel))
            .unwrap_err()
            .to_string()
            .contains("aborted"));
        struct CancelDuringRead(Arc<AtomicBool>);
        impl Read for CancelDuringRead {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                self.0.store(true, Ordering::Relaxed);
                b[0] = b'a';
                Ok(1)
            }
        }
        cancel.store(false, Ordering::Relaxed);
        assert!(
            read_capped_checked(CancelDuringRead(cancel.clone()), Some(&cancel))
                .unwrap_err()
                .to_string()
                .contains("aborted")
        );
    }
}
