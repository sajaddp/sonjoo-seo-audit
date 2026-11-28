//! Queue crawler matching the pinned reference's discovery, retry, robots and coverage behavior.
use crate::{
    browser::BrowserResult,
    context::{parse_retry_after, Context, FetchedPage, Fetcher, RequestOptions},
    crawl_store::CrawlJournal,
    sitemap::{self, SitemapResult},
    url_filter::{UrlFilter, UrlFilterOptions},
};
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
pub const MAX_RATE_LIMIT_RETRIES: usize = 3;
pub const HOST_FAILURE_LIMIT: usize = 10;
pub const MAX_CRAWL_DELAY_MS: u64 = 10000;
#[derive(Clone, Debug)]
pub struct CrawlOptions {
    pub max_pages: usize,
    pub concurrency: usize,
    pub timeout_ms: u64,
    pub filter: UrlFilterOptions,
    pub respect_robots: bool,
    pub delay_ms: u64,
    pub per_host_delay_ms: u64,
    pub per_host_concurrency: Option<usize>,
    pub respect_crawl_delay: bool,
    pub max_retry_after_ms: u64,
    pub backoff_base_ms: u64,
    pub deadline: Option<Instant>,
    pub user_agent: String,
    pub collect_sitemap: bool,
    pub resume: Option<Value>,
    pub seed_urls: Vec<String>,
}
impl Default for CrawlOptions {
    fn default() -> Self {
        Self {
            max_pages: 10,
            concurrency: 3,
            timeout_ms: 30000,
            filter: Default::default(),
            respect_robots: true,
            delay_ms: 0,
            per_host_delay_ms: 0,
            per_host_concurrency: None,
            respect_crawl_delay: true,
            max_retry_after_ms: 120000,
            backoff_base_ms: 5000,
            deadline: None,
            user_agent: crate::AUDIT_USER_AGENT.into(),
            collect_sitemap: false,
            resume: None,
            seed_urls: vec![],
        }
    }
}
pub struct CrawlOutcome {
    pub pages: Vec<Context>,
    pub errors: Vec<Value>,
    pub records: Vec<Value>,
    pub report: Value,
    pub snapshot: Value,
    pub robots_txt: Option<String>,
    pub sitemap: SitemapResult,
    pub depth_by_url: HashMap<String, usize>,
    pub discovery_sources: HashMap<String, Vec<String>>,
}
pub type PageRenderer<'a> = dyn Fn(&str, &Fetcher) -> Result<BrowserResult> + Sync + 'a;
#[derive(Clone, Debug)]
struct RobotsRule {
    allow: bool,
    pattern: String,
    specificity: usize,
    regex: Regex,
}
#[derive(Clone, Debug, Default)]
struct RobotsGroup {
    agents: Vec<String>,
    rules: Vec<RobotsRule>,
    delay: Option<f64>,
}
#[derive(Clone, Debug, Default)]
pub struct RobotsMatcher {
    rules: Vec<RobotsRule>,
    normalize_paths: bool,
    pub crawl_delay_seconds: Option<f64>,
}

fn robots_path(path: &str) -> String {
    use std::fmt::Write;
    let mut normalized = String::with_capacity(path.len());
    let mut bytes = path.as_bytes();
    while let Some((&byte, tail)) = bytes.split_first() {
        if let Some(value) = (byte == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .filter(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            if value.is_ascii_alphanumeric() || b"-._~".contains(&value) {
                normalized.push(char::from(value));
            } else {
                let _ = write!(normalized, "%{value:02X}");
            }
            bytes = &tail[2..];
        } else {
            if byte.is_ascii_graphic() && byte != b'%' {
                normalized.push(char::from(byte));
            } else {
                let _ = write!(normalized, "%{byte:02X}");
            }
            bytes = tail;
        }
    }
    normalized
}
fn robots_seconds(value: &str) -> Option<f64> {
    if value.is_empty() {
        return Some(0.);
    }
    let lower = value.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            if digits.is_empty() {
                return None;
            }
            let value = digits.chars().try_fold(0f64, |value, digit| {
                digit
                    .to_digit(radix)
                    .map(|digit| value * radix as f64 + digit as f64)
            })?;
            return value.is_finite().then_some(value);
        }
    }
    value.parse::<f64>().ok().filter(|n| n.is_finite())
}
impl RobotsMatcher {
    pub fn new(content: &str, agent: &str) -> Self {
        Self::for_agent(content, agent, false)
    }
    pub(crate) fn for_product(content: &str, product: &str) -> Self {
        Self::for_agent(content, product, true)
    }
    fn for_agent(content: &str, agent: &str, exact: bool) -> Self {
        let mut groups: Vec<RobotsGroup> = vec![];
        let mut accepting = false;
        for raw in content.lines() {
            let line = raw
                .split('#')
                .next()
                .unwrap_or("")
                .trim()
                .trim_start_matches('\u{feff}');
            let Some((field, value)) = line.split_once(':') else {
                continue;
            };
            let field = field.trim().to_ascii_lowercase();
            let value = value.trim();
            if field == "user-agent" {
                if !accepting || groups.is_empty() {
                    groups.push(Default::default())
                }
                accepting = true;
                groups
                    .last_mut()
                    .unwrap()
                    .agents
                    .push(value.to_ascii_lowercase());
            } else if field == "crawl-delay" {
                if let Some(group) = groups.last_mut() {
                    accepting = false;
                    if let Some(seconds) = robots_seconds(value).filter(|n| *n >= 0.) {
                        group.delay = Some(seconds)
                    }
                }
            } else if field == "allow" || field == "disallow" {
                if let Some(group) = groups.last_mut() {
                    accepting = false;
                    if !value.is_empty() {
                        let anchored = value.ends_with('$');
                        let body = if anchored {
                            &value[..value.len() - 1]
                        } else {
                            value
                        };
                        let normalized;
                        let (body, specificity) = if exact {
                            normalized = robots_path(body);
                            let size = normalized.len() - 2 * normalized.matches('%').count();
                            (normalized.as_str(), size + usize::from(anchored))
                        } else {
                            (body, value.encode_utf16().count())
                        };
                        let pattern = format!(
                            "^{}{}",
                            body.split('*')
                                .map(regex::escape)
                                .collect::<Vec<_>>()
                                .join(".*"),
                            if anchored { "$" } else { "" }
                        );
                        if let Ok(regex) = Regex::new(&pattern) {
                            group.rules.push(RobotsRule {
                                allow: field == "allow",
                                pattern: value.into(),
                                specificity,
                                regex,
                            });
                        }
                    }
                }
            }
        }
        let product = Regex::new(r"([A-Za-z][A-Za-z0-9_-]*)/").unwrap();
        let mut tokens = product
            .captures_iter(agent)
            .map(|c| c[1].to_ascii_lowercase())
            .collect::<Vec<_>>();
        if tokens.is_empty() {
            tokens.push(agent.trim().to_ascii_lowercase())
        }
        let mut best = Self {
            normalize_paths: exact,
            ..Self::default()
        };
        let mut length = None;
        for group in &groups {
            for a in &group.agents {
                let n = if a == "*" {
                    Some(0)
                } else if !a.is_empty()
                    && tokens.iter().any(|token| {
                        if exact {
                            token == a
                        } else {
                            token.starts_with(a)
                        }
                    })
                {
                    Some(a.encode_utf16().count())
                } else {
                    None
                };
                if let Some(n) = n {
                    if length.is_none_or(|old| n > old) {
                        best.rules.clone_from(&group.rules);
                        best.crawl_delay_seconds = group.delay;
                        length = Some(n);
                    } else if exact && length == Some(n) {
                        best.rules.extend(group.rules.iter().cloned());
                    }
                }
            }
        }
        best
    }
    pub fn explain(&self, input: &str) -> (bool, Option<String>) {
        let (allowed, pattern) = self.decision(input);
        (
            allowed,
            if allowed {
                None
            } else {
                pattern.map(str::to_owned)
            },
        )
    }
    pub(crate) fn decision(&self, input: &str) -> (bool, Option<&str>) {
        let Ok(url) = Url::parse(input) else {
            return (true, None);
        };
        let mut path = format!(
            "{}{}",
            url.path(),
            url.query().map(|q| format!("?{q}")).unwrap_or_default()
        );
        if self.normalize_paths {
            path = robots_path(&path);
        }
        let mut best = None;
        let mut allowed = true;
        let mut deciding = None;
        for rule in &self.rules {
            let n = rule.specificity;
            if rule.regex.is_match(&path)
                && (best.is_none_or(|old| n > old) || best == Some(n) && rule.allow)
            {
                best = Some(n);
                allowed = rule.allow;
                deciding = Some(rule.pattern.as_str());
            }
        }
        (allowed, deciding)
    }
    pub fn is_allowed(&self, input: &str) -> bool {
        self.explain(input).0
    }
}
#[derive(Default)]
struct HostState {
    active: usize,
    consecutive_failures: usize,
    consecutive_backoffs: usize,
    extra_delay_ms: u64,
    abandoned: bool,
    rate_limited_pages: usize,
    last_retry_after_s: Option<u64>,
}
struct Pacing {
    next_global: Instant,
    next_host: HashMap<String, Instant>,
    paused: HashMap<String, Instant>,
    last_global: Option<Instant>,
    last_host: HashMap<String, Instant>,
}
enum Event {
    Started(String),
    Finished(
        String,
        Box<Result<FetchedPage>>,
        Option<Box<Result<BrowserResult>>>,
    ),
    Deadline(String),
}
fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn host(input: &str) -> String {
    Url::parse(input)
        .map(|url| url.authority().into())
        .unwrap_or_default()
}
fn stopped(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("aborted: Audit cancelled")
    }
    Ok(())
}
fn eligible_resource(input: &str, hostname: &str) -> bool {
    Url::parse(input).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str() == Some(hostname)
            && ![
                ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".zip", ".rar", ".tar",
                ".gz", ".jpg", ".jpeg", ".png", ".gif", ".svg", ".webp", ".ico", ".mp3", ".mp4",
                ".avi", ".mov", ".wmv", ".css", ".js", ".json", ".xml",
            ]
            .iter()
            .any(|extension| url.path().to_ascii_lowercase().ends_with(extension))
    })
}
fn source(sources: &mut HashMap<String, Vec<String>>, url: &str, kind: &str) {
    let known = sources.entry(url.into()).or_default();
    if !known.iter().any(|s| s == kind) {
        known.push(kind.into());
    }
}
struct Discovery<'a> {
    hostname: &'a str,
    filter: &'a UrlFilter,
    robots: Option<&'a RobotsMatcher>,
    visited: &'a mut HashSet<String>,
    queue: &'a mut VecDeque<String>,
    depth: &'a mut HashMap<String, usize>,
    sources: &'a mut HashMap<String, Vec<String>>,
}
impl Discovery<'_> {
    fn discover(self, context: &Context) {
        let Self {
            hostname,
            filter,
            robots,
            visited,
            queue,
            depth,
            sources,
        } = self;
        let parent = *depth
            .get(&filter.normalize_url(context.url.as_str()))
            .unwrap_or(&0);
        for link in &context.links {
            if !link.is_internal {
                continue;
            }
            let normalized = filter.normalize_url(&link.href);
            if !eligible_resource(&normalized, hostname) {
                continue;
            }
            source(sources, &normalized, "link");
            if link.is_no_follow
                || visited.contains(&normalized)
                || !filter.should_crawl(&normalized)
                || robots.is_some_and(|r| !r.is_allowed(&normalized))
            {
                continue;
            }
            visited.insert(normalized.clone());
            depth.insert(normalized.clone(), parent + 1);
            queue.push_back(normalized);
        }
        if let Some(href) = context.attr("link[rel=\"canonical\"]", "href") {
            if let Ok(url) = context.document_url().join(&href) {
                let normalized = filter.normalize_url(url.as_str());
                if eligible_resource(&normalized, hostname) {
                    source(sources, &normalized, "canonical");
                    if !visited.contains(&normalized)
                        && filter.should_crawl(&normalized)
                        && robots.is_none_or(|r| r.is_allowed(&normalized))
                    {
                        visited.insert(normalized.clone());
                        depth.insert(normalized.clone(), parent);
                        queue.push_back(normalized);
                    }
                }
            }
        }
        for hop in context.redirect_chain.iter().skip(1) {
            if let Some(raw) = hop["url"].as_str() {
                if let Ok(url) = Url::parse(raw) {
                    if matches!(url.scheme(), "http" | "https") && url.host_str() == Some(hostname)
                    {
                        source(sources, &filter.normalize_url(raw), "redirect");
                    }
                }
            }
        }
    }
}
struct CrawlCounts {
    pages: usize,
    records: usize,
    queue: usize,
    active: usize,
    visited: usize,
    max: usize,
}
fn progress(callback: &mut impl FnMut(Value), counts: CrawlCounts, url: &str, done: bool) {
    let CrawlCounts {
        pages,
        records,
        queue,
        active,
        visited,
        max,
    } = counts;
    callback(
        json!({"phase":"crawling","crawl":{"crawled":pages,"total":records.max((records+queue+active).min(max)),"currentUrl":url,"discovered":visited,"maxPages":max,"done":done}}),
    );
}
fn wait_turn(
    until: Instant,
    pacing: &Mutex<Pacing>,
    host: &str,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    global_delay_ms: u64,
    host_delay_ms: u64,
) -> Result<Option<Instant>> {
    loop {
        stopped(cancel)?;
        let now = Instant::now();
        if deadline.is_some_and(|d| now >= d) {
            return Ok(None);
        }
        let mut pacing = pacing
            .lock()
            .map_err(|_| anyhow!("Crawl pacing poisoned"))?;
        let mut allowed = until.max(pacing.paused.get(host).copied().unwrap_or(until));
        if let Some(last) = pacing.last_global {
            allowed = allowed.max(last + Duration::from_millis(global_delay_ms));
        }
        if let Some(last) = pacing.last_host.get(host) {
            allowed = allowed.max(*last + Duration::from_millis(host_delay_ms));
        }
        if now >= allowed {
            pacing.last_global = Some(now);
            pacing.last_host.insert(host.into(), now);
            return Ok(Some(now));
        }
        drop(pacing);
        std::thread::sleep((allowed - now).min(Duration::from_millis(20)));
    }
}
#[derive(Clone, Default)]
struct RobotsResource {
    body: Option<String>,
    status: Option<u16>,
}

fn load_robots(fetcher: &Fetcher, start: &Url, timeout_ms: u64) -> Result<RobotsResource> {
    match fetcher.request(
        start.join("/robots.txt")?.as_str(),
        RequestOptions {
            timeout_ms: Some(timeout_ms),
            retry_rate_limits: false,
            scheduled: false,
            ..Default::default()
        },
    ) {
        Ok(page) => Ok(RobotsResource {
            body: (200..300).contains(&page.status).then_some(page.html),
            status: Some(page.status),
        }),
        Err(error) if fetcher.cancelled() => Err(error),
        Err(_) => Ok(RobotsResource::default()),
    }
}
fn apply_crawl_delay(
    options: &CrawlOptions,
    robots: Option<&RobotsMatcher>,
    start: &Url,
    report: &mut Value,
    callback: &mut impl FnMut(Value),
) -> u64 {
    report["crawlDelay"] = Value::Null;
    let Some(seconds) = robots
        .filter(|_| options.respect_crawl_delay)
        .and_then(|r| r.crawl_delay_seconds)
        .filter(|s| *s > 0.)
    else {
        return 0;
    };
    let requested = (seconds * 1000.).round() as u64;
    let delay = requested.min(MAX_CRAWL_DELAY_MS);
    report["crawlDelay"] = json!({"host":host(start.as_str()),"delayMs":delay,"requestedMs":requested,"capped":requested>delay,"projectedMs":delay.max(options.per_host_delay_ms)*options.max_pages.saturating_sub(1)as u64});
    callback(json!({"event":"crawl-delay","notice":report["crawlDelay"]}));
    delay
}
pub fn rate_limited_message(host: &str, status: u16, last: Option<u64>) -> String {
    let wait = last
        .map(|s| format!("; it last asked to wait {s} s"))
        .unwrap_or_default();
    if status == 503 {
        format!("{host} answered 503 Service Unavailable to all 4 requests{wait}. The site may be down or shedding load. Nothing was saved.")
    } else {
        format!("{host} is limiting how fast the auditor can request pages (HTTP {status} to all 4 requests{wait}). Nothing was saved.")
    }
}
pub fn crawl(
    start_url: &str,
    options: &CrawlOptions,
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    callback: impl FnMut(Value),
) -> Result<CrawlOutcome> {
    crawl_with_renderer(start_url, options, fetcher, cancel, None, callback)
}
pub fn crawl_with_renderer(
    start_url: &str,
    options: &CrawlOptions,
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    renderer: Option<&PageRenderer<'_>>,
    callback: impl FnMut(Value),
) -> Result<CrawlOutcome> {
    crawl_with_journal(
        start_url, options, fetcher, cancel, renderer, None, callback,
    )
}

pub(crate) fn crawl_with_journal(
    start_url: &str,
    options: &CrawlOptions,
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    renderer: Option<&PageRenderer<'_>>,
    journal: Option<&CrawlJournal>,
    mut callback: impl FnMut(Value),
) -> Result<CrawlOutcome> {
    if options.max_pages == 0 || options.concurrency == 0 || options.per_host_concurrency == Some(0)
    {
        bail!("Crawler page/concurrency limits must be positive")
    }
    stopped(&cancel)?;
    let started = Instant::now();
    let start = crate::context::validate_url(start_url)?;
    let filter = UrlFilter::new(options.filter.clone())?;
    let entry = filter.normalize_url(start_url);
    let list = !options.seed_urls.is_empty();
    let checkpoint = match journal {
        Some(journal) => Some(journal.checkpoint()?),
        None => options.resume.as_ref().map(|snapshot| {
            let records = snapshot["pages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|page| {
                    let url = filter.normalize_url(page["url"].as_str()?);
                    Some(json!({"url":url,"statusCode":page["status"].as_u64().unwrap_or(200),
                        "depth":page["depth"].as_u64().unwrap_or_default()}))
                })
                .collect::<Vec<_>>();
            let frontier = snapshot["_frontier"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|url| {
                    let url = filter.normalize_url(url.as_str()?);
                    Some(json!({"url":url,"depth":snapshot["_depthByUrl"][&url].as_u64().unwrap_or_default()}))
                })
                .collect::<Vec<_>>();
            json!({"pages":snapshot["pages"],"pageRecords":records,"frontier":frontier})
        }),
    };
    let saved_entry = checkpoint
        .as_ref()
        .and_then(|value| value["pages"].as_array())
        .and_then(|pages| {
            pages.iter().find(|page| {
                page["url"]
                    .as_str()
                    .is_some_and(|url| filter.normalize_url(url) == entry)
            })
        });
    if journal.is_some() {
        if let Some(saved) = saved_entry {
            let chain = saved["redirectChain"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            fetcher.restore_entry_redirects(start_url, chain)?;
        } else if !list {
            fetcher.pin_entry_redirects(start_url)?;
        }
    }
    let mut effective_start = saved_entry
        .filter(|page| {
            page["status"]
                .as_u64()
                .is_some_and(|code| (200..300).contains(&code))
        })
        .and_then(|page| page["redirectChain"].as_array())
        .filter(|chain| {
            chain
                .first()
                .and_then(|hop| hop["url"].as_str())
                .is_some_and(|url| filter.normalize_url(url) == entry)
        })
        .and_then(|chain| chain.last())
        .and_then(|hop| hop["url"].as_str())
        .and_then(|url| crate::context::validate_url(url).ok())
        .unwrap_or(start);
    let mut hostname = effective_start.host_str().unwrap().to_owned();
    let mut robots_resource = if options.respect_robots || options.collect_sitemap {
        load_robots(&fetcher, &effective_start, options.timeout_ms)?
    } else {
        RobotsResource::default()
    };
    let mut robots = options.respect_robots.then(|| {
        RobotsMatcher::new(
            robots_resource.body.as_deref().unwrap_or(""),
            &options.user_agent,
        )
    });
    let mut report = json!({"rateLimitedPages":[],"rateLimitedHosts":[],"notFetched":[],"abandonedHosts":[],"crawlDelay":null,"stoppedByDeadline":false});
    let mut crawl_delay = apply_crawl_delay(
        options,
        robots.as_ref(),
        &effective_start,
        &mut report,
        &mut callback,
    );
    let mut queue = VecDeque::new();
    let mut visited = HashSet::new();
    let mut depths = HashMap::new();
    let mut sources = HashMap::new();
    let mut pages = vec![];
    let mut records = vec![];
    let mut errors = vec![];
    let mut list_policies = HashMap::new();
    if let Some(snapshot) = &checkpoint {
        for record in snapshot["pageRecords"].as_array().into_iter().flatten() {
            let url = record["url"]
                .as_str()
                .ok_or_else(|| anyhow!("Stored crawl record has no URL"))?;
            if record["error"].is_string() {
                errors.push(record.clone());
            }
            if record["rateLimited"] == true {
                report["rateLimitedPages"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(url));
            }
            depths.insert(
                url.to_owned(),
                record["depth"].as_u64().unwrap_or_default() as usize,
            );
            records.push(record.clone());
        }
        for p in snapshot["pages"].as_array().into_iter().flatten() {
            let Some(raw) = p["url"].as_str() else {
                continue;
            };
            let url = filter.normalize_url(raw);
            if (url != entry && !eligible_resource(&url, &hostname)) || !visited.insert(url.clone())
            {
                continue;
            }
            let parsed = Url::parse(&url)?;
            let html = p["html"].as_str().unwrap_or("").to_owned();
            let headers = p["headers"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| v.as_str().map(|v| (k.to_owned(), v.to_owned())))
                        .collect()
                })
                .unwrap_or_default();
            let status = p["status"].as_u64().unwrap_or(200) as u16;
            let mut context = Context::from_page(
                FetchedPage {
                    url: parsed,
                    bytes: html.as_bytes().to_vec(),
                    html,
                    headers,
                    status,
                    response_time_ms: p["loadTime"].as_f64().unwrap_or(0.),
                    redirect_chain: p["redirectChain"].as_array().cloned().unwrap_or_default(),
                },
                fetcher.clone(),
            );
            context.url_filter_options = options.filter.clone();
            if url == entry && (200..300).contains(&status) {
                visited.insert(filter.normalize_url(context.document_url().as_str()));
            }
            context.cwv = p.get("cwv").cloned();
            if let Some(cookies) = p.get("cookies") {
                context.cookies = cookies.as_array().cloned();
            }
            depths.insert(url.clone(), p["depth"].as_u64().unwrap_or(0) as usize);
            pages.push(context);
        }
        for record in &records {
            if let Some(url) = record["url"].as_str() {
                visited.insert(url.to_owned());
            }
        }
        for item in snapshot["frontier"].as_array().into_iter().flatten() {
            let url = item["url"]
                .as_str()
                .ok_or_else(|| anyhow!("Queued crawl record has no URL"))?;
            if (url == entry || eligible_resource(url, &hostname))
                && (url == entry || robots.as_ref().is_none_or(|policy| policy.is_allowed(url)))
                && visited.insert(url.to_owned())
            {
                depths.insert(
                    url.to_owned(),
                    item["depth"].as_u64().unwrap_or_default() as usize,
                );
                queue.push_back(url.to_owned());
            }
        }
        for context in &pages {
            Discovery {
                hostname: &hostname,
                filter: &filter,
                robots: robots.as_ref(),
                visited: &mut visited,
                queue: &mut queue,
                depth: &mut depths,
                sources: &mut sources,
            }
            .discover(context);
        }
    }
    if list {
        for seed in &options.seed_urls {
            let url = filter.normalize_url(seed);
            if !visited.insert(url.clone()) {
                continue;
            }
            depths.insert(url.clone(), 0);
            source(&mut sources, &url, "import");
            let parsed = crate::context::validate_url(&url)?;
            let origin = parsed.origin().ascii_serialization();
            if options.respect_robots && !list_policies.contains_key(&origin) {
                stopped(&cancel)?;
                if options.deadline.is_some_and(|d| Instant::now() >= d) {
                    report["stoppedByDeadline"] = json!(true);
                } else {
                    let resource = if parsed.origin() == effective_start.origin() {
                        robots_resource.clone()
                    } else {
                        load_robots(&fetcher, &parsed, options.timeout_ms)?
                    };
                    let matcher = RobotsMatcher::new(
                        resource.body.as_deref().unwrap_or(""),
                        &options.user_agent,
                    );
                    list_policies.insert(origin.clone(), (resource, matcher));
                }
            }
            if list_policies
                .get(&origin)
                .is_some_and(|(_, robots)| !robots.is_allowed(&url))
            {
                records.push(json!({"url":url,"blocked":true,"depth":0}));
            } else {
                queue.push_back(url);
            }
        }
    } else if !visited.contains(&entry) {
        visited.insert(entry.clone());
        depths.insert(entry.clone(), 0);
        queue.push_front(entry.clone());
    }
    if !list {
        source(&mut sources, &entry, "entry");
    }
    if let Some(journal) = journal {
        journal.enqueue(queue.iter().map(|url| (url.as_str(), depths[url])))?;
    }
    let pacing = Arc::new(Mutex::new(Pacing {
        next_global: Instant::now(),
        next_host: HashMap::new(),
        paused: HashMap::new(),
        last_global: None,
        last_host: HashMap::new(),
    }));
    let mut hosts: HashMap<String, HostState> = HashMap::new();
    let mut host_order = vec![];
    let mut attempts: HashMap<String, usize> = HashMap::new();
    let mut active = 0usize;
    let mut fatal = None;
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|scope| -> Result<()> {
        loop {
            let stopping = cancel.load(Ordering::Relaxed);
            if stopping && (journal.is_none() || active == 0) {
                stopped(&cancel)?;
            }
            if records.len() >= options.max_pages && active == 0 {
                break;
            }
            let deadline_hit = options.deadline.is_some_and(|d| Instant::now() >= d);
            if deadline_hit {
                report["stoppedByDeadline"] = json!(true);
            }
            while !deadline_hit
                && !cancel.load(Ordering::Relaxed)
                && active < options.concurrency
                && records.len() + active < options.max_pages
            {
                let mut selected = None;
                let mut index = 0;
                while index < queue.len() {
                    let h = host(&queue[index]);
                    if !hosts.contains_key(&h) {
                        host_order.push(h.clone());
                        hosts.insert(h.clone(), Default::default());
                    }
                    let state = hosts.get_mut(&h).unwrap();
                    if state.abandoned {
                        let url = queue.remove(index).unwrap();
                        report["notFetched"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!(url));
                        continue;
                    }
                    if state.active < options.per_host_concurrency.unwrap_or(usize::MAX) {
                        selected = Some(index);
                        break;
                    }
                    index += 1;
                }
                let Some(index) = selected else { break };
                let url = queue.remove(index).unwrap();
                let h = host(&url);
                let state = hosts.get_mut(&h).unwrap();
                state.active += 1;
                let host_delay =
                    options
                        .per_host_delay_ms
                        .max(if h == host(effective_start.as_str()) {
                            crawl_delay
                        } else {
                            0
                        })
                        + state.extra_delay_ms;
                let until = {
                    let mut p = pacing
                        .lock()
                        .map_err(|_| anyhow!("Crawl pacing poisoned"))?;
                    let next = Instant::now()
                        .max(p.next_global)
                        .max(p.next_host.get(&h).copied().unwrap_or_else(Instant::now));
                    p.next_global = next + Duration::from_millis(options.delay_ms);
                    p.next_host
                        .insert(h.clone(), next + Duration::from_millis(host_delay));
                    next
                };
                let worker_fetcher = fetcher.clone();
                let worker_cancel = cancel.clone();
                let worker_tx = tx.clone();
                let worker_pacing = pacing.clone();
                let timeout = options.timeout_ms;
                let deadline = options.deadline;
                let global_delay = options.delay_ms;
                active += 1;
                scope.spawn(move || {
                    match wait_turn(
                        until,
                        &worker_pacing,
                        &h,
                        &worker_cancel,
                        deadline,
                        global_delay,
                        host_delay,
                    ) {
                        Ok(None) => {
                            let _ = worker_tx.send(Event::Deadline(url));
                        }
                        Ok(Some(_)) => {
                            let _ = worker_tx.send(Event::Started(url.clone()));
                            let fetched = worker_fetcher.fetch_page(&url, timeout);
                            let rendered = fetched
                                .as_ref()
                                .ok()
                                .filter(|p| !matches!(p.status, 429 | 503))
                                .and_then(|_| {
                                    renderer.map(|render| Box::new(render(&url, &worker_fetcher)))
                                });
                            let _ =
                                worker_tx.send(Event::Finished(url, Box::new(fetched), rendered));
                        }
                        Err(error) => {
                            let _ =
                                worker_tx.send(Event::Finished(url, Box::new(Err(error)), None));
                        }
                    }
                });
            }
            if active == 0 {
                break;
            }
            match rx.recv_timeout(Duration::from_millis(25)) {
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("Crawler workers disconnected"),
                Ok(Event::Started(url)) => progress(
                    &mut callback,
                    CrawlCounts {
                        pages: pages.len(),
                        records: records.len(),
                        queue: queue.len(),
                        active,
                        visited: visited.len(),
                        max: options.max_pages,
                    },
                    &url,
                    false,
                ),
                Ok(Event::Deadline(url)) => {
                    active -= 1;
                    let state = hosts.get_mut(&host(&url)).unwrap();
                    state.active = state.active.saturating_sub(1);
                    report["stoppedByDeadline"] = json!(true);
                    report["notFetched"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!(url));
                }
                Ok(Event::Finished(url, result, rendered)) => {
                    active -= 1;
                    let h = host(&url);
                    let state = hosts.get_mut(&h).unwrap();
                    state.active = state.active.saturating_sub(1);
                    if journal.is_none() {
                        stopped(&cancel)?;
                    }
                    match *result {
                        Err(_) if cancel.load(Ordering::Relaxed) => continue,
                        Err(error) => {
                            if url == entry && !list {
                                fatal = Some(error);
                                break;
                            }
                            state.consecutive_failures += 1;
                            state.abandoned = state.consecutive_failures >= HOST_FAILURE_LIMIT;
                            let mut record = json!({"url":url,"error":error.to_string(),"rateLimited":false,"statusCode":0,"depth":depths.get(&url).copied().unwrap_or(0)});
                            if let Some(loop_error) =
                                error.downcast_ref::<crate::context::RedirectLoop>()
                            {
                                record["redirectLoop"] = json!(true);
                                record["redirectChain"] = json!(loop_error.0);
                            }
                            if let Some(journal) = journal {
                                journal.finish_url(&url, &record, None, std::iter::empty())?;
                            }
                            errors.push(record.clone());
                            records.push(record);
                        }
                        Ok(mut page) => {
                            if matches!(page.status, 429 | 503) {
                                if cancel.load(Ordering::Relaxed) {
                                    continue;
                                }
                                let attempt = attempts.entry(url.clone()).or_insert(0);
                                *attempt += 1;
                                let requested =
                                    parse_retry_after(page.header("retry-after"), epoch_ms());
                                if let Some(ms) = requested {
                                    state.last_retry_after_s =
                                        Some((ms as f64 / 1000.).round() as u64);
                                }
                                if *attempt <= MAX_RATE_LIMIT_RETRIES {
                                    let fallback = (options
                                        .backoff_base_ms
                                        .saturating_mul(1 << (*attempt - 1))
                                        .min(60000)
                                        as f64
                                        * (0.8 + rand::random::<f64>() * 0.4))
                                        .round()
                                        as u64;
                                    let wait = requested
                                        .map(|ms| ms.min(options.max_retry_after_ms))
                                        .unwrap_or(fallback);
                                    let until = Instant::now() + Duration::from_millis(wait);
                                    let mut p = pacing
                                        .lock()
                                        .map_err(|_| anyhow!("Crawl pacing poisoned"))?;
                                    let old = p.paused.get(&h).copied().unwrap_or(until);
                                    p.paused.insert(h.clone(), old.max(until));
                                    drop(p);
                                    state.consecutive_backoffs += 1;
                                    if state.consecutive_backoffs.is_multiple_of(2) {
                                        state.extra_delay_ms = options
                                            .backoff_base_ms
                                            .max(state.extra_delay_ms.saturating_mul(2))
                                            .min(60000);
                                    }
                                    queue.push_front(url);
                                    callback(
                                        json!({"event":"waiting","host":h,"waitMs":wait,"reason":"rate-limited","status":page.status}),
                                    );
                                    continue;
                                }
                                state.rate_limited_pages += 1;
                                state.consecutive_failures += 1;
                                state.abandoned = state.consecutive_failures >= HOST_FAILURE_LIMIT;
                                report["rateLimitedPages"]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(json!(url));
                                let error = json!({"url":url,"error":format!("rate-limited (HTTP {}) after 3 retries",page.status),"rateLimited":true,"statusCode":page.status,"depth":depths.get(&url).copied().unwrap_or(0)});
                                if url == entry && !list {
                                    fatal = Some(anyhow!(
                                        "rate-limited: {}",
                                        rate_limited_message(
                                            &h,
                                            page.status,
                                            state.last_retry_after_s
                                        )
                                    ));
                                    break;
                                }
                                if let Some(journal) = journal {
                                    journal.finish_url(&url, &error, None, std::iter::empty())?;
                                }
                                errors.push(error.clone());
                                records.push(error);
                                continue;
                            }
                            if page.status >= 500 {
                                state.consecutive_failures += 1;
                                state.abandoned = state.consecutive_failures >= HOST_FAILURE_LIMIT;
                            } else {
                                state.consecutive_failures = 0;
                                state.consecutive_backoffs = 0;
                            }
                            if !list && url == entry && (200..300).contains(&page.status) {
                                if page.url.origin() != effective_start.origin() {
                                    effective_start = page.url.clone();
                                    hostname = effective_start.host_str().unwrap().to_owned();
                                    if (options.respect_robots || options.collect_sitemap)
                                        && !cancel.load(Ordering::Relaxed)
                                    {
                                        robots_resource = load_robots(
                                            &fetcher,
                                            &effective_start,
                                            options.timeout_ms,
                                        )?;
                                        robots = options.respect_robots.then(|| {
                                            RobotsMatcher::new(
                                                robots_resource.body.as_deref().unwrap_or(""),
                                                &options.user_agent,
                                            )
                                        });
                                        crawl_delay = apply_crawl_delay(
                                            options,
                                            robots.as_ref(),
                                            &effective_start,
                                            &mut report,
                                            &mut callback,
                                        );
                                    }
                                }
                                visited.insert(filter.normalize_url(page.url.as_str()));
                            }
                            page.url = Url::parse(&url)?;
                            let mut context = Context::from_page(page, fetcher.clone());
                            context.url_filter_options = options.filter.clone();
                            if let Some(rendered) = rendered {
                                if let Ok(render) = *rendered {
                                    context.apply_browser_result(render);
                                }
                            }
                            let depth = depths.get(&url).copied().unwrap_or(0);
                            let record =
                                json!({"url":url,"statusCode":context.status,"depth":depth});
                            let previously_queued = queue.len();
                            if !list && !cancel.load(Ordering::Relaxed) {
                                Discovery {
                                    hostname: &hostname,
                                    filter: &filter,
                                    robots: robots.as_ref(),
                                    visited: &mut visited,
                                    queue: &mut queue,
                                    depth: &mut depths,
                                    sources: &mut sources,
                                }
                                .discover(&context);
                            }
                            if let Some(journal) = journal {
                                let page = snapshot_page(&context, depth);
                                let discovered = queue
                                    .iter()
                                    .skip(previously_queued)
                                    .map(|url| (url.as_str(), depths[url]));
                                journal.finish_url(&url, &record, Some(&page), discovered)?;
                            }
                            records.push(record);
                            pages.push(context);
                        }
                    }
                }
            }
        }
        Ok(())
    })?;
    if let Some(error) = fatal {
        return Err(error);
    }
    let mut frontier = queue.iter().cloned().collect::<Vec<_>>();
    for url in report["notFetched"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !frontier.iter().any(|known| known == url) {
            frontier.push(url.into());
        }
    }
    for url in &queue {
        if report["stoppedByDeadline"] == true
            || hosts.get(&host(url)).is_some_and(|state| state.abandoned)
        {
            report["notFetched"]
                .as_array_mut()
                .unwrap()
                .push(json!(url));
        }
    }
    report["notFetched"]
        .as_array_mut()
        .unwrap()
        .truncate(options.max_pages.saturating_sub(records.len()));
    for h in &host_order {
        let state = &hosts[h];
        if state.rate_limited_pages > 0 {
            report["rateLimitedHosts"].as_array_mut().unwrap().push(json!({"host":h,"pages":state.rate_limited_pages,"lastRetryAfterS":state.last_retry_after_s}));
        }
        if state.abandoned {
            report["abandonedHosts"]
                .as_array_mut()
                .unwrap()
                .push(json!(h));
        }
    }
    progress(
        &mut callback,
        CrawlCounts {
            pages: pages.len(),
            records: records.len(),
            queue: 0,
            active: 0,
            visited: visited.len(),
            max: options.max_pages,
        },
        "",
        true,
    );
    let inventory = if options.collect_sitemap {
        callback(json!({"activity":"Checking sitemap…"}));
        sitemap::fetch_sitemap(
            &fetcher,
            effective_start.as_str(),
            robots_resource.body.as_deref(),
        )?
    } else {
        Default::default()
    };
    let shared_inventory = options
        .collect_sitemap
        .then(|| sitemap::share_inventory(inventory.clone()));
    for context in &mut pages {
        let policy = if list && context.url.origin() != effective_start.origin() {
            list_policies
                .get(&context.url.origin().ascii_serialization())
                .map(|(resource, _)| resource)
        } else {
            Some(&robots_resource)
        };
        context.robots_txt = policy.and_then(|p| p.body.clone());
        context.robots_response_status = policy.and_then(|p| p.status);
        if let Some(inventory) = shared_inventory
            .as_ref()
            .filter(|_| !list || context.url.origin() == effective_start.origin())
        {
            sitemap::apply_inventory(context, inventory);
        }
    }
    let snapshot_pages = pages
        .iter()
        .map(|context| {
            snapshot_page(
                context,
                depths.get(context.url.as_str()).copied().unwrap_or(0),
            )
        })
        .collect::<Vec<_>>();
    let id = journal
        .map(|journal| journal.id().to_owned())
        .or_else(|| {
            options
                .resume
                .as_ref()?
                .get("id")?
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_else(crate::storage::id);
    let resumed = options.resume.as_ref();
    let project = resumed
        .and_then(|snapshot| snapshot["project"].as_str())
        .unwrap_or("default");
    let config = resumed
        .and_then(|snapshot| snapshot.get("config"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let snapshot = json!({"id":id,"url":start_url,"project":project,"timestamp":crate::engine::now(),"config":config,"pages":snapshot_pages,"stats":{"totalPages":pages.len(),"duration":started.elapsed().as_millis()as u64,"errorCount":errors.len()},"_frontier":frontier,"_depthByUrl":depths,"_discoverySources":sources});
    Ok(CrawlOutcome {
        pages,
        errors,
        records,
        report,
        snapshot,
        robots_txt: robots_resource.body,
        sitemap: inventory,
        depth_by_url: depths,
        discovery_sources: sources,
    })
}
pub(crate) fn snapshot_page(context: &Context, depth: usize) -> Value {
    let headers = context
        .headers
        .iter()
        .filter(|(name, _)| {
            !matches!(
                name.to_ascii_lowercase().as_str(),
                "set-cookie" | "cookie" | "authorization" | "proxy-authorization"
            )
        })
        .collect::<HashMap<_, _>>();
    let mut page = json!({
        "url": context.url.as_str(),
        "status": context.status,
        "html": context.html,
        "headers": headers,
        "cookies": context.cookies,
        "depth": depth,
        "loadTime": context.response_time_ms
    });
    if context.redirect_chain.len() > 1 {
        page["redirectChain"] = json!(context.redirect_chain);
    }
    if let Some(cwv) = &context.cwv {
        page["cwv"] = cwv.clone();
    }
    if let Some(status) = context.robots_response_status {
        page["robotsTxtStatus"] = json!(status);
    }
    page
}
#[cfg(test)]
mod pacing_tests {
    use super::*;
    #[test]
    fn late_parallel_workers_cannot_burst_through_reserved_start_times() {
        let now = Instant::now();
        let pacing = Mutex::new(Pacing {
            next_global: now,
            next_host: HashMap::new(),
            paused: HashMap::new(),
            last_global: None,
            last_host: HashMap::new(),
        });
        let cancel = AtomicBool::new(false);
        let mut starts = std::thread::scope(|scope| {
            let workers = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        wait_turn(
                            now - Duration::from_millis(100),
                            &pacing,
                            "example.com",
                            &cancel,
                            None,
                            40,
                            40,
                        )
                        .unwrap()
                        .unwrap()
                    })
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap())
                .collect::<Vec<_>>()
        });
        starts.sort();
        for pair in starts.windows(2) {
            assert!(pair[1].duration_since(pair[0]) >= Duration::from_millis(40));
        }
    }
}
