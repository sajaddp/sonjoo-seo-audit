//! Queue crawler matching the pinned reference's discovery, retry, robots and coverage behavior.
use crate::crawl_inventory::{DEPTH, FIRST, Inventory, MEASUREMENT, OBSERVATION, SOURCES, Section};
use crate::{
    browser::{BrowserResult, CaptureMemory},
    context::{Context, FetchedPage, Fetcher, LinkInfo, parse_retry_after},
    crawl_store::CrawlJournal,
    engine::pipeline::PageSpool,
    resource::{MemoryBudget, Reservation},
    sitemap::{self, SitemapResult},
    url_filter::{UrlFilter, UrlFilterOptions},
};
use anyhow::{Context as _, Result, anyhow, bail};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
#[path = "crawler_diagnostics.rs"]
pub(crate) mod diagnostics;
#[path = "crawl_frontier.rs"]
mod frontier;
use frontier::CrawlQueue;
#[path = "crawl_robots.rs"]
pub(crate) mod robots_store;
use robots_store::{Matcher, Policies, RobotsResource, load_robots};
pub const MAX_RATE_LIMIT_RETRIES: usize = 3;
const MAX_BACKOFF_MS: u64 = 60_000;
pub const HOST_FAILURE_LIMIT: usize = 10;
pub const MAX_CRAWL_DELAY_MS: u64 = 10000;
pub const MAX_CRAWL_DEPTH: usize = 10_000;
#[derive(Clone, Debug)]
pub struct CrawlOptions {
    pub max_pages: usize,
    pub memory_budget_bytes: u64,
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
    pub discover_sitemaps: bool,
    pub sitemap_only: bool,
    pub resume: Option<Value>,
    pub seed_urls: Vec<String>,
    pub landing_pages: std::collections::BTreeMap<String, Vec<String>>,
}
impl Default for CrawlOptions {
    fn default() -> Self {
        Self {
            max_pages: crate::config::DEFAULT_AUDIT_MAX_PAGES,
            memory_budget_bytes: crate::resource::AUTOMATIC,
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
            discover_sitemaps: false,
            sitemap_only: false,
            resume: None,
            seed_urls: vec![],
            landing_pages: Default::default(),
        }
    }
}
pub struct CrawlOutcome {
    pub(crate) index: Inventory,
    pub pages: Vec<Context>,
    pub errors: Vec<Value>,
    pub records: Vec<Value>,
    pub report: Value,
    /// Effective budget, stop reason, coverage and bounded observations.
    pub diagnostics: Value,
    pub snapshot: Value,
    pub robots_txt: Option<String>,
    pub sitemap: SitemapResult,
    pub depth_by_url: HashMap<String, usize>,
    pub discovery_sources: HashMap<String, Vec<String>>,
    // Rust drops fields in declaration order. Release after the owned values.
    _retained: Arc<crate::resource::OwnedDocument>,
    _robots_lease: Option<Reservation>,
}

// A recorded JSON null and an absent field must survive staging distinctly.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) enum FieldUpdate {
    Set(Value),
    Remove,
}
pub(crate) type SnapshotPageUpdates = Vec<(String, FieldUpdate)>;

pub(crate) struct JournalPages {
    pub(crate) budget: MemoryBudget,
    rows: usize,
    next_row: usize,
    total: usize,
    entry_included: bool,
    list: bool,
    robots_status: Option<u16>,
    _robots_lease: Option<Reservation>,
}

impl JournalPages {
    fn new(budget: &MemoryBudget) -> Self {
        Self {
            budget: budget.clone(),
            rows: 0,
            next_row: 0,
            total: 0,
            entry_included: false,
            list: false,
            robots_status: None,
            _robots_lease: None,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.total
    }

    pub(crate) fn entry_included(&self) -> bool {
        self.entry_included
    }

    fn keep(
        &mut self,
        index: &Inventory,
        entry_page: bool,
        updates: SnapshotPageUpdates,
    ) -> Result<()> {
        index.save_updates(Some(&updates))?;
        self.rows += 1;
        self.total += 1;
        self.entry_included |= entry_page;
        Ok(())
    }

    /// Project a page from the journal's ordered page visitation into the final snapshot.
    pub(crate) fn snapshot_page(
        &mut self,
        index: &Inventory,
        mut page: Value,
    ) -> Result<Option<Value>> {
        let row = self.next_row;
        self.next_row += 1;
        let Some(updates) = index.updates(self.next_row)? else {
            return Ok(None);
        };
        let fields = page
            .as_object_mut()
            .ok_or_else(|| anyhow!("Crawl journal page at row {} is not an object", row + 1))?;
        for (key, value) in updates {
            if let FieldUpdate::Set(value) = value {
                fields.insert(key, value);
            } else {
                fields.shift_remove(&key);
            }
        }
        let status = if self.list {
            let requested = crate::context::validate_url(
                fields
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("Missing journal URL"))?,
            )?;
            let chain = fields
                .get("redirectChain")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let origin = crate::context::final_response_url(&requested, chain).origin();
            serde_json::from_value(index.get("robotsStatus", &origin.ascii_serialization())?)?
        } else {
            self.robots_status
        };
        if let Some(status) = status {
            fields.insert("robotsTxtStatus".into(), json!(status));
        } else {
            fields.shift_remove("robotsTxtStatus");
        }
        Ok(Some(page))
    }

    pub(crate) fn finish(&self) -> Result<()> {
        anyhow::ensure!(
            self.next_row == self.rows,
            "Crawl journal page count changed while writing the snapshot"
        );
        Ok(())
    }
}

pub type PageRenderer<'a> = dyn Fn(&str, &Fetcher) -> Result<BrowserResult> + Sync + 'a;
pub(crate) type AuditRenderer<'a> =
    dyn Fn(&str, &Fetcher, &mut CaptureMemory, &dyn Fn()) -> Result<BrowserResult> + Sync + 'a;

fn adapt_renderer<'a>(
    renderer: &'a PageRenderer<'a>,
) -> impl Fn(&str, &Fetcher, &mut CaptureMemory, &dyn Fn()) -> Result<BrowserResult> + 'a {
    move |url, fetcher, _, _| renderer(url, fetcher)
}

#[derive(Clone, Debug)]
struct RobotsRule {
    allow: bool,
    site_wide: bool,
    pattern: String,
    line: usize,
    specificity: usize,
    regex: Regex,
}
#[derive(Clone, Debug, Default)]
struct RobotsGroup {
    agents: Vec<String>,
    usage: Vec<usize>,
    rules: Vec<RobotsRule>,
    delay: Option<f64>,
    delay_line: Option<usize>,
    has_access_directive: bool,
}
#[derive(Clone, Debug, Default)]
pub struct RobotsMatcher {
    rules: Vec<RobotsRule>,
    normalize_paths: bool,
    pub(crate) matched_agent: Option<String>,
    pub crawl_delay_seconds: Option<f64>,
}

pub(crate) fn valid_robots_product_token(value: &str) -> bool {
    value == "*"
        || (!value.is_empty()
            && value
                .bytes()
                .all(|b| b.is_ascii_alphabetic() || matches!(b, b'-' | b'_')))
}

pub(crate) fn robots_lines(content: &str) -> impl Iterator<Item = &str> {
    let mut records = content.split_inclusive(['\r', '\n']).peekable();
    std::iter::from_fn(move || {
        let line = records.next()?;
        if line.ends_with('\r') && records.peek() == Some(&"\n") {
            let _ = records.next();
        }
        Some(line.trim_end_matches(['\r', '\n']))
    })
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
fn robots_pattern(value: &str, exact: bool) -> Option<(Regex, usize, bool)> {
    let anchored = value.ends_with('$');
    let body = if anchored {
        &value[..value.len() - 1]
    } else {
        value.trim_end_matches('*')
    };
    let mut collapsed;
    let body = if body.contains("**") {
        collapsed = String::with_capacity(body.len());
        for character in body.chars() {
            if character != '*' || !collapsed.ends_with('*') {
                collapsed.push(character);
            }
        }
        collapsed.as_str()
    } else {
        body
    };
    let normalized;
    let (body, specificity) = if exact {
        normalized = robots_path(body);
        let size = normalized.len() - 2 * normalized.matches('%').count();
        (normalized.as_str(), size + usize::from(anchored))
    } else {
        (body, body.encode_utf16().count() + usize::from(anchored))
    };
    let pattern = format!(
        "^{}{}",
        body.split('*')
            .map(regex::escape)
            .collect::<Vec<_>>()
            .join(".*"),
        if anchored { "$" } else { "" }
    );
    Some((
        Regex::new(&pattern).ok()?,
        specificity,
        body == "/" && !anchored,
    ))
}

pub(crate) fn usage_match(pattern: &str, url: &Url) -> Option<usize> {
    if pattern.is_empty() {
        return Some(0);
    }
    let (regex, _, _) = robots_pattern(pattern, true)?;
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    regex
        .is_match(&robots_path(path))
        .then(|| robots_path(pattern).len())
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
        Self::from_groups(&Self::parse(content, exact), agent, exact)
    }

    fn parse(content: &str, exact: bool) -> Vec<RobotsGroup> {
        let mut groups: Vec<RobotsGroup> = vec![];
        let mut accepting = false;
        for (index, raw) in robots_lines(content).enumerate() {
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
                if !valid_robots_product_token(value) {
                    continue;
                }
                if !accepting || groups.is_empty() {
                    groups.push(Default::default())
                }
                accepting = true;
                groups
                    .last_mut()
                    .unwrap()
                    .agents
                    .push(value.to_ascii_lowercase());
            } else if field == "content-usage" {
                accepting = false;
                if let Some(group) = groups.last_mut() {
                    group.usage.push(index + 1);
                }
            } else if field == "crawl-delay" {
                if let Some((group, seconds)) = groups.last_mut().zip(
                    robots_seconds(value).filter(|n| (!exact || !value.is_empty()) && *n >= 0.),
                ) {
                    if !exact {
                        accepting = false;
                    }
                    group.delay_line = Some(index + 1);
                    group.delay = Some(seconds);
                }
            } else if (field == "allow" || field == "disallow")
                && let Some(group) = groups.last_mut()
            {
                if value.is_empty() {
                    accepting = false;
                    group.has_access_directive = true;
                } else if value.starts_with('/')
                    && !value
                        .bytes()
                        .any(|byte| byte.is_ascii_control() || byte == b' ')
                    && let Some((regex, specificity, site_wide)) = robots_pattern(value, exact)
                {
                    accepting = false;
                    group.has_access_directive = true;
                    group.rules.push(RobotsRule {
                        allow: field == "allow",
                        site_wide,
                        pattern: value.into(),
                        line: index + 1,
                        specificity,
                        regex,
                    });
                }
            }
        }
        groups
    }

    pub(crate) fn usage_scopes(
        content: &str,
        url: &Url,
    ) -> Option<std::collections::BTreeMap<String, (bool, Vec<usize>)>> {
        let groups = Self::parse(content, true);
        let mut scopes = std::collections::BTreeMap::new();
        for group in &groups {
            for agent in group
                .agents
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
            {
                if scopes.len() >= 64 && !scopes.contains_key(agent) {
                    return None;
                }
                let (_, lines) = scopes
                    .entry(agent.clone())
                    .or_insert_with(|| (true, Vec::new()));
                lines.extend_from_slice(&group.usage);
            }
        }
        for (agent, (allowed, _)) in &mut scopes {
            *allowed = Self::from_groups(&groups, agent, true)
                .decision(url.as_str())
                .0;
        }
        Some(scopes)
    }

    fn from_groups(groups: &[RobotsGroup], agent: &str, exact: bool) -> Self {
        static PRODUCT: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"([A-Za-z][A-Za-z0-9_-]*)/").unwrap());
        let mut tokens = PRODUCT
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
        for group in groups {
            let mut matched = None;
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
                if let Some(n) = n.filter(|n| matched.is_none_or(|(old, _)| *n > old)) {
                    matched = Some((n, a));
                }
            }
            if let Some((n, agent)) = matched {
                if length.is_none_or(|old| n > old) {
                    best.rules.clone_from(&group.rules);
                    best.crawl_delay_seconds = group.delay;
                    best.matched_agent = Some(agent.clone());
                    length = Some(n);
                } else if exact && length == Some(n) {
                    best.rules.extend(group.rules.iter().cloned());
                    best.crawl_delay_seconds = match (best.crawl_delay_seconds, group.delay) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        (a, b) => a.or(b),
                    };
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
        self.deciding_rule(input).map_or((true, None), |rule| {
            (rule.allow, Some(rule.pattern.as_str()))
        })
    }

    fn deciding_rule(&self, input: &str) -> Option<&RobotsRule> {
        let Ok(url) = Url::parse(input) else {
            return None;
        };
        let path = format!(
            "{}{}",
            url.path(),
            url.query().map(|q| format!("?{q}")).unwrap_or_default()
        );
        self.deciding_path_rule(&path)
    }

    fn deciding_path_rule(&self, path: &str) -> Option<&RobotsRule> {
        let normalized;
        let path = if self.normalize_paths {
            normalized = robots_path(path);
            normalized.as_str()
        } else {
            path
        };
        let mut best = None::<(usize, bool)>;
        let mut deciding = None;
        for rule in &self.rules {
            let n = rule.specificity;
            if rule.regex.is_match(path)
                && best.is_none_or(|(old, allow)| n > old || n == old && rule.allow && !allow)
            {
                best = Some((n, rule.allow));
                deciding = Some(rule);
            }
        }
        deciding
    }
    // Match discovery's hostname and query normalization without letting a
    // normalized URL override a denial for the actual request target.
    pub(crate) fn allows_link(
        &self,
        start: &Url,
        target: &Url,
        filters: &UrlFilterOptions,
    ) -> bool {
        target.host_str() != start.host_str()
            || self.is_allowed(target.as_str())
                && (target.query().is_none()
                    || self
                        .is_allowed(&UrlFilter::normalize_with_options(target.as_str(), filters)))
    }

    pub fn is_allowed(&self, input: &str) -> bool {
        self.explain(input).0
    }
}
#[derive(Default)]
struct HostState {
    active: usize,
    settling: usize,
    consecutive_failures: usize,
    consecutive_backoffs: usize,
    latency_ms: Option<f64>,
    pressure: u8,
    healthy: u8,
    slowed: bool,
    extra_delay_ms: u64,
    abandoned: bool,
    rate_limited_pages: usize,
    last_retry_after_s: Option<u64>,
}
impl HostState {
    fn concurrency(&self, ceiling: usize) -> usize {
        if self.slowed { 1 } else { ceiling }
    }

    fn can_dispatch(&self, limit: usize) -> bool {
        // Each settled navigation can free one slot for the next page. Wait for
        // a successful response before overlapping more than one per host.
        let overlap = if self.latency_ms.is_some() { limit } else { 1 };
        self.active < self.concurrency(limit)
            || (limit > 1
                && self.active.saturating_sub(self.settling.min(overlap)) < limit
                && !self.slowed
                && self.pressure == 0
                && self.consecutive_failures == 0
                && self.extra_delay_ms == 0)
    }

    // Only completed transport observations influence new dispatches. A single
    // slow request is noisy. Do not train the baseline on overload responses.
    fn adapt(&mut self, status: u16, ms: f64) -> Option<&'static str> {
        let limited = matches!(status, 429 | 503);
        let slow = ms >= self.latency_ms.map_or(3000., |base| (base * 4.).max(1000.));
        if limited || status >= 500 || status == 408 || slow {
            self.healthy = 0;
            self.pressure = self.pressure.saturating_add(1);
            if !self.slowed && (limited || self.pressure >= 2) {
                self.slowed = true;
                return Some(if limited {
                    "rate-limit"
                } else if status >= 500 || status == 408 {
                    "server-overload"
                } else {
                    "sustained-latency"
                });
            }
        } else {
            self.pressure = 0;
            if !(200..400).contains(&status) {
                self.healthy = 0;
                return None;
            }
            self.latency_ms = Some(self.latency_ms.map_or(ms, |base| (7. * base + ms) / 8.));
            if self.slowed || self.extra_delay_ms > 0 {
                self.healthy += 1;
                if self.healthy >= 3 {
                    self.slowed = false;
                    self.healthy = 0;
                    self.extra_delay_ms = 0;
                    return Some("healthy-responses");
                }
            }
        }
        None
    }

    fn delay_ms(&self, options: &CrawlOptions, h: &str, start: &Url, crawl_delay: u64) -> u64 {
        let robots = if h == host(start.as_str()) {
            crawl_delay
        } else {
            0
        };
        options
            .per_host_delay_ms
            .max(robots)
            .saturating_add(self.extra_delay_ms)
    }

    // Apply the same terminal outcome to live and replayed requests.
    fn observe(&mut self, record: &Value) {
        if record["redirectPolicyBlocked"] == true {
            return;
        }
        let limited = record["rateLimited"] == true;
        if limited
            || record["error"].is_string()
            || record["statusCode"].as_u64().is_some_and(|s| s >= 500)
        {
            self.rate_limited_pages += usize::from(limited);
            self.consecutive_failures += 1;
            self.abandoned = self.consecutive_failures >= HOST_FAILURE_LIMIT;
        } else {
            self.consecutive_failures = 0;
            self.consecutive_backoffs = 0;
        }
    }
}
struct Pacing {
    next_global: Instant,
    next_host: HashMap<String, Instant>,
    paused: HashMap<String, Instant>,
    last_global: Option<Instant>,
    last_host: HashMap<String, Instant>,
}
impl Default for Pacing {
    fn default() -> Self {
        Self {
            next_global: Instant::now(),
            next_host: HashMap::new(),
            paused: HashMap::new(),
            last_global: None,
            last_host: HashMap::new(),
        }
    }
}

enum Event {
    Started(String),
    Settling(String),
    Finished(
        String,
        Box<Result<FetchedPage>>,
        Option<Box<(Result<BrowserResult>, CaptureMemory)>>,
        Reservation,
    ),
    Deadline(String, Reservation),
    WorkerPanicked,
}

// Signal only this crawl's workers on coordinator errors or unwinding.
// The caller's cancellation flag may be shared with other work.
#[derive(Default)]
struct WorkerStop(Arc<AtomicBool>);

impl Drop for WorkerStop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

type Job<'scope> = Box<dyn FnOnce(&dyn Fn(Event)) -> Event + Send + 'scope>;

struct Worker<'scope> {
    settling: bool,
    jobs: mpsc::SyncSender<Job<'scope>>,
    thread: std::thread::ScopedJoinHandle<'scope, ()>,
}

fn spawn_worker<'scope, 'env>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    index: usize,
    events: mpsc::SyncSender<(usize, Event)>,
    stack: Reservation,
) -> Result<Worker<'scope>> {
    // Only an idle worker gets a job. No shared queue lock or speculative
    // fetching beyond the coordinator's host, depth and memory limits.
    let (jobs, inbox) = mpsc::sync_channel::<Job<'scope>>(1);
    let thread = std::thread::Builder::new()
        .stack_size(crate::resource::WORKER_STACK)
        .spawn_scoped(scope, move || {
            let _stack = stack;
            let notify = |event| {
                let _ = events.send((index, event));
            };
            for job in inbox {
                // A missing terminal event would leave the coordinator waiting.
                let event = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&notify)))
                    .unwrap_or(Event::WorkerPanicked);
                let failed = matches!(event, Event::WorkerPanicked);
                if events.send((index, event)).is_err() || failed {
                    break;
                }
            }
        })
        .context("Could not start crawl worker")?;
    Ok(Worker {
        jobs,
        thread,
        settling: false,
    })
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
pub(crate) fn eligible_resource(input: &str, hostname: &str) -> bool {
    Url::parse(input).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str() == Some(hostname)
            && !url.path().rsplit_once('.').is_some_and(|(_, extension)| {
                [
                    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "zip", "rar", "tar", "gz",
                    "jpg", "jpeg", "png", "gif", "svg", "webp", "ico", "mp3", "mp4", "avi", "mov",
                    "wmv", "css", "js", "json", "xml", "md", "markdown",
                ]
                .iter()
                .any(|blocked| extension.eq_ignore_ascii_case(blocked))
            })
    })
}
struct Discovery<'a, 'queue> {
    hostname: &'a str,
    origin: &'a url::Origin,
    filter: &'a UrlFilter,
    robots: Option<&'a RobotsMatcher>,
    queue: &'a mut CrawlQueue<'queue>,
    index: &'a Inventory,
    max_depth: Option<usize>,
    use_html_base: bool,
    blocked_sample: &'a std::cell::OnceCell<String>,
}
impl Discovery<'_, '_> {
    fn permitted(&self, url: &str) -> Result<bool> {
        if self.robots.is_some_and(|policy| !policy.is_allowed(url)) {
            self.blocked_sample.get_or_init(|| url.to_owned());
            // The crawl agent can be blocked even when Googlebot is allowed.
            self.index.set(MEASUREMENT, url, &json!("robots-blocked"))?;
            return Ok(false);
        }
        Ok(true)
    }

    fn enqueue(&mut self, normalized: String, depth: usize) -> Result<()> {
        if self.max_depth.is_some_and(|limit| depth > limit) {
            if !self.queue.was_visited(&normalized)? {
                self.index.extra(&normalized, Some("depth-limit"))?;
            }
            return Ok(());
        }
        if self.queue.mark_visited(&normalized)? {
            self.index.clear_depth_limit(&normalized)?;
            self.index.set(DEPTH, &normalized, &json!(depth))?;
            self.queue.push_back(&normalized, depth)?;
        }
        Ok(())
    }

    fn discover_extra(
        &mut self,
        raw: &str,
        kind: &str,
        from: Option<&str>,
        depth: usize,
        nofollow: bool,
    ) -> Result<bool> {
        let normalized = self.filter.normalize_url(raw);
        if !eligible_resource(&normalized, self.hostname)
            || !crate::context::validate_url(&normalized)
                .is_ok_and(|url| &url.origin() == self.origin)
        {
            return Ok(false);
        }
        self.index.source_from(&normalized, kind, from)?;
        let skipped = if !self.filter.should_crawl(&normalized) {
            Some("filtered")
        } else if !self.permitted(&normalized)? {
            Some("robots-blocked")
        } else if nofollow && !self.queue.was_visited(&normalized)? {
            Some("nofollow")
        } else {
            None
        };
        self.index.extra(&normalized, skipped)?;
        if skipped.is_none() {
            self.enqueue(normalized, depth)?;
        }
        Ok(true)
    }

    fn discover(&mut self, context: &Context) -> Result<()> {
        let from = self.filter.normalize_url(context.url.as_str());
        let parent = self.index.depth(&from)?;
        let mut previous = Some(from.clone());
        for hop in context.redirect_chain.iter().skip(1) {
            let next = hop["url"]
                .as_str()
                .filter(|raw| eligible_resource(raw, self.hostname))
                .map(|raw| self.filter.normalize_url(raw));
            if let Some(target) = &next {
                self.index
                    .source_from(target, "redirect", previous.as_deref())?;
            }
            previous = next;
        }
        if self.use_html_base || context.has("base[href]") {
            for (url, element) in context.raw_discovery_elements() {
                if self.filter.excluded_by(element).is_some() {
                    continue;
                }
                let nofollow = crate::context::has_link_rel(element, "nofollow");
                self.discover_link(&from, url.as_str(), parent + 1, nofollow)?;
            }
        } else if self.filter.has_link_rules() {
            for (link, element) in context.links_with_elements() {
                if link.is_internal && self.filter.excluded_by(element).is_none() {
                    self.discover_link(&from, &link.href, parent + 1, link.is_no_follow)?;
                }
            }
        } else {
            for link in context.links.iter().filter(|link| link.is_internal) {
                self.discover_link(&from, &link.href, parent + 1, link.is_no_follow)?;
            }
        }
        if let Some(href) = context.attr("link[rel=\"canonical\"]", "href")
            && let Ok(url) = context.document_url().join(&href)
        {
            let normalized = self.filter.normalize_url(url.as_str());
            if eligible_resource(&normalized, self.hostname) {
                self.index
                    .source_from(&normalized, "canonical", Some(&from))?;
                if self.filter.should_crawl(&normalized) && self.permitted(&normalized)? {
                    self.enqueue(normalized, parent + usize::from(self.max_depth.is_some()))?;
                }
            }
        }
        for link in context.crawl_rendered_links.iter().flatten() {
            self.discover_extra(
                &link.href,
                "javascript",
                Some(&from),
                parent + 1,
                link.is_no_follow,
            )?;
        }
        Ok(())
    }

    fn discover_link(&mut self, from: &str, raw: &str, depth: usize, nofollow: bool) -> Result<()> {
        let normalized = self.filter.normalize_url(raw);
        if eligible_resource(&normalized, self.hostname)
            && (!self.use_html_base || crate::context::validate_url(&normalized).is_ok())
        {
            self.index.source_from(&normalized, "link", Some(from))?;
            if !nofollow && self.filter.should_crawl(&normalized) && self.permitted(&normalized)? {
                self.enqueue(normalized, depth)?;
            }
        }
        Ok(())
    }

    fn landing_pages(&mut self, options: &CrawlOptions) -> Result<()> {
        for (url, sources) in &options.landing_pages {
            if let Some(source) = sources.first()
                && !self.discover_extra(url, source, None, 0, false)?
            {
                self.index
                    .extra(&self.filter.normalize_url(url), Some("filtered"))?;
            }
        }
        Ok(())
    }

    fn sitemap(&mut self, inventory: &SitemapResult) -> Result<usize> {
        let mut outside = 0;
        if let Some(rows) = &inventory.rows {
            rows.visit(|raw| {
                if !self.discover_extra(raw, "sitemap", None, 0, false)? {
                    outside += 1;
                }
                Ok(())
            })?;
        }
        Ok(outside)
    }
    fn sitemap_urls(&mut self, urls: &sitemap::Rows) -> Result<()> {
        urls.history(|raw| {
            self.discover_extra(raw, "sitemap", None, 0, false)
                .map(|_| ())
        })
    }
}

fn render_discovery_eligible(context: &Context) -> bool {
    (200..300).contains(&context.status)
        && !context.html.trim().is_empty()
        && context.header("content-type").is_none_or(|value| {
            let media_type = value.split(';').next().unwrap_or("").trim();
            ["text/html", "application/xhtml+xml", ""]
                .iter()
                .any(|expected| media_type.eq_ignore_ascii_case(expected))
        })
}

#[derive(Default)]
struct MeasuredDiscovery {
    rendered: usize,
    render_eligible: usize,
}

impl MeasuredDiscovery {
    fn record(
        &mut self,
        index: &Inventory,
        context: &Context,
        filter: &UrlFilter,
        origin: &url::Origin,
    ) -> Result<()> {
        let destination = context.document_url();
        index.measured(
            context.url.as_str(),
            &filter.normalize_url(destination.as_str()),
        )?;
        self.rendered += usize::from(context.crawl_rendered_links.is_some());
        self.render_eligible +=
            usize::from(destination.origin() == *origin && render_discovery_eligible(context));
        Ok(())
    }
}

fn restore_context(
    page: &Value,
    url: Url,
    fetcher: &Fetcher,
    filter: &UrlFilterOptions,
    discover_javascript: bool,
    budget: &MemoryBudget,
) -> Result<Context> {
    let lease = crate::crawl_store::reserve_restored_page(page, &url, budget)?;
    let html = page["html"].as_str().unwrap_or("").to_owned();
    let headers = page["headers"]
        .as_object()
        .map(|headers| {
            headers
                .iter()
                .filter_map(|(name, value)| {
                    value
                        .as_str()
                        .map(|value| (name.to_owned(), value.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    let fetched = FetchedPage {
        url,
        bytes: Vec::new(),
        html,
        headers,
        status: page["status"].as_u64().unwrap_or(200) as u16,
        response_time_ms: page["loadTime"].as_f64().unwrap_or(0.),
        redirect_chain: page["redirectChain"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    };
    let mut context = Context::from_page(fetched, fetcher.clone());
    context.url_filter_options = filter.clone();
    context.cwv = page.get("cwv").cloned();
    context.render_diagnostics = page.get("renderDiagnostics").cloned();
    context.capture_lease = Some(lease);
    if let Some(rendered) = page["renderedHtml"].as_str() {
        context.admit_rendered_document(rendered)?;
        context.rendered_html = Some(rendered.to_owned());
        context.mobile_html = page["mobileHtml"].as_str().map(str::to_owned);
        context.probes = page.get("probes").cloned();
    }
    let links = crate::crawl_store::stored_links(page)?;
    if discover_javascript {
        context.crawl_rendered_links = links;
    }
    if let Some(cookies) = page.get("cookies") {
        context.cookies = cookies.as_array().cloned();
    }
    context.restore_privacy(page);
    Ok(context)
}

fn restored_snapshot_updates(
    saved: &Value,
    context: &Context,
    depth: usize,
) -> SnapshotPageUpdates {
    // The HTML remains in the journal. Only retain differences in the projection used by
    // resume, such as a normalized legacy URL, an omitted redirect chain or cookie evidence.
    let normalized = snapshot_page_with_html(context, depth, Value::Null);
    let normalized = normalized.as_object().expect("snapshot page is an object");
    let saved_fields = saved
        .as_object()
        .expect("stored page with a URL is an object");
    let mut changes = saved_fields
        .keys()
        // Preserve recorded links even when this invocation does not use JS discovery.
        .filter(|key| key.as_str() != "crawlRenderedLinks" && !normalized.contains_key(*key))
        .map(|key| (key.to_owned(), FieldUpdate::Remove))
        .collect::<Vec<_>>();
    for (key, value) in normalized {
        if key == "html" {
            if saved["html"].as_str().is_none() {
                changes.push((
                    key.to_owned(),
                    FieldUpdate::Set(Value::String(String::new())),
                ));
            }
        } else if saved_fields.get(key) != Some(value) {
            changes.push((key.to_owned(), FieldUpdate::Set(value.clone())));
        }
    }
    changes
}

fn rendered_links(
    context: &mut Context,
    filter: &UrlFilter,
    origin: &url::Origin,
) -> Result<Option<Vec<LinkInfo>>> {
    if !render_discovery_eligible(context) || &context.document_url().origin() != origin {
        return Ok(None);
    }
    // Preserve first-seen order and let a follow occurrence replace a
    // nofollow without moving the row. The raw comparison includes links
    // with removable fragments or query parameters before normalization.
    let db = crate::resource::scratch()?;
    db.execute_batch(
        "CREATE TABLE raw(url TEXT PRIMARY KEY, nofollow INTEGER) WITHOUT ROWID;
         CREATE TABLE rendered(url TEXT UNIQUE, label TEXT, nofollow INTEGER, chrome INTEGER);",
    )?;
    let mut raw = db.prepare(
        "INSERT INTO raw VALUES(?1,?2) ON CONFLICT(url) DO UPDATE SET nofollow=0 WHERE excluded.nofollow=0",
    )?;
    for (url, element) in context.raw_discovery_elements() {
        if filter.excluded_by(element).is_some() {
            continue;
        }
        let nofollow = crate::context::has_link_rel(element, "nofollow");
        // Normalization can only remove bytes after the path.
        if url[..url::Position::AfterPath].len() <= crate::context::MAX_URL_BYTES {
            raw.execute(rusqlite::params![
                filter.normalize_url(url.as_str()),
                nofollow
            ])?;
        }
    }
    let rendered_url = context
        .render_diagnostics
        .as_ref()
        .and_then(|diagnostics| diagnostics["documentUrl"].as_str())
        .map_or_else(
            || filter.normalize_url(context.document_url().as_str()),
            |url| filter.normalize_url(url),
        );
    let mut add = db.prepare(
        "INSERT INTO rendered SELECT ?1,?2,?3,?4 WHERE NOT EXISTS
         (SELECT 1 FROM raw WHERE url=?1 AND (nofollow=0 OR ?3))
         ON CONFLICT(url) DO UPDATE SET label=excluded.label,nofollow=0,chrome=excluded.chrome
         WHERE rendered.nofollow=1 AND excluded.nofollow=0",
    )?;
    if !context.visit_rendered_anchors(|url, element| {
        if filter.excluded_by(element).is_some() {
            return Ok(());
        }
        if url.as_str().len() > crate::context::MAX_URL_BYTES
            || crate::context::validate_url(url.as_str()).is_err()
            || &url.origin() != origin
        {
            return Ok(());
        }
        let normalized = filter.normalize_url(url.as_str());
        if normalized != rendered_url
            && eligible_resource(&normalized, url.host_str().unwrap_or_default())
        {
            let link = crate::context::link_info(url, element, true);
            add.execute(rusqlite::params![
                normalized,
                link.text,
                link.is_no_follow,
                link.in_chrome
            ])?;
        }
        Ok(())
    })? {
        return Ok(None);
    }
    // Charge the exact number of retained structs and string bytes before
    // constructing the capture. The lease follows the context into the spool.
    let (count, bytes): (usize,usize) = db.query_row(
        "SELECT count(*),coalesce(sum(length(CAST(url AS BLOB))+length(CAST(label AS BLOB))),0) FROM rendered",
        [], |row| Ok((row.get(0)?,row.get(1)?)),
    )?;
    if count > 0 {
        let size = count
            .checked_mul(std::mem::size_of::<LinkInfo>() + 64)
            .and_then(|n| n.checked_add(bytes))
            .ok_or_else(|| anyhow!("resource-exhausted: rendered link size overflow"))?;
        context
            .capture_lease
            .as_mut()
            .ok_or_else(|| anyhow!("Missing capture reservation"))?
            .grow("rendered discovery links", size)?;
    }
    let mut links = Vec::with_capacity(count);
    let mut read = db.prepare("SELECT url,label,nofollow,chrome FROM rendered ORDER BY rowid")?;
    let mut rows = read.query([])?;
    while let Some(row) = rows.next()? {
        links.push(LinkInfo {
            href: row.get(0)?,
            text: row.get(1)?,
            is_internal: true,
            is_no_follow: row.get(2)?,
            in_chrome: row.get(3)?,
        });
    }
    Ok(Some(links))
}

#[derive(Default, serde::Serialize)]
struct DiscoveryCoverage {
    eligible: usize,
    measured: usize,
    unmeasured: usize,
}

impl DiscoveryCoverage {
    fn record(&mut self, measured: bool) {
        self.eligible += 1;
        if measured {
            self.measured += 1;
        } else {
            self.unmeasured += 1;
        }
    }
}

#[derive(Clone)]
struct CrawlNavigation {
    start: Url,
    filter: UrlFilter,
    robots: Option<Matcher>,
}

impl CrawlNavigation {
    fn allows(&self, destination: &Url) -> bool {
        destination.origin() == self.start.origin()
            && eligible_resource(
                destination.as_str(),
                self.start.host_str().unwrap_or_default(),
            )
            && self.filter.should_crawl(destination.as_str())
            && self.robots.as_ref().is_none_or(|policy| {
                policy.allows_link(&self.start, destination, self.filter.options())
            })
    }
}

fn sitemap_interrupted(inventory: &SitemapResult) -> bool {
    inventory.gaps.iter().any(|gap| gap["kind"] == "deadline")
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
        json!({"phase":"crawling","crawl":{"crawled":pages,"total":records.max(records.saturating_add(queue).saturating_add(active).min(max)),"currentUrl":url,"discovered":visited,"maxPages":max,"done":done}}),
    );
}
fn wait_turn(
    until: Instant,
    pacing: &Mutex<Pacing>,
    host: &str,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    (global_delay_ms, host_delay_ms): (u64, u64),
    transport: Option<&Fetcher>,
) -> Result<Option<(Instant, Option<crate::context::SlotGuard>)>> {
    let mut slot = None;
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
            if let Some(fetcher) = transport
                && slot.is_none()
            {
                // Late browser requests and initial HTML share one host budget.
                // Never block under the pacing lock. Recheck delays after admission.
                drop(pacing);
                slot = match fetcher.take_slot(host, deadline) {
                    Ok(guard) => Some(guard),
                    Err(_) if deadline.is_some_and(|d| Instant::now() >= d) => return Ok(None),
                    Err(error) => return Err(error),
                };
                continue;
            }
            pacing.last_global = Some(now);
            pacing.last_host.insert(host.into(), now);
            return Ok(Some((now, slot)));
        }
        drop(pacing);
        drop(slot.take());
        std::thread::sleep((allowed - now).min(Duration::from_millis(20)));
    }
}
// Both factors fit u64 on supported targets. Widen before multiplying.
pub(crate) fn projected_delay_ms(delay_ms: u64, pages: usize) -> u128 {
    u128::from(delay_ms) * pages.saturating_sub(1) as u128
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
    let projected_ms = projected_delay_ms(delay.max(options.per_host_delay_ms), options.max_pages);
    report["crawlDelay"] = json!({"host":host(start.as_str()),"delayMs":delay,"requestedMs":requested,"capped":requested>delay,"projectedMs":u64::try_from(projected_ms).ok()});
    callback(json!({"event":"crawl-delay","notice":report["crawlDelay"]}));
    delay
}
pub fn rate_limited_message(host: &str, status: u16, last: Option<u64>) -> String {
    let wait = last
        .map(|s| format!("; it last asked to wait {s} s"))
        .unwrap_or_default();
    if status == 503 {
        format!(
            "{host} answered 503 Service Unavailable to all 4 requests{wait}. The site may be down or shedding load. Nothing was saved."
        )
    } else {
        format!(
            "{host} is limiting how fast the auditor can request pages (HTTP {status} to all 4 requests{wait}). Nothing was saved."
        )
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
        start_url,
        (options, None),
        fetcher,
        cancel,
        renderer
            .map(adapt_renderer)
            .as_ref()
            .map(|r| r as &AuditRenderer),
        None,
        callback,
    )
}

/// Limit scheduling to the selected depth in a linked crawl. Sitemap seeds start at zero.
pub fn crawl_depth_limited(
    start_url: &str,
    options: &CrawlOptions,
    max_depth: usize,
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    renderer: Option<&PageRenderer<'_>>,
    callback: impl FnMut(Value),
) -> Result<CrawlOutcome> {
    crawl_with_journal(
        start_url,
        (options, Some(max_depth)),
        fetcher,
        cancel,
        renderer
            .map(adapt_renderer)
            .as_ref()
            .map(|r| r as &AuditRenderer),
        None,
        callback,
    )
}

pub(crate) fn crawl_with_journal(
    start_url: &str,
    scope: (&CrawlOptions, Option<usize>),
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    renderer: Option<&AuditRenderer<'_>>,
    journal: Option<&CrawlJournal>,
    callback: impl FnMut(Value),
) -> Result<CrawlOutcome> {
    let (outcome, _) = crawl_internal(
        start_url,
        scope,
        fetcher,
        cancel,
        renderer,
        CrawlPersistence::Materialized(journal),
        callback,
    )?;
    Ok(outcome)
}

pub(crate) fn crawl_journal_only(
    start_url: &str,
    scope: (&CrawlOptions, Option<usize>),
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    renderer: Option<&AuditRenderer<'_>>,
    journal: &CrawlJournal,
    callback: impl FnMut(Value),
) -> Result<(CrawlOutcome, JournalPages)> {
    let (outcome, pages) = crawl_internal(
        start_url,
        scope,
        fetcher,
        cancel,
        renderer,
        CrawlPersistence::JournalOnly(journal),
        callback,
    )?;
    Ok((
        outcome,
        pages.expect("journal-only crawl tracks exported pages"),
    ))
}

pub(crate) fn crawl_with_page_spool(
    start_url: &str,
    scope: (&CrawlOptions, Option<usize>),
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    renderer: Option<&AuditRenderer<'_>>,
    (spool, journal): (&mut PageSpool, Option<&CrawlJournal>),
    callback: impl FnMut(Value),
) -> Result<CrawlOutcome> {
    anyhow::ensure!(spool.is_empty(), "Captured page spool is already populated");
    let (outcome, _) = crawl_internal(
        start_url,
        scope,
        fetcher,
        cancel,
        renderer,
        CrawlPersistence::Spooled(spool, journal),
        callback,
    )?;
    Ok(outcome)
}

enum CrawlPersistence<'a> {
    Materialized(Option<&'a CrawlJournal>),
    JournalOnly(&'a CrawlJournal),
    Spooled(&'a mut PageSpool, Option<&'a CrawlJournal>),
}

fn crawl_internal(
    start_url: &str,
    (options, max_depth): (&CrawlOptions, Option<usize>),
    fetcher: Fetcher,
    cancel: Arc<AtomicBool>,
    renderer: Option<&AuditRenderer<'_>>,
    persistence: CrawlPersistence<'_>,
    mut callback: impl FnMut(Value),
) -> Result<(CrawlOutcome, Option<JournalPages>)> {
    if options.max_pages == 0 {
        bail!("Crawler max_pages must be at least 1")
    }
    if options.concurrency == 0 || options.per_host_concurrency == Some(0) {
        bail!("Crawler page/concurrency limits must be positive")
    }
    stopped(&cancel)?;
    let admission = MemoryBudget::new(renderer.is_some(), options.memory_budget_bytes)?;
    crate::resource::telemetry::bind(&admission);
    let materialize = matches!(persistence, CrawlPersistence::Materialized(_));
    let (journal, mut journal_pages, mut spool) = match persistence {
        CrawlPersistence::Materialized(journal) => (journal, None, None),
        CrawlPersistence::JournalOnly(journal) => {
            (Some(journal), Some(JournalPages::new(&admission)), None)
        }
        CrawlPersistence::Spooled(spool, journal) => (journal, None, Some(spool)),
    };
    if let Some(spool) = spool.as_deref_mut() {
        spool.budget = admission.clone();
    }
    fetcher.configure_cache(options.memory_budget_bytes)?;
    let started = Instant::now();
    let start = crate::context::validate_url(start_url)?;
    let filter = UrlFilter::new(options.filter.clone())?;
    let entry = filter.normalize_url(start_url);
    let list = !options.seed_urls.is_empty();
    let sitemap_only = options.sitemap_only;
    anyhow::ensure!(
        !sitemap_only || (!list && sitemap::sitemap_location(start_url).is_some()),
        "Invalid sitemap scope"
    );
    let linked = !list && !sitemap_only;
    anyhow::ensure!(
        options.landing_pages.is_empty()
            || (linked && options.respect_robots && fetcher.simulated_robots.is_none()),
        "Landing pages require a linked crawl with live robots checks"
    );
    let max_depth = match options.resume.as_ref().filter(|_| !list) {
        Some(snapshot) => {
            let saved = snapshot["maxDepth"].as_u64().map(|n| n as usize);
            anyhow::ensure!(
                max_depth.is_none() || max_depth == saved,
                "The resumed crawl's maximum depth cannot change"
            );
            saved
        }
        None => max_depth.filter(|_| !list),
    };
    if max_depth.is_some_and(|depth| depth > MAX_CRAWL_DEPTH) {
        return Err(anyhow!(
            "Maximum crawl depth must be between 0 and {MAX_CRAWL_DEPTH}"
        ));
    }
    let discover_sitemaps = sitemap_only || (!list && options.discover_sitemaps);
    let discover_javascript = linked && renderer.is_some();
    let checkpoint = journal.is_none().then_some(options.resume.as_ref()).flatten().map(|snapshot| {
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
        });
    let saved_journal_entry = journal
        .map(|journal| {
            journal.find_first_page(&admission, |page| {
                page["url"]
                    .as_str()
                    .is_some_and(|url| filter.normalize_url(url) == entry)
            })
        })
        .transpose()?
        .flatten();
    let saved_entry = saved_journal_entry
        .as_ref()
        .map(|(page, _charge)| page)
        .or_else(|| {
            checkpoint
                .as_ref()
                .and_then(|value| value["pages"].as_array())
                .and_then(|pages| {
                    pages.iter().find(|page| {
                        page["url"]
                            .as_str()
                            .is_some_and(|url| filter.normalize_url(url) == entry)
                    })
                })
        });
    if journal.is_some() {
        if let Some(saved) = saved_entry {
            let chain = saved["redirectChain"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            fetcher.restore_entry_redirects(start_url, chain)?;
        } else if linked {
            fetcher.pin_entry_redirects(start_url)?;
        }
    }
    let successful_entry = saved_entry.filter(|page| {
        page["status"]
            .as_u64()
            .is_some_and(|code| (200..300).contains(&code))
    });
    let saved_success = successful_entry.is_some();
    let mut effective_start = successful_entry
        .filter(|_| !list)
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
    drop(saved_journal_entry);
    let mut hostname = effective_start.host_str().unwrap().to_owned();
    let mut robots_resource =
        if options.respect_robots || options.collect_sitemap || discover_sitemaps {
            load_robots(&fetcher, &effective_start, options, &admission)?
        } else {
            RobotsResource::default()
        };
    let live = robots_resource.matcher(options, &admission)?;
    let mut robots = if let Some(text) = &fetcher.simulated_robots {
        let matcher = Matcher::new(text, &options.user_agent, &admission)?;
        if !matcher.is_allowed(&entry) {
            bail!("The simulated robots.txt policy disallows the starting URL");
        }
        Some(matcher)
    } else {
        live.clone()
    };
    let live = fetcher.simulated_robots.as_ref().and(live);
    let policy_checkpoint = journal
        .filter(|_| spool.is_some())
        .map(CrawlJournal::ready_connection);
    let policies = Policies::new(policy_checkpoint)?;
    policies.insert(
        &effective_start.origin().ascii_serialization(),
        &robots_resource,
        &admission,
        policy_checkpoint,
    )?;
    let mut observations = json!({"maxPages":options.max_pages,"renderRequested":renderer.is_some(),"robotsEnforced":options.respect_robots,"samples":{}});
    let mut report = json!({"rateLimitedPages":[],"rateLimitedHosts":[],"notFetched":[],"abandonedHosts":[],"crawlDelay":null,"stoppedByDeadline":false});
    let mut crawl_delay = apply_crawl_delay(
        options,
        robots.as_deref(),
        &effective_start,
        &mut report,
        &mut callback,
    );
    let scratch;
    let connection = match journal {
        Some(journal) => journal.ready_connection(),
        None => {
            scratch = crate::resource::temporary_database()?;
            scratch.execute_batch(crate::crawl_store::RETRY_SCHEMA)?;
            &scratch
        }
    };
    let mut queue = CrawlQueue::new(connection, max_depth.is_some())?;
    let mut index = Inventory::new()?;
    if checkpoint.is_some()
        && let Some(snapshot) = &options.resume
    {
        // Replaying the frontier can visit sitemap seeds after later links.
        index.restore_discovery(snapshot)?;
    }
    let mut pages = vec![];
    let mut measured_discovery = (discover_sitemaps
        || discover_javascript
        || !options.landing_pages.is_empty()
        || max_depth.is_some())
    .then(MeasuredDiscovery::default);
    let mut hosts = HashMap::new();
    let mut host_order = vec![];
    let mut restore_record = |record: Value| {
        let url = record["url"]
            .as_str()
            .ok_or_else(|| anyhow!("Stored crawl record has no URL"))?;
        let key = host(url);
        hosts
            .entry(key.clone())
            .or_insert_with(|| {
                host_order.push(key);
                HostState::default()
            })
            .observe(&record);
        if materialize && record["rateLimited"] == true {
            report["rateLimitedPages"]
                .as_array_mut()
                .unwrap()
                .push(json!(url));
        }
        index.set(
            DEPTH,
            url,
            &json!(record["depth"].as_u64().unwrap_or_default()),
        )?;
        index.append(&record)?;
        Ok(())
    };
    if let Some(journal) = journal {
        journal.visit_records_in(&admission, &mut restore_record)?;
    } else if let Some(snapshot) = &checkpoint {
        for record in snapshot["pageRecords"].as_array().into_iter().flatten() {
            restore_record(record.clone())?;
        }
    }

    if list && (journal.is_some() || checkpoint.is_some()) {
        for seed in &options.seed_urls {
            index.set("seed", &filter.normalize_url(seed), &Value::Bool(true))?;
        }
    }
    let mut register_restored_page = |page: Value| -> Result<()> {
        let url = page["url"].as_str().map(|raw| filter.normalize_url(raw));
        let url = match url {
            Some(url)
                if (if list {
                    index.get("seed", &url)? == true
                } else {
                    url == entry || eligible_resource(&url, &hostname)
                }) && queue.mark_visited(&url)? =>
            {
                url
            }
            _ => {
                anyhow::ensure!(spool.is_none(), "Invalid or duplicate committed audit URL");
                if journal_pages.is_some() {
                    index.save_replay(None)?;
                }
                return Ok(());
            }
        };
        let parsed = Url::parse(&url)?;
        let status = page["status"].as_u64().unwrap_or(200) as u16;
        if linked && url == entry && (200..300).contains(&status) {
            let chain = page["redirectChain"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let destination = crate::context::final_response_url(&parsed, chain);
            queue.mark_visited(&filter.normalize_url(destination.as_str()))?;
        }
        index.set(DEPTH, &url, &json!(page["depth"].as_u64().unwrap_or(0)))?;
        if let Some(spool) = spool.as_deref_mut() {
            spool.restore_capture(page, &fetcher, &options.filter)?;
        } else if journal_pages.is_some() {
            index.save_replay(Some(parsed.as_str()))?;
        } else {
            pages.push(restore_context(
                &page,
                parsed,
                &fetcher,
                &options.filter,
                discover_javascript,
                &admission,
            )?);
        }
        Ok(())
    };
    if let Some(journal) = journal {
        journal.visit_pages_in(&admission, &mut register_restored_page)?;
    } else if let Some(snapshot) = &checkpoint {
        for page in snapshot["pages"].as_array().into_iter().flatten() {
            register_restored_page(page.clone())?;
        }
    }

    index.visit_records(|record| {
        if let Some(url) = record["url"].as_str() {
            queue.mark_visited(url)?;
        }
        Ok(())
    })?;
    if linked {
        let mut restore_pending = |url: &str, depth: usize| {
            if (url == entry || eligible_resource(url, &hostname))
                && (url == entry || robots.as_ref().is_none_or(|policy| policy.is_allowed(url)))
                && queue.mark_visited(url)?
            {
                index.set(DEPTH, url, &json!(depth))?;
                queue.push_back(url, depth)?;
            }
            Ok(())
        };
        if let Some(journal) = journal {
            journal.visit_frontier(&mut restore_pending)?;
        } else if let Some(snapshot) = &checkpoint {
            for item in snapshot["frontier"].as_array().into_iter().flatten() {
                let url = item["url"]
                    .as_str()
                    .ok_or_else(|| anyhow!("Queued crawl record has no URL"))?;
                restore_pending(url, item["depth"].as_u64().unwrap_or_default() as usize)?;
            }
        }

        index.source(&entry, "entry")?;
    }
    for (url, sources) in &options.landing_pages {
        let key = filter.normalize_url(url);
        for source in sources {
            index.source(&key, source)?;
        }
    }
    let previous_sitemap_urls = sitemap::Rows::new()?;
    let mut retained = crate::resource::OwnedDocument::new(admission.clone());
    let mut early_sitemap = if discover_sitemaps {
        journal
            .map(|j| j.sitemap_discovery(&filter, &previous_sitemap_urls, &mut retained))
            .transpose()?
            .flatten()
    } else {
        None
    };
    if early_sitemap.as_ref().is_some_and(sitemap_interrupted) {
        if let Some(rows) = early_sitemap.take().and_then(|inv| inv.rows) {
            rows.visit(|url| previous_sitemap_urls.remember(&filter.normalize_url(url), url))?;
        }
        retained = retained.sibling();
    }
    let blocked_sample = std::cell::OnceCell::new();
    let mut replay_discovery = |context: &Context| -> Result<usize> {
        if !linked {
            return index.depth(context.url.as_str());
        }
        let mut discovery = Discovery {
            hostname: &hostname,
            origin: &effective_start.origin(),
            filter: &filter,
            robots: robots.as_deref(),
            queue: &mut queue,
            index: &index,
            max_depth,
            use_html_base: discover_javascript,
            blocked_sample: &blocked_sample,
        };
        if context.url.as_str() == entry && (200..300).contains(&context.status) {
            discovery.landing_pages(options)?;
        }
        discovery.discover(context)?;
        // Recreate the same source order as the initial crawl, before later pages add links.
        if context.url.as_str() == entry && (200..300).contains(&context.status) {
            discovery.sitemap_urls(&previous_sitemap_urls)?;
            if let Some(inventory) = &early_sitemap {
                discovery.sitemap(inventory)?;
            }
        }
        if let Some(measured) = &mut measured_discovery {
            measured.record(&index, context, &filter, &effective_start.origin())?;
        }
        index.depth(context.url.as_str())
    };
    if let (Some(journal), Some(journal_pages)) = (journal, &mut journal_pages) {
        journal.visit_pages_in(&admission, |page| {
            let Some(url) = index.replay(journal_pages.rows + 1)? else {
                index.save_updates(None)?;
                journal_pages.rows += 1;
                return Ok(());
            };
            let url = Url::parse(&url)?;
            let context = restore_context(
                &page,
                url,
                &fetcher,
                &options.filter,
                discover_javascript,
                &admission,
            )?;
            let depth = replay_discovery(&context)?;
            journal_pages.keep(
                &index,
                context.url.as_str() == entry,
                restored_snapshot_updates(&page, &context, depth),
            )?;
            Ok(())
        })?;
    } else if let Some(spool) = spool.as_deref() {
        if journal.is_some() {
            spool.finish_replay()?;
            for ordinal in 0..spool.len() {
                stopped(&cancel)?;
                replay_discovery(&spool.read(ordinal)?)?;
            }
        }
    } else {
        for context in &pages {
            replay_discovery(context)?;
        }
    }
    let mut measured_pages = spool.as_deref().map_or_else(
        || {
            journal_pages
                .as_ref()
                .map_or(pages.len(), JournalPages::len)
        },
        PageSpool::len,
    );
    if list {
        let mut cached = None::<(String, Matcher)>;
        for seed in &options.seed_urls {
            let url = filter.normalize_url(seed);
            index.set(DEPTH, &url, &json!(0))?;
            index.source(&url, "import")?;
            let parsed = crate::context::validate_url(&url)?;
            let origin = parsed.origin().ascii_serialization();
            let policy = if !options.respect_robots {
                None
            } else if parsed.origin() == effective_start.origin() {
                robots.as_deref()
            } else {
                if cached.as_ref().is_none_or(|(key, _)| *key != origin) {
                    stopped(&cancel)?;
                    drop(cached.take());
                    if options.deadline.is_some_and(|d| Instant::now() >= d) {
                        report["stoppedByDeadline"] = json!(true);
                    } else {
                        let matcher = match policies.matcher(&origin, options, &admission)? {
                            Some(matcher) => Some(matcher),
                            None => {
                                let resource = load_robots(&fetcher, &parsed, options, &admission)?;
                                policies.insert(
                                    &origin,
                                    &resource,
                                    &admission,
                                    policy_checkpoint,
                                )?;
                                resource.matcher(options, &admission)?
                            }
                        };
                        cached = matcher.map(|matcher| (origin, matcher));
                    }
                }
                cached.as_ref().map(|(_, matcher)| &**matcher)
            };
            if policy.is_some_and(|policy| !policy.is_allowed(&url)) && queue.mark_visited(&url)? {
                crate::run_diagnostics::observe(
                    &mut observations,
                    "robots",
                    &url,
                    json!("disallowed"),
                    &mut callback,
                );
                index.append(&json!({"url":url,"blocked":true,"depth":0}))?;
            }
        }
        // Recheck each origin before restoring retry priority. Never dispatch
        // a stale queued URL that is now blocked or outside the seed list.
        if let Some(journal) = journal {
            journal.visit_frontier(|url, _| {
                if index.get("seed", url)? == true && queue.mark_visited(url)? {
                    queue.push_back(url, 0)?;
                }
                Ok(())
            })?;
        }
        for seed in &options.seed_urls {
            let url = filter.normalize_url(seed);
            if queue.mark_visited(&url)? {
                queue.push_back(&url, 0)?;
            }
        }
    } else if linked && queue.mark_visited(&entry)? {
        index.set(DEPTH, &entry, &json!(0))?;
        queue.push_front(&entry, 0)?;
    }
    if let Some(journal) = journal {
        queue.enqueue_in_journal(journal)?;
    }
    let mut pacing = Pacing::default();
    if journal.is_none()
        && let Some(snapshot) = &options.resume
    {
        let local_limit = options
            .per_host_delay_ms
            .max(crawl_delay)
            .saturating_add(MAX_BACKOFF_MS);
        queue.restore_retries(
            snapshot,
            options
                .max_retry_after_ms
                .max(local_limit)
                .max(options.delay_ms),
        )?;
    }
    queue.restore_backoff(&mut hosts, &mut host_order, &mut pacing)?;
    let pacing = Arc::new(Mutex::new(pacing));
    let mut load_discovery_sitemap =
        |start: &Url, body: Option<&str>, robots: Option<&RobotsMatcher>, crawl_delay: u64| {
            sitemap::fetch_sitemap_for_crawl(
                &fetcher,
                start.as_str(),
                if sitemap_only {
                    sitemap::Roots::Explicit
                } else {
                    sitemap::Roots::Automatic(body)
                },
                options.deadline,
                &mut retained,
                |url| {
                    if url.origin() != start.origin()
                        || robots.is_some_and(|policy| !policy.is_allowed(url.as_str()))
                    {
                        return Ok(false);
                    }
                    // Metadata checks stay outside frontier pacing unless robots.txt requests a delay.
                    if !discover_sitemaps && crawl_delay == 0 {
                        return Ok(true);
                    }
                    Ok(wait_turn(
                        Instant::now(),
                        &pacing,
                        &host(url.as_str()),
                        &cancel,
                        options.deadline,
                        (options.delay_ms, options.per_host_delay_ms.max(crawl_delay)),
                        None,
                    )?
                    .is_some())
                },
            )
        };
    let mut outside_sitemap_scope = 0;
    if discover_sitemaps && (saved_success || sitemap_only) {
        if early_sitemap.is_none() {
            callback(json!({"activity":"Discovering sitemap URLs…"}));
            let inventory = load_discovery_sitemap(
                &effective_start,
                robots_resource.body.as_deref(),
                robots.as_deref(),
                crawl_delay,
            )?;
            if let Some(journal) = journal {
                journal.save_sitemap_discovery(&inventory, &previous_sitemap_urls)?;
            }
            early_sitemap = Some(inventory);
        }
        let mut discovery = Discovery {
            hostname: &hostname,
            origin: &effective_start.origin(),
            filter: &filter,
            robots: robots.as_deref(),
            queue: &mut queue,
            index: &index,
            max_depth,
            use_html_base: discover_javascript,
            blocked_sample: &blocked_sample,
        };
        discovery.sitemap_urls(&previous_sitemap_urls)?;
        if let Some(inventory) = &early_sitemap {
            outside_sitemap_scope = discovery.sitemap(inventory)?;
        }
        if sitemap_only && queue.len() == 0 && index.is_empty() {
            let gaps = &early_sitemap.as_ref().unwrap().gaps;
            anyhow::bail!(
                "no-pages: No eligible URLs in the supplied sitemap. {}",
                sitemap::describe_sitemap_gaps(gaps)
            );
        }
        if let Some(journal) = journal {
            queue.enqueue_in_journal(journal)?;
        }
    }
    let mut active = 0usize;
    let mut fatal = None;
    let slots = options
        .concurrency
        .min(admission.worker_capacity(renderer.is_some()));
    let host_limit = options.per_host_concurrency.unwrap_or(slots).min(slots);
    std::thread::scope(|scope| -> Result<()> {
        // Each worker can send a start, a settling notice and a terminal event.
        let (tx, rx) = mpsc::sync_channel(3 * slots);
        let overlap = renderer.is_some() && host_limit > 1 && host_limit < slots;
        let mut workers = Vec::new();
        let mut idle = Vec::new();
        let worker_stop = WorkerStop::default();
        let mut active_depth = None;
        let mut waiting = false;
        loop {
            let stopping = cancel.load(Ordering::Relaxed);
            if stopping {
                worker_stop.0.store(true, Ordering::Relaxed);
                if journal.is_none() || active == 0 {
                    stopped(&cancel)?;
                }
            }
            let deadline_hit = options.deadline.is_some_and(|d| Instant::now() >= d);
            if deadline_hit {
                report["stoppedByDeadline"] = json!(true);
            }
            if index.len() >= options.max_pages && active == 0 {
                break;
            }
            admission.refresh();
            let mut out_of_memory = false;
            while !deadline_hit
                && !cancel.load(Ordering::Relaxed)
                && active < slots
                && active < options.max_pages.saturating_sub(index.len())
                && queue.len() != 0
            {
                let next_depth = queue.next_depth();
                if active != 0 && next_depth != active_depth {
                    break;
                }
                // Keep the ordinary slots usable even when there is no room
                // to overlap another navigation with a settling page.
                if overlap && active >= host_limit && !admission.has_render_headroom() {
                    break;
                }
                let Some(reservation) = admission.reserve_page() else {
                    out_of_memory = true;
                    break;
                };
                let stack = if idle.is_empty() {
                    let Some(stack) = admission.reserve_stack() else {
                        out_of_memory = true;
                        break;
                    };
                    Some(stack)
                } else {
                    None
                };
                let Some((url, h)) = queue.pop_dispatchable(&hosts, host_limit)? else {
                    break;
                };
                if !hosts.contains_key(&h) {
                    host_order.push(h.clone());
                    hosts.insert(h.clone(), Default::default());
                }
                let state = hosts.get_mut(&h).unwrap();
                if state.abandoned {
                    index.defer(&url)?;
                    if materialize {
                        report["notFetched"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!(url));
                    }
                    continue;
                }
                state.active += 1;
                let host_delay = state.delay_ms(options, &h, &effective_start, crawl_delay);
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
                let worker_budget = admission.clone();
                let worker_cancel = worker_stop.0.clone();
                let mut worker_fetcher = fetcher.clone().with_worker_stop(worker_cancel.clone());
                if overlap {
                    // The shared HTML and browser gate uses crawl limits, not the
                    // external link probe limit on the original analysis fetcher.
                    worker_fetcher = worker_fetcher.with_crawl_limits(slots, host_limit);
                }
                if worker_fetcher.capture.is_some() {
                    let policy = robots.clone();
                    let scope = filter.clone();
                    let origin = effective_start.origin();
                    worker_fetcher.capture_policy = Some(Arc::new(move |u| {
                        u.origin() == origin
                            && scope.should_crawl(u.as_str())
                            && policy.as_ref().is_none_or(|r| r.is_allowed(u.as_str()))
                    }));
                }
                let extra_navigation = index.is_extra(&url)?;
                let navigation =
                    (extra_navigation || discover_javascript || fetcher.simulated_robots.is_some())
                        .then(|| CrawlNavigation {
                            start: effective_start.clone(),
                            filter: filter.clone(),
                            robots: robots.clone(),
                        });
                if let Some(policy) = navigation
                    .as_ref()
                    .filter(|_| extra_navigation || fetcher.simulated_robots.is_some())
                {
                    let policy = policy.clone();
                    worker_fetcher =
                        worker_fetcher.with_crawl_navigation(move |url| policy.allows(url));
                } else if linked
                    && url != entry
                    && let Some(policy) = robots.clone()
                {
                    // Ordinary linked crawls can also redirect into a disallowed path.
                    let start = effective_start.clone();
                    let filters = options.filter.clone();
                    worker_fetcher = worker_fetcher.with_crawl_navigation(move |next| {
                        policy.allows_link(&start, next, &filters)
                    });
                }
                let is_entry = url == entry;
                let worker_pacing = pacing.clone();
                let timeout = options.timeout_ms;
                let deadline = options.deadline;
                let global_delay = options.delay_ms;
                active_depth = next_depth;
                active += 1;
                let worker = if let Some(stack) = stack {
                    let index = workers.len();
                    workers.push(spawn_worker(scope, index, tx.clone(), stack)?);
                    index
                } else {
                    idle.pop().expect("an idle worker was reserved")
                };
                let job: Job<'_> = Box::new(move |notify| {
                    match wait_turn(
                        until,
                        &worker_pacing,
                        &h,
                        &worker_cancel,
                        deadline,
                        (global_delay, host_delay),
                        overlap.then_some(&worker_fetcher),
                    ) {
                        Ok(None) => Event::Deadline(url, reservation),
                        Ok(Some((_, slot))) => {
                            notify(Event::Started(url.clone()));
                            let fetched = worker_fetcher.fetch_crawl_page(&url, timeout, deadline);
                            drop(slot);
                            if deadline.is_some()
                                && fetched
                                    .as_ref()
                                    .is_err_and(|error| error.to_string().starts_with("abandoned:"))
                            {
                                drop(fetched);
                                return Event::Deadline(url, reservation);
                            }
                            let rendered = fetched
                                .as_ref()
                                .ok()
                                .filter(|p| !matches!(p.status, 429 | 503))
                                .and_then(|page| {
                                    renderer.map(|render| {
                                        let mut memory = CaptureMemory::new(reservation.budget.clone());
                                        let expired = || deadline.is_some_and(|end| Instant::now() >= end);
                                        let timeout_error = || Err(anyhow!(
                                                "timeout: Crawl collection budget expired before rendering"
                                            ));
                                        if expired() {
                                            return Box::new((timeout_error(), memory));
                                        }
                                        let mut render_fetcher = worker_fetcher.clone();
                                        if let Some(mut policy) = navigation {
                                            let initial = url.clone();
                                            // The HTTP entry redirect establishes the origin and its robots policy.
                                            let mut entry_hops = Vec::new();
                                            if is_entry
                                                && page.url.origin() != policy.start.origin()
                                            {
                                                entry_hops.extend(
                                                    page.redirect_chain
                                                        .iter()
                                                        .skip(1)
                                                        .filter_map(|hop| hop["url"].as_str())
                                                        .filter(|hop| {
                                                            Url::parse(hop).is_ok_and(|hop| {
                                                                hop.origin() != page.url.origin()
                                                            })
                                                        })
                                                        .map(str::to_owned),
                                                );
                                                policy.start = page.url.clone();
                                                if options.respect_robots {
                                                    policy.robots = match load_robots(
                                                        &worker_fetcher,
                                                        &page.url,
                                                        options,
                                                        &worker_budget,
                                                    ).and_then(|resource| resource.matcher(options, &worker_budget)) {
                                                        Ok(matcher) => matcher,
                                                        Err(error) => return Box::new((Err(error), memory)),
                                                    };
                                                }
                                            }
                                            render_fetcher = render_fetcher.with_crawl_navigation(
                                                move |destination| {
                                                    destination.as_str() == initial
                                                        || entry_hops
                                                            .iter()
                                                            .any(|hop| hop == destination.as_str())
                                                        || policy.allows(destination)
                                                },
                                            );
                                        }
                                        let result = if expired() {
                                            timeout_error()
                                        } else {
                                            render(&url, &render_fetcher, &mut memory, &|| {
                                                if overlap && (200..400).contains(&page.status) {
                                                    notify(Event::Settling(h.clone()));
                                                }
                                            })
                                        };
                                        Box::new((result, memory))
                                    })
                                });
                            Event::Finished(url, Box::new(fetched), rendered, reservation)
                        }
                        Err(error) => Event::Finished(url, Box::new(Err(error)), None, reservation),
                    }
                });
                workers[worker]
                    .jobs
                    .try_send(job)
                    .map_err(|_| anyhow!("Crawl worker unavailable"))?;
            }
            if active == 0 {
                if out_of_memory {
                    // A reduced target may no longer fit all idle stacks. Return
                    // them before deciding the next page cannot be admitted.
                    if workers.len() > 1 {
                        for worker in workers.drain(1..) {
                            drop(worker.jobs);
                            worker
                                .thread
                                .join()
                                .map_err(|_| anyhow!("Crawl worker panicked"))?;
                        }
                        idle.clear();
                        idle.push(0);
                        continue;
                    }
                    return Err(admission.exhausted());
                }
                break;
            }
            if let Some(login) = &fetcher.login {
                if login.stopped.load(std::sync::atomic::Ordering::Acquire) {
                    bail!(
                        "Private session ended. Check the signed-in element or reopen the browser."
                    );
                }
                let paused = login.waiting.load(std::sync::atomic::Ordering::Acquire);
                if paused != waiting {
                    waiting = paused;
                    callback(
                        json!({"activity":paused.then_some("Paused. Sign in in the separate browser window or cancel this audit.")}),
                    );
                }
            }
            let (worker, event) = match rx.recv_timeout(Duration::from_millis(25)) {
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("Crawler workers disconnected"),
                Ok(message) => message,
            };
            match event {
                Event::WorkerPanicked => bail!("Crawl worker panicked before completion"),
                Event::Started(url) => progress(
                    &mut callback,
                    CrawlCounts {
                        pages: measured_pages,
                        records: index.len(),
                        queue: queue.len(),
                        active,
                        visited: queue.visited_len(),
                        max: options.max_pages,
                    },
                    &url,
                    false,
                ),
                Event::Settling(h) => {
                    if !std::mem::replace(&mut workers[worker].settling, true) {
                        hosts.get_mut(&h).unwrap().settling += 1;
                    }
                }
                Event::Deadline(url, _reservation) => {
                    idle.push(worker);
                    active -= 1;
                    let state = hosts.get_mut(&host(&url)).unwrap();
                    state.active = state.active.saturating_sub(1);
                    report["stoppedByDeadline"] = json!(true);
                    index.defer(&url)?;
                    if materialize {
                        report["notFetched"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!(url));
                    }
                }
                Event::Finished(url, result, rendered, reservation) => {
                    idle.push(worker);
                    // Declare the lease first so the payload is dropped first, including
                    // when cancellation or a persistence error exits this match arm.
                    let _reservation = reservation;
                    let (result, rendered) = (result, rendered);
                    active -= 1;
                    let h = host(&url);
                    let state = hosts.get_mut(&h).unwrap();
                    state.active = state.active.saturating_sub(1);
                    if std::mem::take(&mut workers[worker].settling) {
                        state.settling -= 1;
                    }
                    if journal.is_none() {
                        stopped(&cancel)?;
                    }
                    if let Some((_, memory)) = rendered.as_deref() {
                        memory.check()?;
                    }
                    // A canceled renderer leaves an incomplete observation. Keep its URL
                    // pending so a resumed crawl can capture the page and its JavaScript links.
                    if cancel.load(Ordering::Relaxed)
                        && rendered.as_deref().is_some_and(|(result, _)| {
                            result
                                .as_ref()
                                .is_err_and(|error| error.to_string().starts_with("aborted:"))
                        })
                    {
                        continue;
                    }
                    match *result {
                        Err(_) if cancel.load(Ordering::Relaxed) => continue,
                        Err(error) => {
                            state.healthy = 0;
                            let error_kind = crate::errors::classify_message(&error.to_string());
                            let code = if error.is::<crate::context::CrawlRedirectDenied>()
                                || error.is::<crate::context::RedirectLoop>()
                            {
                                "redirect"
                            } else {
                                error_kind["code"].as_str().unwrap_or("unknown")
                            };
                            crate::run_diagnostics::observe(
                                &mut observations,
                                code,
                                &url,
                                json!("request failed"),
                                &mut callback,
                            );
                            if url == entry && !list {
                                fatal = Some(error);
                                break;
                            }
                            let denied =
                                error.downcast_ref::<crate::context::CrawlRedirectDenied>();
                            let mut record = json!({"url":url,"error":error.to_string(),"rateLimited":false,"statusCode":0,"depth":index.depth(&url)?});
                            if let Some(denied) = denied {
                                record["redirectPolicyBlocked"] = json!(true);
                                record["redirectChain"] = json!(denied.hops);
                                record["blockedDestination"] = json!(denied.destination);
                            }
                            if let Some(loop_error) =
                                error.downcast_ref::<crate::context::RedirectLoop>()
                            {
                                record["redirectLoop"] = json!(true);
                                record["redirectChain"] = json!(loop_error.0);
                            }
                            state.observe(&record);
                            if let Some(journal) = journal {
                                journal.finish_url(&url, &record, None, std::iter::empty())?;
                            } else {
                                queue.finish_retry(&url)?;
                            }

                            index.append(&record)?;
                        }
                        Ok(mut page) => {
                            let old_delay = state.extra_delay_ms;
                            if let Some(reason) = state.adapt(page.status, page.response_time_ms) {
                                observations["pacing"] = json!({"host":h,"state":if state.slowed{"slowed"}else{"resumed"},
                                  "reason":reason,"hostConcurrency":state.concurrency(host_limit),"status":page.status,
                                  "latencyMs":page.response_time_ms.round()});
                                callback(json!({"diagnostics":observations}));
                            }
                            if page.redirect_chain.len() > 1
                                && observations["samples"]["redirect"].is_null()
                            {
                                let statuses: Vec<_> = page
                                    .redirect_chain
                                    .iter()
                                    .take(12)
                                    .map(|hop| hop["statusCode"].clone())
                                    .collect();
                                crate::run_diagnostics::observe(
                                    &mut observations,
                                    "redirect",
                                    &url,
                                    json!({"statuses":statuses}),
                                    &mut callback,
                                );
                            }
                            if page.status >= 400 && !matches!(page.status, 429 | 503) {
                                crate::run_diagnostics::observe(
                                    &mut observations,
                                    "http",
                                    &url,
                                    json!({"status":page.status}),
                                    &mut callback,
                                );
                            }
                            if matches!(page.status, 429 | 503) {
                                if cancel.load(Ordering::Relaxed) {
                                    continue;
                                }
                                let attempt = queue.next_attempt(&url)?;
                                let requested =
                                    parse_retry_after(page.header("retry-after"), epoch_ms());
                                if let Some(ms) = requested {
                                    state.last_retry_after_s =
                                        Some((ms as f64 / 1000.).round() as u64);
                                }
                                if attempt <= MAX_RATE_LIMIT_RETRIES {
                                    let fallback = (options
                                        .backoff_base_ms
                                        .saturating_mul(1 << (attempt - 1))
                                        .min(MAX_BACKOFF_MS)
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
                                    state.consecutive_backoffs =
                                        state.consecutive_backoffs.saturating_add(1);
                                    if state.consecutive_backoffs.is_multiple_of(2) {
                                        state.extra_delay_ms = options
                                            .backoff_base_ms
                                            .max(state.extra_delay_ms.saturating_mul(2))
                                            .min(MAX_BACKOFF_MS);
                                    }
                                    // Instant timestamps disappear on restart. Persist the remaining
                                    // interval from dispatch, including the newly increased backoff.
                                    let remaining = |last: Instant, delay: u64| {
                                        delay.saturating_sub(last.elapsed().as_millis() as u64)
                                    };
                                    let delay =
                                        state.delay_ms(options, &h, &effective_start, crawl_delay);
                                    let host_wait = p
                                        .last_host
                                        .get(&h)
                                        .map_or(0, |last| remaining(*last, delay));
                                    let global_wait = p
                                        .last_global
                                        .map_or(0, |last| remaining(last, options.delay_ms));
                                    drop(p);
                                    let depth = index.depth(&url)?;
                                    queue.retry(
                                        &url,
                                        depth,
                                        attempt,
                                        wait.max(host_wait).max(global_wait),
                                        state,
                                    )?;
                                    crate::run_diagnostics::observe(
                                        &mut observations,
                                        "rate-limited",
                                        &url,
                                        json!({"status":page.status,"waitMs":wait}),
                                        &mut callback,
                                    );
                                    callback(
                                        json!({"event":"waiting","host":h,"waitMs":wait,"reason":"rate-limited","status":page.status}),
                                    );
                                    continue;
                                }
                                crate::run_diagnostics::observe(
                                    &mut observations,
                                    "rate-limited",
                                    &url,
                                    json!({"status":page.status,"retriesExhausted":true}),
                                    &mut callback,
                                );
                                if materialize {
                                    report["rateLimitedPages"]
                                        .as_array_mut()
                                        .unwrap()
                                        .push(json!(url));
                                }
                                let error = json!({"url":url,"error":format!("rate-limited (HTTP {}) after 3 retries",page.status),"rateLimited":true,"statusCode":page.status,"depth":index.depth(&url)?});
                                state.observe(&error);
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
                                    queue.finish_in_journal(
                                        journal,
                                        &url,
                                        &error,
                                        None,
                                        Some((&h, state)),
                                    )?;
                                } else {
                                    queue.finish_retry(&url)?;
                                }

                                index.append(&error)?;
                                continue;
                            }
                            if linked && url == entry && (200..300).contains(&page.status) {
                                if page.url.origin() != effective_start.origin() {
                                    effective_start = page.url.clone();
                                    hostname = effective_start.host_str().unwrap().to_owned();
                                    if (options.respect_robots
                                        || options.collect_sitemap
                                        || discover_sitemaps)
                                        && !cancel.load(Ordering::Relaxed)
                                    {
                                        robots_resource = load_robots(
                                            &fetcher,
                                            &effective_start,
                                            options,
                                            &admission,
                                        )?;
                                        policies.clear()?;
                                        policies.insert(
                                            &effective_start.origin().ascii_serialization(),
                                            &robots_resource,
                                            &admission,
                                            policy_checkpoint,
                                        )?;
                                        robots = robots_resource.matcher(options, &admission)?;
                                        crawl_delay = apply_crawl_delay(
                                            options,
                                            robots.as_deref(),
                                            &effective_start,
                                            &mut report,
                                            &mut callback,
                                        );
                                    }
                                }
                                queue.mark_visited(&filter.normalize_url(page.url.as_str()))?;
                            }
                            page.url = Url::parse(&url)?;
                            let lease = admission.acquire("crawl HTML", page.parser_cost()?)?;
                            let mut context = Context::from_page(page, fetcher.clone());
                            context.capture_lease = Some(lease);
                            context.url_filter_options = options.filter.clone();
                            if let Some(rendered) = rendered {
                                let (result, memory) = *rendered;
                                context.browser_memory = Some(memory);
                                match result {
                                    Ok(render) => {
                                        let rendered_ok = (200..300).contains(&render.status_code);
                                        context.admit_rendered_document(&render.html)?;
                                        context.apply_browser_result(render);
                                        if discover_javascript && rendered_ok {
                                            context.crawl_rendered_links = rendered_links(
                                                &mut context,
                                                &filter,
                                                &effective_start.origin(),
                                            )?;
                                        }
                                    }
                                    Err(error)
                                        if error.to_string().starts_with("resource-exhausted:") =>
                                    {
                                        return Err(error);
                                    }
                                    Err(error) => {
                                        crate::run_diagnostics::observe(
                                            &mut observations,
                                            "browser",
                                            &url,
                                            json!(if error.to_string().starts_with("timeout:") {
                                                "timeout"
                                            } else {
                                                "incomplete"
                                            }),
                                            &mut callback,
                                        );
                                        context.render_diagnostics =
                                            Some(crate::browser::failure_diagnostics(error));
                                    }
                                }
                            }
                            let depth = index.depth(&url)?;
                            let record =
                                json!({"url":url,"statusCode":context.status,"depth":depth});
                            let backoffs = state.consecutive_backoffs;
                            state.observe(&record);
                            let pacing_update = (backoffs != state.consecutive_backoffs
                                || old_delay != state.extra_delay_ms)
                                .then_some((h.as_str(), &*state));
                            let previously_queued = queue.mark_tail();
                            if linked && !cancel.load(Ordering::Relaxed) {
                                let mut discovery = Discovery {
                                    hostname: &hostname,
                                    origin: &effective_start.origin(),
                                    filter: &filter,
                                    robots: robots.as_deref(),
                                    queue: &mut queue,
                                    index: &index,
                                    max_depth,
                                    use_html_base: discover_javascript,
                                    blocked_sample: &blocked_sample,
                                };
                                if url == entry && (200..300).contains(&context.status) {
                                    discovery.landing_pages(options)?;
                                }
                                discovery.discover(&context)?;
                                if discover_sitemaps
                                    && url == entry
                                    && (200..300).contains(&context.status)
                                {
                                    if early_sitemap.is_none() {
                                        callback(json!({"activity":"Discovering sitemap URLs…"}));
                                        let inventory = load_discovery_sitemap(
                                            &effective_start,
                                            robots_resource.body.as_deref(),
                                            robots.as_deref(),
                                            crawl_delay,
                                        )?;
                                        if let Some(journal) = journal {
                                            journal.save_sitemap_discovery(
                                                &inventory,
                                                &previous_sitemap_urls,
                                            )?;
                                        }
                                        early_sitemap = Some(inventory);
                                    }
                                    discovery.sitemap_urls(&previous_sitemap_urls)?;
                                    if let Some(inventory) = &early_sitemap {
                                        discovery.sitemap(inventory)?;
                                    }
                                }
                            }
                            index.append(&record)?;
                            if let Some(measured) = &mut measured_discovery {
                                measured.record(
                                    &index,
                                    &context,
                                    &filter,
                                    &effective_start.origin(),
                                )?;
                            }
                            if let Some(spool) = spool.as_deref_mut() {
                                let ordinal = spool.append(context)?;
                                if let Some(journal) = journal {
                                    let (_lease, saved) = spool.checkpoint(ordinal, depth)?;
                                    queue.finish_in_journal(
                                        journal,
                                        &url,
                                        &record,
                                        Some((&saved, previously_queued)),
                                        pacing_update,
                                    )?;
                                } else {
                                    queue.finish_retry(&url)?;
                                }
                            } else {
                                if let Some(journal) = journal {
                                    let (_links, page) =
                                        snapshot_page(&context, depth, &admission)?;
                                    queue.finish_in_journal(
                                        journal,
                                        &url,
                                        &record,
                                        Some((&page, previously_queued)),
                                        pacing_update,
                                    )?;
                                } else {
                                    queue.finish_retry(&url)?;
                                }
                                if let Some(journal_pages) = &mut journal_pages {
                                    // Preserve the fresh renderer's exact numeric values. Replaying a
                                    // previously saved page keeps that journal's parsing semantics.
                                    let measurements =
                                        context.cwv.take().map_or_else(Vec::new, |cwv| {
                                            vec![("cwv".into(), FieldUpdate::Set(cwv))]
                                        });
                                    journal_pages.keep(
                                        &index,
                                        context.url.as_str() == entry,
                                        measurements,
                                    )?;
                                } else {
                                    pages.push(context);
                                }
                            }
                            measured_pages += 1;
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
    let remaining_records = options.max_pages.saturating_sub(index.len());
    index.not_fetched = index.not_fetched.min(remaining_records);
    queue.visit(|url, host| {
        index.pending(url)?;
        if index.not_fetched < remaining_records
            && (report["stoppedByDeadline"] == true
                || hosts.get(host).is_some_and(|state| state.abandoned))
        {
            index.not_fetched += 1;
            if materialize {
                report["notFetched"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(url));
            }
        }
        Ok(())
    })?;
    index.finish_pending()?;
    report["notFetched"]
        .as_array_mut()
        .unwrap()
        .truncate(remaining_records);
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
            pages: measured_pages,
            records: index.len(),
            queue: 0,
            active: 0,
            visited: queue.visited_len(),
            max: options.max_pages,
        },
        "",
        true,
    );
    let mut inventory = if discover_sitemaps {
        early_sitemap.unwrap_or_default()
    } else if options.collect_sitemap {
        callback(json!({"activity":"Checking sitemap…"}));
        load_discovery_sitemap(
            &effective_start,
            robots_resource.body.as_deref(),
            robots.as_deref(),
            crawl_delay,
        )?
    } else {
        Default::default()
    };
    if options.collect_sitemap || discover_sitemaps {
        sitemap::note_robots_status(&mut inventory, robots_resource.status);
    }
    retained.remeasure(&inventory)?;
    if materialize {
        inventory.materialize(&mut retained)?;
    }
    let shared_inventory = if journal_pages.is_none()
        && measured_pages > 0
        && (options.collect_sitemap || discover_sitemaps)
    {
        if let Some(rows) = &inventory.rows {
            rows.index_urls(&options.filter)?;
        }
        // Only the public owned outcome also returns the original XML.
        let content = (!materialize).then(|| inventory.content.take()).flatten();
        let mut shared = inventory.clone();
        if !materialize {
            shared.content = content;
        }
        Some(Arc::new(sitemap::share_inventory(shared)))
    } else {
        None
    };
    let origin = effective_start.origin();
    if let Some(export) = &mut journal_pages {
        export.list = list;
        if list {
            policies.export_status(&index)?;
        }
    }
    for context in &mut pages {
        policies.apply(context)?;
        if let Some(inventory) = shared_inventory
            .as_ref()
            .filter(|_| !list || context.url.origin() == effective_start.origin())
        {
            sitemap::apply_inventory(context, inventory);
        }
    }
    if let Some(spool) = spool.as_deref_mut() {
        spool.metadata = Some(crate::engine::pipeline::CrawlMetadata {
            robots: policies,
            inventory_lease: None,
            sitemap: shared_inventory,
            sitemap_origin: list.then_some(origin),
        });
        for ordinal in 0..spool.len() {
            let (_lease, page) = spool.entry(ordinal)?;
            let (url, observation) = page.snapshot_observation();
            index.set(OBSERVATION, url.as_str(), &observation)?;
        }
    }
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
    let mut snapshot = json!({"id":id,"url":start_url,"project":project,"timestamp":crate::engine::now(),"config":config,"pages":null,"stats":{"totalPages":measured_pages,"duration":started.elapsed().as_millis()as u64,"errorCount":index.errors},"_frontier":null,"_depthByUrl":null,"_discoverySources":null,"_firstDiscovery":null});
    if let Some(depth) = max_depth {
        snapshot["maxDepth"] = json!(depth);
    }
    let mut depths = HashMap::new();
    let mut sources = HashMap::new();
    let mut records = Vec::new();
    let mut errors = Vec::new();
    // Only the explicit value-returning API requests owned maps and page bodies.
    // Journal export and spooled analysis consume the index directly.
    if materialize {
        queue.snapshot_retries(&mut snapshot, &mut retained)?;
        serde_json::to_writer(&mut retained, &Section(&index, "_frontier"))?;
        snapshot["_frontier"] = serde_json::to_value(Section(&index, "_frontier"))?;
        index.visit(DEPTH, |url, value| {
            serde_json::to_writer(&mut retained, &(url, &value))?;
            depths.insert(url.to_owned(), serde_json::from_value(value)?);
            Ok(())
        })?;
        index.visit(SOURCES, |url, value| {
            serde_json::to_writer(&mut retained, &(url, &value))?;
            sources.insert(url.to_owned(), serde_json::from_value(value)?);
            Ok(())
        })?;
        snapshot[DEPTH] = json!(depths);
        snapshot[SOURCES] = json!(sources);
        serde_json::to_writer(&mut retained, &Section(&index, FIRST))?;
        snapshot[FIRST] = serde_json::to_value(Section(&index, FIRST))?;
        snapshot["pages"] = Value::Array(
            pages
                .iter()
                .map(|context| {
                    let (_links, page) =
                        snapshot_page(context, index.depth(context.url.as_str())?, &admission)?;
                    serde_json::to_writer(&mut retained, &page)?;
                    Ok(page)
                })
                .collect::<Result<_>>()?,
        );
        index.visit_records(|record| {
            serde_json::to_writer(&mut retained, &record)?;
            if record["error"].is_string() {
                errors.push(record.clone());
            }
            records.push(record);
            Ok(())
        })?;
    } else {
        snapshot["_frontierPending"] = json!(index.has_pending()?);
        index.attach_sources()?;
    }
    if let Some(journal_pages) = &mut journal_pages {
        journal_pages.robots_status = robots_resource.status;
        journal_pages._robots_lease = robots_resource.lease.take();
    }
    if let Some(measured) = measured_discovery {
        let mut totals = DiscoveryCoverage::default();
        let mut from_sitemap = DiscoveryCoverage::default();
        let mut from_javascript = DiscoveryCoverage::default();
        let mut from_gsc = DiscoveryCoverage::default();
        let mut from_ga4 = DiscoveryCoverage::default();
        let mut depth_limited = 0usize;
        index.visit_extra(|url, skip, was_measured| {
            let skip = if skip == Some("nofollow") && queue.was_visited(url)? {
                None
            } else {
                skip
            };
            let attempted = index.record(url)?;
            let state = match skip {
                Some(reason) => reason,
                None if was_measured => "measured",
                None if attempted
                    .as_ref()
                    .is_some_and(|r| r["redirectPolicyBlocked"] == true) =>
                {
                    "redirect-policy-blocked"
                }
                None if attempted.is_some() => "fetch-failed",
                None => "not-fetched",
            };
            depth_limited += usize::from(state == "depth-limit");
            if skip.is_none() {
                totals.record(was_measured);
                for kind in index
                    .get(SOURCES, url)?
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    match kind {
                        "sitemap" => from_sitemap.record(was_measured),
                        "javascript" => from_javascript.record(was_measured),
                        "gsc" => from_gsc.record(was_measured),
                        "ga4" => from_ga4.record(was_measured),
                        _ => {}
                    }
                }
            }
            index.set(MEASUREMENT, url, &json!(state))
        })?;
        let mut coverage = serde_json::to_value(totals)?;
        if max_depth.is_some() {
            coverage["depthLimited"] = json!(depth_limited);
        }
        coverage["bySource"] = json!({"sitemap":from_sitemap,"javascript":from_javascript});
        if !options.landing_pages.is_empty() {
            coverage["bySource"]["gsc"] = json!(from_gsc);
            coverage["bySource"]["ga4"] = json!(from_ga4);
        }
        coverage["sitemap"] = json!({"enabled":discover_sitemaps,
            "complete":discover_sitemaps && inventory.complete,
            "documentsAttempted":inventory.documents_attempted.unwrap_or(0),
            "gaps":if discover_sitemaps { inventory.gaps.as_slice() } else { &[] },
        });
        if sitemap_only {
            coverage["sitemap"]["directories"] = sitemap::directories(&inventory)?;
            coverage["sitemap"]["outOfScopeEntries"] = json!(outside_sitemap_scope);
            coverage["sitemap"]["root"] = json!(start_url);
            coverage["sitemap"]["isIndex"] = json!(inventory.is_index);
            coverage["sitemap"]["issues"] = json!(inventory.issues);
            coverage["sitemap"]["documents"] = json!(inventory.documents);
        }
        coverage["javascript"] = json!({"enabled":discover_javascript,
            "pagesEligible":if discover_javascript { measured.render_eligible } else { 0 },
            "pagesRendered":measured.rendered,
            "pagesUnmeasured":if discover_javascript { measured.render_eligible.saturating_sub(measured.rendered) } else { 0 },
        });
        report["discovery"] = coverage;
        snapshot[MEASUREMENT] = if materialize {
            serde_json::to_writer(&mut retained, &Section(&index, MEASUREMENT))?;
            serde_json::to_value(Section(&index, MEASUREMENT))?
        } else {
            Value::Null
        };
    }
    if let Some(url) = blocked_sample.get() {
        crate::run_diagnostics::observe(
            &mut observations,
            "robots",
            url,
            json!("disallowed"),
            &mut callback,
        );
    }
    if let (Some(text), Some(effective)) = (&fetcher.simulated_robots, robots.as_deref()) {
        report["robotsSimulation"] = robots_store::comparison(
            &robots_resource,
            live.as_deref(),
            text,
            effective,
            &effective_start,
            &index,
            &cancel,
        )?;
    }
    let reason = if report["stoppedByDeadline"] == true {
        "deadline"
    } else if index.len() >= options.max_pages && index.has_pending()? {
        "page-limit"
    } else if index.rate_limited > 0 {
        "rate-limited"
    } else if report["discovery"]["depthLimited"].as_u64().unwrap_or(0) > 0 {
        "depth-limit"
    } else if index.errors > 0
        || index.blocked > 0
        || index.not_fetched > 0
        || observations["samples"]["http"].is_object()
        || report["discovery"]["sitemap"]["complete"] == false
        || report["discovery"]["javascript"]["pagesUnmeasured"]
            .as_u64()
            .unwrap_or(0)
            > 0
    {
        "coverage-gap"
    } else {
        "frontier-exhausted"
    };
    observations["stopReason"] = json!(reason);
    observations["coverage"] = json!({"attempted":index.len(),"measured":measured_pages,"errors":index.errors,"blocked":index.blocked,"notFetched":index.not_fetched,"rateLimited":index.rate_limited});
    if reason != "frontier-exhausted" {
        observations["nextAction"] = json!(crate::run_diagnostics::action(reason));
    }
    callback(json!({"diagnostics":observations}));
    let retained = Arc::new(retained);
    for page in &mut pages {
        page.inventory_lease = Some(retained.clone());
    }
    if let Some(metadata) = spool.and_then(|s| s.metadata.as_mut()) {
        metadata.inventory_lease = Some(retained.clone());
    }
    Ok((
        CrawlOutcome {
            _retained: retained,
            _robots_lease: robots_resource.lease,
            index,
            pages,
            errors,
            records,
            report,
            diagnostics: observations,
            snapshot,
            robots_txt: robots_resource.body,
            sitemap: inventory,
            depth_by_url: depths,
            discovery_sources: sources,
        },
        journal_pages,
    ))
}
fn snapshot_page(
    context: &Context,
    depth: usize,
    budget: &MemoryBudget,
) -> Result<(Option<Reservation>, Value)> {
    // The standalone journal and owned snapshots create a JSON copy of
    // the typed links. Measure it without collecting serialized bytes.
    let mut cost = crate::resource::JsonCost::default();
    if let Some(links) = &context.crawl_rendered_links {
        serde_json::to_writer(&mut cost, links)?;
    }
    if context
        .render_diagnostics
        .as_ref()
        .is_some_and(|d| d.get("mobileCaptureState").is_some())
    {
        cost.bytes = cost
            .bytes
            .saturating_add(context.rendered_html.as_ref().map_or(0, String::len))
            .saturating_add(context.mobile_html.as_ref().map_or(0, String::len));
    }
    let lease = (cost.bytes > 0)
        .then(|| budget.acquire("snapshot discovery links", cost.bytes))
        .transpose()?;
    Ok((
        lease,
        snapshot_page_with_html(context, depth, json!(context.html)),
    ))
}

fn snapshot_page_with_html(context: &Context, depth: usize, html: Value) -> Value {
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
        "html": null,
        "headers": headers,
        "cookies": context.cookies,
        "privateResponse": context.private_response(),
        "depth": depth,
        "loadTime": context.response_time_ms
    });
    page["html"] = html;
    if context.redirect_chain.len() > 1 {
        page["redirectChain"] = json!(context.redirect_chain);
    }
    if let Some(cwv) = &context.cwv {
        page["cwv"] = cwv.clone();
    }
    if let Some(diagnostics) = &context.render_diagnostics
        && (diagnostics.get("renderingProfile").is_some()
            || diagnostics.get("renderError").is_some()
            || diagnostics.get("mobileCaptureState").is_some())
    {
        page["renderDiagnostics"] = diagnostics.clone();
        if diagnostics.get("mobileCaptureState").is_some() {
            page["renderedHtml"] = json!(context.rendered_html);
            if let Some(mobile) = &context.mobile_html {
                page["mobileHtml"] = json!(mobile);
                if let Some(layout) = context.probes.as_ref().and_then(|p| p.get("mobileLayout")) {
                    page["probes"] = json!({"mobileLayout":layout});
                }
            }
        }
    }
    if let Some(links) = &context.crawl_rendered_links {
        page["crawlRenderedLinks"] = json!(links);
    }
    if let Some(status) = context.robots_response_status {
        page["robotsTxtStatus"] = json!(status);
    }
    page
}
#[cfg(test)]
mod robots_tests {
    use super::*;

    #[test]
    fn malformed_product_records_keep_restrictions_in_the_preceding_group() {
        let content = "User-agent: Good-Bot_\nDisallow: /first\nUser-agent: Other2\nUser-agent: Good-Bot_/1.0\nDisallow: /second\nUser-agent: *\nAllow: /";
        for matcher in [
            RobotsMatcher::new(content, "Good-Bot_/1.0"),
            RobotsMatcher::for_product(content, "Good-Bot_"),
        ] {
            assert!(!matcher.is_allowed("https://example.test/first"));
            assert!(!matcher.is_allowed("https://example.test/second"));
        }
        assert!(
            RobotsMatcher::for_product(content, "Other2").is_allowed("https://example.test/second")
        );
    }

    #[test]
    fn consecutive_wildcards_tie_without_changing_literals_anchors_or_evidence() {
        for rules in [
            "Allow: /one*two*end$\nDisallow: /one**two***end$",
            "Disallow: /one*two*end$\nAllow: /one**two***end$",
        ] {
            let content = format!("User-agent: *\n{rules}\nDisallow: /literal%2A**end$");
            let allowed = rules.lines().find_map(|line| line.strip_prefix("Allow: "));
            for matcher in [
                RobotsMatcher::new(&content, "Bot"),
                RobotsMatcher::for_product(&content, "Bot"),
            ] {
                assert_eq!(
                    matcher.decision("https://example.test/one-two-extra-end"),
                    (true, allowed)
                );
                assert_eq!(
                    matcher.decision("https://example.test/one-two-extra-end-more"),
                    (true, None)
                );
                assert_eq!(
                    matcher.decision("https://example.test/literal%2A-extra-end"),
                    (false, Some("/literal%2A**end$"))
                );
                assert!(matcher.is_allowed("https://example.test/literal-extra-end"));
            }
        }
    }
}

#[cfg(test)]
mod pacing_tests {
    use super::*;
    #[test]
    fn overlap_requires_a_healthy_parallel_host_and_one_settling_page() {
        let mut host = HostState {
            active: 2,
            ..Default::default()
        };
        assert!(!host.can_dispatch(2));
        host.settling = 1;
        assert!(host.can_dispatch(2));
        host.active = 3;
        host.settling = 2;
        assert!(!host.can_dispatch(2));
        host.active = 1;
        host.settling = 1;
        assert!(!host.can_dispatch(1));
        host.active = 2;
        host.adapt(500, 10.);
        assert!(!host.can_dispatch(2));
        host.adapt(429, 10.);
        host.active = 1;
        assert!(!host.can_dispatch(2));
    }

    #[test]
    fn healthy_hosts_reuse_only_the_slots_of_settling_pages() {
        let mut host = HostState {
            active: 3,
            settling: 2,
            ..Default::default()
        };
        assert!(!host.can_dispatch(2));
        host.adapt(200, 20.);
        assert!(host.can_dispatch(2));
        host.settling = 1;
        assert!(!host.can_dispatch(2));
        host.active = 4;
        host.settling = 4;
        assert!(!host.can_dispatch(2));
        host.active = 3;
        host.settling = 2;
        host.adapt(503, 20.);
        assert!(!host.can_dispatch(2));
        for _ in 0..3 {
            host.adapt(200, 20.);
        }
        assert!(host.can_dispatch(2));
    }

    #[test]
    fn late_browser_requests_share_slots_with_paced_html_fetches() -> Result<()> {
        let url = Url::parse("https://example.com/")?;
        let probes = Fetcher::new(&url, 1000).with_options(crate::context::TransportOptions {
            concurrency: 1,
            ..Default::default()
        });
        let fetcher = probes.clone().with_crawl_limits(3, 2);
        let host = url.authority();
        let _first = fetcher.take_slot(host, None)?;
        assert!(
            probes
                .take_slot(host, Some(Instant::now() + Duration::from_millis(30)))
                .is_err()
        );
        let second = fetcher.take_slot(host, Some(Instant::now() + Duration::from_secs(2)))?;
        let now = Instant::now();
        let pacing = Mutex::new(Pacing::default());
        let cancel = AtomicBool::new(false);
        let next = |deadline| {
            wait_turn(
                now,
                &pacing,
                host,
                &cancel,
                Some(deadline),
                (0, 0),
                Some(&fetcher),
            )
        };
        assert!(next(now + Duration::from_millis(30))?.is_none());
        assert!(pacing.lock().unwrap().last_global.is_none());
        drop(second);
        let (_, slot) = next(Instant::now() + Duration::from_secs(2))?.unwrap();
        assert!(slot.is_some());
        assert!(pacing.lock().unwrap().last_global.is_some());
        Ok(())
    }

    #[test]
    fn late_parallel_workers_cannot_burst_through_reserved_start_times() {
        let now = Instant::now();
        let pacing = Mutex::new(Pacing::default());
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
                            (40, 40),
                            None,
                        )
                        .unwrap()
                        .unwrap()
                        .0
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

#[cfg(test)]
mod journal_render_tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn markdown_alternates_do_not_consume_html_crawl_slots() {
        for path in ["guide.md", "guide.MD?raw=1", "guide.markdown#usage"] {
            assert!(!eligible_resource(
                &format!("https://example.com/{path}"),
                "example.com"
            ));
        }
        for path in ["guide/", "guide.md/index.html", "guide?file=guide.md"] {
            assert!(eligible_resource(
                &format!("https://example.com/{path}"),
                "example.com"
            ));
        }
    }

    #[test]
    fn selector_occurrences_precede_render_deduplication() -> Result<()> {
        for reverse in [true, false] {
            let nav = "<nav><a href='/a'>A</a><a href='/b'>B</a></nav>";
            let body = "<main><a href='/a'>A</a></main>";
            let mut page = Context::from_html(
                "https://example.com/",
                &if reverse {
                    format!("{nav}{body}")
                } else {
                    format!("{body}{nav}")
                },
            );
            let origin = page.url.origin();
            page.capture_lease = Some(MemoryBudget::reader().acquire("fixture", 4096)?);
            page.rendered_html = Some(format!(
                "{nav}{body}<a href='/b'>Visible</a><a class='skip' href='/c'>Hidden</a>"
            ));
            let rules = UrlFilter::new(UrlFilterOptions {
                exclude_link_selectors: vec!["nav".into(), "a.skip".into()],
                ..Default::default()
            })?;
            assert_eq!(
                page.raw_discovery_elements()
                    .filter(|(_, el)| rules.excluded_by(*el).is_none())
                    .count(),
                1
            );
            let links = rendered_links(&mut page, &rules, &origin)?.unwrap();
            assert_eq!(links.len(), 1);
            assert_eq!(links[0].text, "Visible");
        }
        assert!(
            UrlFilter::new(UrlFilterOptions {
                exclude_link_selectors: vec!["[".into()],
                ..Default::default()
            })
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn long_live_base_does_not_expand_retained_anchors_or_reorder_follow_updates() -> Result<()> {
        let mut page = Context::from_html("https://example.com/", "<a href='/same'>Static</a>");
        let origin = page.url.origin();
        page.capture_lease = Some(MemoryBudget::reader().acquire("fixture", 4096)?);
        page.rendered_html = Some(format!(
            "{}<a href='/first' rel='nofollow'>Old</a><a href='/next'>Next</a>             <a href='/first#again'>Updated</a><a href='/same'>Same</a>",
            "<a href='relative'>Ignored</a>".repeat(512)
        ));
        page.render_diagnostics = Some(json!({
            "documentBaseUrl": format!("https://example.com/{}/", "x".repeat(65536))
        }));
        let links =
            rendered_links(&mut page, &UrlFilter::new(Default::default())?, &origin)?.unwrap();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].text, "Updated");
        assert!(!links[0].is_no_follow);
        assert_eq!(links[1].text, "Next");
        Ok(())
    }

    #[test]
    fn cancelled_renderer_leaves_fetched_page_pending() {
        check_pending(false);
    }

    #[test]
    fn panicking_renderer_leaves_fetched_page_pending() {
        check_pending(true);
    }

    fn check_pending(panic_in_renderer: bool) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut client);
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            client
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 16\r\nConnection: close\r\n\r\n<title>A</title>")
                .unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let journal = CrawlJournal::create(
            Some(dir.path()),
            &crate::engine::AuditOptions::default(),
            &json!({}),
        )
        .unwrap();
        let options = CrawlOptions {
            respect_robots: false,
            max_pages: 1,
            per_host_concurrency: Some(2),
            ..CrawlOptions::default()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let render = |_: &str, _: &Fetcher, _: &mut CaptureMemory, on_settle: &dyn Fn()| {
            on_settle();
            assert!(!panic_in_renderer, "injected renderer panic");
            cancel.store(true, Ordering::Relaxed);
            bail!("aborted: Browser render cancelled")
        };
        let result = crawl_journal_only(
            url.as_str(),
            (&options, None),
            Fetcher::new(&url, 2_000).with_network_mode("open", vec![]),
            cancel.clone(),
            Some(&render),
            &journal,
            |_| {},
        );
        let reason = if panic_in_renderer {
            "worker panicked"
        } else {
            "cancelled"
        };
        assert!(matches!(result, Err(error) if error.to_string().contains(reason)));
        server.join().unwrap();
        journal
            .visit_records(|_| panic!("incomplete page was committed"))
            .unwrap();
        let mut pending = Vec::new();
        journal
            .visit_frontier(|url, depth| {
                pending.push((url.to_owned(), depth));
                Ok(())
            })
            .unwrap();
        assert_eq!(pending, [(url.to_string(), 0)]);
    }

    #[test]
    fn pacing_recovers_only_after_healthy_responses_and_keeps_user_floors() {
        let mut host = HostState::default();
        for ms in [50., 80., 1300., 50.] {
            assert_eq!(host.adapt(200, ms), None);
        }
        assert_eq!(host.concurrency(3), 3);
        assert_eq!(host.adapt(200, 1200.), None);
        assert_eq!(host.adapt(200, 1100.), Some("sustained-latency"));
        assert_eq!(host.concurrency(3), 1);
        host.extra_delay_ms = 35;
        for status in [200, 200, 429, 200, 200] {
            assert_eq!(host.adapt(status, 50.), None);
        }
        assert_eq!(host.adapt(200, 50.), Some("healthy-responses"));
        assert_eq!(host.extra_delay_ms, 0);
        assert_eq!(host.concurrency(1), 1);
        assert_eq!(host.concurrency(3), 3);
        let url = Url::parse("https://example.test/").unwrap();
        let opts = CrawlOptions {
            per_host_delay_ms: 500,
            ..Default::default()
        };
        assert_eq!(host.delay_ms(&opts, "example.test", &url, 800), 800);
        assert_eq!(host.delay_ms(&opts, "example.test", &url, 100), 500);
        assert_eq!(host.adapt(500, 20.), None);
        assert_eq!(host.adapt(502, 20.), Some("server-overload"));
        assert_eq!(HostState::default().adapt(429, 20.), Some("rate-limit"));
    }
}
