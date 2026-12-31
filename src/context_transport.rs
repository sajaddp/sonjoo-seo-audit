//! Per-run guarded HTTP requests, source-compatible memoization, scheduling and retries.
use super::{FetchedPage, MAX_BODY_BYTES, check_cancellation, private_ip, validate_url};
use anyhow::{Context as _, Result, anyhow, bail};
use futures_util::{StreamExt, TryStreamExt};
use hickory_resolver::{
    ResolverBuilder, TokioResolver,
    config::LookupIpStrategy,
    net::{DnsError, NetError, runtime::TokioRuntimeProvider},
    proto::op::ResponseCode,
};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    future::Future,
    io::{Seek, SeekFrom, Write},
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, BufReader},
    runtime::{Builder, Handle, Runtime},
};
use url::Url;

#[path = "context_transport/memo.rs"]
mod memo;
#[path = "context_transport/tls.rs"]
mod tls;
pub use tls::TlsObservation;
#[derive(Clone, Debug)]
pub struct TransportOptions {
    pub concurrency: usize,
    pub per_host_concurrency: usize,
    pub timeout_ms: u64,
    pub max_retry_after_ms: u64,
    pub backoff_base_ms: u64,
    pub refresh: bool,
    pub user_agent: String,
}
impl Default for TransportOptions {
    fn default() -> Self {
        Self {
            concurrency: 5,
            per_host_concurrency: 2,
            timeout_ms: 10000,
            max_retry_after_ms: 120000,
            backoff_base_ms: 5000,
            refresh: false,
            user_agent: crate::AUDIT_USER_AGENT.into(),
        }
    }
}
#[derive(Clone, Debug)]
pub struct RequestOptions {
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub follow_redirects: bool,
    pub read_body: bool,
    pub bytes_only: bool,
    pub max_bytes: usize,
    pub prefix_bytes: Option<usize>,
    pub timeout_ms: Option<u64>,
    pub retry_rate_limits: bool,
    pub scheduled: bool,
    pub memoize: bool,
    pub abandon_deadline: Option<Instant>,
    pub private_origin: Option<Url>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            method: "GET".into(),
            headers: vec![],
            body: None,
            follow_redirects: true,
            read_body: true,
            bytes_only: false,
            max_bytes: MAX_BODY_BYTES,
            prefix_bytes: None,
            timeout_ms: None,
            retry_rate_limits: true,
            scheduled: true,
            memoize: true,
            abandon_deadline: None,
            private_origin: None,
        }
    }
}

/// A traversal error with enough evidence to diagnose a loop in a crawl.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RedirectLoop(pub Vec<Value>);

impl std::fmt::Display for RedirectLoop {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Redirect loop")
    }
}

impl std::error::Error for RedirectLoop {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CrawlRedirectDenied {
    pub destination: String,
    pub hops: Vec<Value>,
}

impl std::fmt::Display for CrawlRedirectDenied {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .write_str("Redirect destination is outside crawl scope or disallowed by robots.txt")
    }
}

impl std::error::Error for CrawlRedirectDenied {}

#[derive(Clone, Serialize, Deserialize)]
enum MemoError {
    Denied(CrawlRedirectDenied),
    RedirectLoop(RedirectLoop),
    BodyLimitExceeded(BodyLimitExceeded),
    Message(String),
    Fallback(FallbackError),
}

impl From<&anyhow::Error> for MemoError {
    fn from(error: &anyhow::Error) -> Self {
        if let Some(denied) = error.downcast_ref::<CrawlRedirectDenied>() {
            Self::Denied(denied.clone())
        } else if let Some(fallback) = error.downcast_ref::<FallbackError>() {
            Self::Fallback(fallback.clone())
        } else if let Some(loop_error) = error.downcast_ref::<RedirectLoop>() {
            Self::RedirectLoop(loop_error.clone())
        } else if let Some(limit) = BodyLimitExceeded::from_error(error) {
            Self::BodyLimitExceeded(limit.clone())
        } else {
            Self::Message(error.to_string())
        }
    }
}

impl From<MemoError> for anyhow::Error {
    fn from(error: MemoError) -> Self {
        match error {
            MemoError::Denied(error) => Self::new(error),
            MemoError::RedirectLoop(error) => Self::new(error),
            MemoError::BodyLimitExceeded(error) => Self::new(error),
            MemoError::Message(message) => Self::msg(message),
            MemoError::Fallback(error) => Self::new(error),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FallbackError {
    head: u16,
    message: String,
}

impl std::fmt::Display for FallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for FallbackError {}

pub(crate) fn rejected_head(error: &anyhow::Error) -> Option<u16> {
    error
        .downcast_ref::<FallbackError>()
        .map(|failure| failure.head)
}

pub trait StatusCache: Send + Sync {
    fn get(&self, url: &str) -> Option<u16>;
    fn set(&self, url: &str, status: u16);
}
struct MemoEntry<T> {
    value: Mutex<Option<std::result::Result<Arc<T>, MemoError>>>,
    ready: Condvar,
}
type Memo<T> = Mutex<memo::MemoIndex<T>>;

#[derive(Serialize, Deserialize)]
struct MemoPage {
    head: Option<u16>,
    used_get: Option<bool>,
    page: FetchedPage,
    body: Option<BodyRecord>,
}

#[derive(Serialize, Deserialize)]
struct BodyRecord {
    offset: u64,
    compressed_bytes: u64,
    body_bytes: usize,
    text_bytes: Option<usize>,
}

#[derive(Default)]
struct MemoBodies {
    file: Mutex<Option<File>>,
    failed: Mutex<Option<String>>,
}

impl MemoBodies {
    fn remember(&self, page: &FetchedPage) -> Result<MemoPage> {
        let body = if page.bytes.is_empty() && page.html.is_empty() {
            None
        } else {
            Some(self.write_body(page)?)
        };
        Ok(MemoPage {
            head: None,
            used_get: None,
            page: FetchedPage {
                url: page.url.clone(),
                bytes: Vec::new(),
                html: String::new(),
                headers: page.headers.clone(),
                status: page.status,
                response_time_ms: page.response_time_ms,
                redirect_chain: page.redirect_chain.clone(),
            },
            body,
        })
    }

    fn write_body(&self, page: &FetchedPage) -> Result<BodyRecord> {
        let mut slot = self.file.lock().unwrap_or_else(|error| error.into_inner());
        if slot.is_none() {
            *slot = Some(tempfile::tempfile()?);
        }
        let file = slot.as_mut().expect("response body staging file is open");
        let offset = file.seek(SeekFrom::End(0))?;
        let mut gzip = flate2::write::GzEncoder::new(&mut *file, flate2::Compression::fast());
        gzip.write_all(&page.bytes)?;
        let text_bytes = (page.bytes != page.html.as_bytes()).then_some(page.html.len());
        if text_bytes.is_some() {
            gzip.write_all(page.html.as_bytes())?;
        }
        let compressed_bytes = gzip.finish()?.stream_position()? - offset;
        Ok(BodyRecord {
            offset,
            compressed_bytes,
            body_bytes: page.bytes.len(),
            text_bytes,
        })
    }

    fn restore(&self, page: &FetchedPage, record: &BodyRecord) -> Result<FetchedPage> {
        use std::io::Read as _;

        let mut slot = self.file.lock().unwrap_or_else(|error| error.into_inner());
        let file = slot
            .as_mut()
            .context("Response body staging file is closed")?;
        file.seek(SeekFrom::Start(record.offset))?;
        let input = std::io::Read::take(file, record.compressed_bytes);
        let mut gzip = flate2::read::GzDecoder::new(input);
        let mut page = page.clone();
        page.bytes.resize(record.body_bytes, 0);
        gzip.read_exact(&mut page.bytes)?;
        let text = if let Some(size) = record.text_bytes {
            let mut text = vec![0; size];
            gzip.read_exact(&mut text)?;
            text
        } else {
            page.bytes.clone()
        };
        if gzip.read(&mut [0])? != 0 {
            bail!("Unexpected bytes in staged HTTP body");
        }
        page.html = String::from_utf8(text)?;
        Ok(page)
    }

    fn record_error<T>(&self, result: Result<T>) -> Result<T> {
        result.map_err(|error| {
            let message = format!("HTTP response staging failed: {error:#}");
            self.failed
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .get_or_insert_with(|| message.clone());
            anyhow!(message)
        })
    }
}
#[derive(Default)]
struct HostState {
    active: usize,
    paused_until: Option<Instant>,
    waiting: VecDeque<u64>,
}
#[derive(Default)]
struct Scheduler {
    active: usize,
    next_ticket: u64,
    hosts: HashMap<String, HostState>,
    global_waiting: VecDeque<u64>,
}
#[derive(Clone)]
struct DnsEntry {
    result: std::result::Result<Vec<IpAddr>, String>,
    valid_until: Instant,
}
// Keep a single origin's pool per run, even when a crawl visits many hosts.
struct HttpClient {
    origin: url::Origin,
    addresses: Vec<SocketAddr>,
    authority: Option<[u8; 32]>,
    user_agent: String,
    client: Client,
}

#[derive(Default)]
struct Shared {
    http: Mutex<Option<HttpClient>>,
    runtime: Mutex<Option<Runtime>>,
    memo: Memo<MemoPage>,
    memo_bodies: MemoBodies,
    tls_memo: Memo<TlsObservation>,
    scheduler: Mutex<Scheduler>,
    changed: Condvar,
    request_count: AtomicU64,
    pins: Mutex<HashMap<String, Vec<IpAddr>>>,
    entry_origins: Mutex<HashSet<String>>,
    dns: Mutex<HashMap<String, DnsEntry>>,
    entry_pin_decided: AtomicBool,
}
impl Shared {
    // The calling threads poll the request futures. A single driver keeps
    // sockets, timers and DNS tasks moving between calls and after cancellation.
    fn io_handle(&self) -> Result<Handle> {
        let mut slot = self
            .runtime
            .lock()
            .map_err(|_| anyhow!("HTTP runtime poisoned"))?;
        if let Some(runtime) = slot.as_ref() {
            return Ok(runtime.handle().clone());
        }
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("sonjoo-io")
            .enable_all()
            .build()?;
        let handle = runtime.handle().clone();
        *slot = Some(runtime);
        Ok(handle)
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // A library caller can release the last Fetcher in an async task,
        // where Tokio forbids blocking to join another runtime.
        if Handle::try_current().is_ok()
            && let Some(runtime) = self
                .runtime
                .get_mut()
                .unwrap_or_else(|e| e.into_inner())
                .take()
        {
            runtime.shutdown_background();
        }
    }
}

type NavigationPolicy<'a> = dyn Fn(&Url) -> bool + Send + Sync + 'a;

#[derive(Clone)]
pub struct Fetcher {
    pub(crate) capture: Option<Arc<crate::captures::Capture>>,
    pub(crate) capture_policy: Option<Arc<NavigationPolicy<'static>>>,
    pub timeout_ms: u64,
    pub(crate) crawl_deadline: Option<Instant>,
    options: TransportOptions,
    cancel: Arc<AtomicBool>,
    worker_stop: Option<Arc<AtomicBool>>,
    shared: Arc<Shared>,
    status_cache: Option<Arc<dyn StatusCache>>,
    strict: bool,
    open: bool,
    allow_hosts: Vec<String>,
    allowed_origins: Option<Vec<url::Origin>>,
    fixture_root: Option<Arc<FixtureAuthority>>,
    network: Option<Arc<crate::network_profile::NetworkProfile>>,
    pub(crate) login: Option<Arc<crate::browser::signin::Login>>,
    pub(crate) respect_robots: bool,
    pub(crate) simulated_robots: Option<Arc<str>>,
    entry_host: String,
    entry_origin: Url,
    crawl_navigation: Option<Arc<NavigationPolicy<'static>>>,
}
struct FixtureAuthority {
    config: rustls::ClientConfig,
    fingerprint: [u8; 32],
}
fn canonical(input: &str) -> Result<Url> {
    let mut url = validate_url(input)?;
    url.set_fragment(None);
    Ok(url)
}
fn host(url: &Url) -> String {
    url.authority().to_owned()
}
fn pin_key(url: &Url) -> String {
    url.host_str()
        .unwrap_or("")
        .trim_matches(['[', ']'])
        .to_ascii_lowercase()
}
fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
// RFC 9110 §5.6.7. HTTP dates are UTC. An email date parser would also
// accept arbitrary zone abbreviations and silently treat them as UTC.
fn http_date(value: &str, now_ms: u64) -> Option<jiff::Timestamp> {
    use jiff::{Timestamp, fmt::strtime, tz::Offset};

    let format = match value.find(',') {
        Some(3) => "%a, %d %b %Y %H:%M:%S GMT",
        Some(_) => "%A, %d-%b-%y %H:%M:%S GMT",
        None => "%a %b %e %H:%M:%S %Y",
    };
    let mut parts = strtime::parse(format, value).ok()?;
    if format.contains("%y") {
        // Resolve the century before checking the weekday. Use the latest
        // occurrence no more than 50 years ahead of the supplied clock.
        let now =
            Offset::UTC.to_datetime(Timestamp::from_millisecond(now_ms.try_into().ok()?).ok()?);
        let limit = now.year() + 50;
        let mut year = limit - (limit - parts.year()?).rem_euclid(100);
        if year == limit
            && (
                parts.month()?,
                parts.day()?,
                parts.hour()?,
                parts.minute()?,
                parts.second()?,
            ) > (
                now.month(),
                now.day(),
                now.hour(),
                now.minute(),
                now.second(),
            )
        {
            year -= 100;
        }
        parts.set_year(Some(year)).ok()?;
    }
    let date = parts.to_datetime().ok()?;
    // Enforce field widths and reject silently normalized leap seconds.
    if date.strftime(format).to_string() != value {
        return None;
    }
    Offset::UTC.to_timestamp(date).ok()
}

pub fn parse_retry_after(value: Option<&str>, now_ms: u64) -> Option<u64> {
    let value = value?.trim();
    // The crawler also accepts fractional seconds and ISO dates.
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if digits(value)
        || value
            .split_once('.')
            .is_some_and(|(a, b)| digits(a) && digits(b))
    {
        return value
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(|n| (n * 1000.).round() as u64);
    }
    let date = if value.starts_with(|c: char| c.is_ascii_digit()) {
        if value.len() == 10 {
            crate::engine::parse_timestamp(&format!("{value}T00:00:00Z"))?
        } else {
            crate::engine::parse_timestamp(value)?
        }
    } else {
        http_date(value, now_ms)?
    };
    Some((date.as_millisecond().max(0) as u64).saturating_sub(now_ms))
}
fn check_fetch_port(url: &Url) -> Result<()> {
    const BAD_PORTS: &[u16] = &[
        1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101,
        102, 103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389,
        427, 465, 512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636,
        989, 990, 993, 995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566, 6665,
        6666, 6667, 6668, 6669, 6679, 6697, 10080,
    ];
    if url
        .port_or_known_default()
        .is_some_and(|port| BAD_PORTS.binary_search(&port).is_ok())
    {
        bail!("network: bad port")
    }
    Ok(())
}
impl Fetcher {
    pub fn new(target: &Url, timeout_ms: u64) -> Self {
        Self::offline(target, timeout_ms)
    }
    pub fn offline(target: &Url, timeout_ms: u64) -> Self {
        let shared = Arc::new(Shared::default());
        shared
            .entry_origins
            .lock()
            .unwrap()
            .insert(target.origin().ascii_serialization());
        Self {
            timeout_ms,
            crawl_deadline: None,
            options: TransportOptions::default(),
            cancel: Arc::new(AtomicBool::new(false)),
            worker_stop: None,
            shared,
            status_cache: None,
            strict: false,
            open: false,
            allow_hosts: vec![],
            allowed_origins: None,
            fixture_root: None,
            network: None,
            login: None,
            respect_robots: true,
            simulated_robots: None,
            entry_host: pin_key(target),
            entry_origin: target.clone(),
            crawl_navigation: None,
            capture: None,
            capture_policy: None,
        }
    }
    pub(crate) fn with_network_profile(mut self, name: Option<&str>, mcp: bool) -> Result<Self> {
        if let Some(name) = name {
            self.network = Some(Arc::new(crate::network_profile::NetworkProfile::load(
                name,
                &self.entry_origin,
                mcp,
            )?));
        }
        Ok(self)
    }
    pub(crate) fn signed_in(mut self, marker: &str) -> Result<Self> {
        let url = self.entry_origin.clone();
        check_fetch_port(&url)?;
        self.check_origin(&url)?;
        let addresses = self.run_io(
            Duration::from_millis(self.timeout_ms),
            None,
            self.socket_addresses(&url, None),
        )?;
        let ip = addresses.first().context("No address for sign-in")?.ip();
        self.login = Some(Arc::new(crate::browser::signin::Login::start(
            &url,
            marker,
            ip,
            self.timeout_ms,
            &self.cancel,
        )?));
        Ok(self.restrict_origins(vec![url.origin()]))
    }
    pub(crate) fn network_evidence(&self) -> Option<Value> {
        if self.login.is_some() {
            return Some(
                json!({"origin":self.entry_origin.origin().ascii_serialization(),"route":"direct","authenticated":true,"interactive":true,"publicCrawler":false}),
            );
        }
        self.network.as_ref().map(|n| n.evidence())
    }
    pub(crate) fn with_crawl_navigation(
        mut self,
        allowed: impl Fn(&Url) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.crawl_navigation = Some(Arc::new(allowed));
        self
    }

    pub(crate) fn crawl_navigation_allowed(&self, input: &str) -> bool {
        self.crawl_navigation
            .as_ref()
            .is_none_or(|allowed| canonical(input).is_ok_and(|url| allowed(&url)))
    }
    pub(crate) fn with_worker_stop(mut self, stop: Arc<AtomicBool>) -> Self {
        self.worker_stop = Some(stop);
        self
    }
    pub(crate) fn with_crawl_limits(mut self, slots: usize, per_host: usize) -> Self {
        self.options.concurrency = slots;
        self.options.per_host_concurrency = per_host;
        self
    }
    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = cancel;
        self
    }
    pub fn with_options(mut self, options: TransportOptions) -> Self {
        self.options = options;
        self
    }
    pub fn with_status_cache(mut self, cache: Arc<dyn StatusCache>) -> Self {
        self.status_cache = Some(cache);
        self
    }
    pub fn with_network_mode(mut self, mode: &str, allow_hosts: Vec<String>) -> Self {
        self.strict = mode == "strict";
        self.open = mode == "open";
        self.allow_hosts = allow_hosts;
        self
    }
    /// Diagnostics are public-only, including on an auto/open audit. Preserve
    /// an explicit strict fixture grant only within its exact origin scope.
    pub(crate) fn diagnostic_client(&self, url: &Url) -> Self {
        let grants = if self.strict
            && self.allowed_origins.as_deref() == Some(&[url.origin()])
            && matches!(url.host(),Some(url::Host::Ipv4(ip)) if ip.is_loopback())
            && self.allow_hosts.contains(&host(url))
        {
            vec![host(url)]
        } else {
            Vec::new()
        };
        self.clone().with_network_mode("strict", grants)
    }

    /// Further restrict transport to an explicit set of origins, before DNS resolution.
    pub(crate) fn restrict_origins(mut self, origins: Vec<url::Origin>) -> Self {
        if self.allowed_origins.as_deref() != Some(origins.as_slice()) {
            self.fixture_root = None;
        }
        self.allowed_origins = Some(origins);
        self
    }

    /// Trust a fixture CA only for an exclusively loopback-bound transport.
    pub(crate) fn with_fixture_root(mut self, root: Vec<u8>) -> Result<Self> {
        let loopback_scope = self.allowed_origins.as_ref().is_some_and(|origins| {
            !origins.is_empty()
                && origins.iter().all(|origin| {
                    matches!(origin, url::Origin::Tuple(scheme, url::Host::Ipv4(ip), _)
                        if scheme == "https" && ip.is_loopback())
                })
        });
        if !loopback_scope {
            bail!("TLS fixture trust requires an exclusive HTTPS loopback origin scope");
        }
        self.fixture_root = Some(Arc::new(FixtureAuthority {
            fingerprint: Sha256::digest(&root).into(),
            config: tls::client_config(Some(&root))?,
        }));
        Ok(self)
    }

    fn tls_config(&self) -> Result<rustls::ClientConfig> {
        match &self.fixture_root {
            Some(root) => Ok(root.config.clone()),
            None => tls::client_config(None),
        }
    }

    fn fixture_fingerprint(&self) -> Option<&[u8; 32]> {
        self.fixture_root.as_ref().map(|root| &root.fingerprint)
    }

    pub(crate) fn observe_tls(&self, url: &Url) -> Result<TlsObservation> {
        if self.network.as_ref().is_some_and(|p| p.proxy.is_some()) {
            bail!("Direct TLS probe unavailable with SOCKS5 routing");
        }
        self.check_origin(url)?;
        check_fetch_port(url)?;
        let key = format!(
            "{}:{:?}:{:?}:{:?}",
            url.origin().ascii_serialization(),
            self.allowed_origins,
            (self.strict, self.open, &self.allow_hosts),
            self.fixture_fingerprint()
        );
        let budget = Duration::from_millis(self.timeout_ms.min(5000));
        let deadline = Some(Instant::now() + budget);
        self.memoized(&self.shared.tls_memo, key, true, deadline, || {
            let _slot = self.take_slot(&host(url), deadline)?;
            self.run_io(budget, deadline, async {
                let addresses = self.socket_addresses(url, None).await?;
                tls::observe(url, &addresses, self.tls_config()?).await
            })
        })
    }

    fn check_origin(&self, url: &Url) -> Result<()> {
        if self.simulated_robots.is_some() && self.entry_origin.origin() != url.origin() {
            bail!("network: robots.txt simulation is restricted to the authorized origin");
        }
        if let Some(profile) = &self.network
            && profile.private()
            && url.origin() != profile.origin
        {
            bail!("network: private request profile disallows cross-origin traffic");
        }
        if self
            .allowed_origins
            .as_ref()
            .is_some_and(|allowed| !allowed.contains(&url.origin()))
        {
            bail!("network: destination is outside the allowed origins");
        }
        Ok(())
    }

    async fn resolve_scoped_addresses(&self, url: &Url) -> Result<Vec<SocketAddr>> {
        self.check_origin(url)?;
        // Exact loopback fixture origins are resolved locally, including the virtual host.
        if self.allowed_origins.is_some()
            && matches!(url.host_str(), Some("localhost" | "www.localhost"))
        {
            return Ok(vec![SocketAddr::new(
                IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                url.port_or_known_default().unwrap_or(80),
            )]);
        }
        resolve_addresses(url, &self.shared.dns).await
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self
                .worker_stop
                .as_ref()
                .is_some_and(|stop| stop.load(Ordering::Relaxed))
    }
    pub fn request_count(&self) -> u64 {
        self.shared.request_count.load(Ordering::Relaxed)
    }
    pub fn resolve_destination(&self, input: &str, timeout_ms: u64) -> Result<Vec<IpAddr>> {
        let url = canonical(input)?;
        self.check_origin(&url)?;
        self.run_io(Duration::from_millis(timeout_ms), None, async {
            Ok(self
                .resolve_scoped_addresses(&url)
                .await?
                .into_iter()
                .map(|a| a.ip())
                .collect())
        })
    }
    pub fn fetch(&self, input: &str) -> Result<FetchedPage> {
        self.request(
            input,
            RequestOptions {
                headers: page_headers(),
                timeout_ms: Some(self.timeout_ms),
                ..Default::default()
            },
        )
    }
    pub fn fetch_rule_body(&self, input: &str) -> Result<FetchedPage> {
        self.request(
            input,
            RequestOptions {
                timeout_ms: Some(30000),
                ..Default::default()
            },
        )
    }
    pub fn fetch_headers(&self, input: &str, extra: &[(&str, &str)]) -> Result<FetchedPage> {
        self.request(
            input,
            RequestOptions {
                headers: extra
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                timeout_ms: Some(30000),
                ..Default::default()
            },
        )
    }
    pub fn fetch_raw_head(&self, input: &str) -> Result<FetchedPage> {
        self.request(
            input,
            RequestOptions {
                method: "HEAD".into(),
                follow_redirects: false,
                read_body: false,
                ..Default::default()
            },
        )
    }
    pub fn fetch_page(&self, input: &str, timeout_ms: u64) -> Result<FetchedPage> {
        let mut page = self.page_bytes(input, timeout_ms, None)?;
        page.html = String::from_utf8_lossy(&page.bytes).into_owned();
        Ok(page)
    }

    pub(crate) fn can_capture(&self, url: &Url) -> bool {
        self.capture.is_some()
            && self.network.is_none()
            && !self.cancelled()
            && url.origin() == self.entry_origin.origin()
            && url.query().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && self
                .capture_policy
                .as_ref()
                .is_some_and(|allowed| allowed(url))
    }
    pub(crate) fn archive_response(&self, page: &FetchedPage, source: &str, document: &Url) {
        let Some(set) = self.capture.as_ref().filter(|s| s.warc) else {
            return;
        };
        if !self.can_capture(&page.url)
            || !self.can_capture(document)
            || crate::captures::private_response(&page.headers)
        {
            set.omit();
            return;
        }
        let mut headers = serde_json::Map::new();
        for name in [
            "content-type",
            "content-language",
            "last-modified",
            "date",
            "vary",
            "cache-control",
        ] {
            if let Some(value) = page
                .header(name)
                .filter(|v| v.len() <= 512 && !v.chars().any(char::is_control))
            {
                headers.insert(name.into(), json!(value));
            }
        }
        if let Some(location) = page
            .header("location")
            .and_then(|v| page.url.join(v).ok())
            .filter(|u| self.can_capture(u))
        {
            headers.insert("location".into(), json!(location.as_str()));
        }
        set.record(
            page.url.as_str(),
            source,
            Some(&page.bytes),
            json!({"status":page.status,"headers":headers,"document":document.as_str()}),
        );
    }
    pub(crate) fn fetch_crawl_page(
        &self,
        input: &str,
        timeout_ms: u64,
        deadline: Option<Instant>,
    ) -> Result<FetchedPage> {
        if let Some(login) = &self.login {
            let url = canonical(input)?;
            self.check_origin(&url)?;
            if url.origin() != self.entry_origin.origin() || !self.crawl_navigation_allowed(input) {
                bail!("Private page outside approved scope");
            }
            return login.fetch(url, &self.cancel, deadline);
        }
        // The coordinator only needs HTML. Reuse valid UTF-8 rather than
        // retaining both representations until the page reaches the parser.
        let mut page = self
            .page_bytes(input, timeout_ms, deadline)
            .inspect_err(|_| {
                if let Some(set) = self.capture.as_ref().filter(|s| s.warc)
                    && canonical(input).is_ok_and(|url| self.can_capture(&url))
                {
                    set.record(input, "warc-http", None, json!({}));
                }
            })?;
        if self.capture.as_ref().is_some_and(|s| s.warc) {
            self.archive_response(&page, "warc-http", &canonical(input)?);
        }
        if let Some(set) = &self.capture
            && self.can_capture(&page.url)
            && self.can_capture(&canonical(input)?)
            && !crate::captures::private_response(&page.headers)
            && page.header("content-type").is_some_and(|v| {
                matches!(
                    v.split(';')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "text/html" | "application/xhtml+xml"
                )
            })
        {
            set.record(
                input,
                "http-html",
                Some(&page.bytes),
                json!({"url":page.url.as_str(),"status":page.status}),
            );
        }
        page.html = String::from_utf8(std::mem::take(&mut page.bytes))
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
        Ok(page)
    }

    fn page_bytes(
        &self,
        input: &str,
        timeout_ms: u64,
        deadline: Option<Instant>,
    ) -> Result<FetchedPage> {
        let options = RequestOptions {
            headers: page_headers(),
            timeout_ms: Some(timeout_ms),
            abandon_deadline: deadline,
            bytes_only: true,
            retry_rate_limits: false,
            scheduled: false,
            memoize: false,
            ..Default::default()
        };
        if let Some(policy) = &self.crawl_navigation {
            let url = canonical(input)?;
            self.check_origin(&url)?;
            return self.send_with_navigation(&url, &options, Some(policy.as_ref()));
        }
        self.request(input, options)
    }
    pub fn fetch_browser(
        &self,
        input: &str,
        method: &str,
        headers: &[(&str, &str)],
    ) -> Result<FetchedPage> {
        if !matches!(method, "GET" | "HEAD") {
            bail!("Browser request method is not GET or HEAD")
        }
        self.request(
            input,
            RequestOptions {
                method: method.into(),
                headers: headers
                    .iter()
                    .filter(|(k, _)| {
                        !matches!(
                            k.to_ascii_lowercase().as_str(),
                            "host"
                                | "content-length"
                                | "accept-encoding"
                                | "connection"
                                | "proxy-authorization"
                        )
                    })
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                follow_redirects: false,
                read_body: method != "HEAD",
                retry_rate_limits: false,
                memoize: false,
                private_origin: Some(self.entry_origin.clone()),
                timeout_ms: Some(self.timeout_ms),
                ..Default::default()
            },
        )
    }
    pub fn fetch_status(&self, input: &str) -> Result<FetchedPage> {
        self.fetch_status_with_deadline(input, None)
    }
    pub fn fetch_status_with_deadline(
        &self,
        input: &str,
        deadline: Option<Instant>,
    ) -> Result<FetchedPage> {
        Ok(self.status_observation(input, deadline, None)?.0)
    }
    pub(crate) fn link_robots(&self, live: Option<&str>) -> Option<crate::crawler::RobotsMatcher> {
        self.simulated_robots
            .as_deref()
            .or(live.filter(|_| self.respect_robots))
            .map(|body| crate::crawler::RobotsMatcher::new(body, &self.options.user_agent))
    }
    pub(crate) fn status_observation(
        &self,
        input: &str,
        deadline: Option<Instant>,
        navigation: Option<&NavigationPolicy<'_>>,
    ) -> Result<(FetchedPage, Option<u16>, Option<&'static str>)> {
        let url = canonical(input)?;
        if navigation.is_some_and(|allowed| !allowed(&url)) {
            return Err(CrawlRedirectDenied {
                destination: url.to_string(),
                hops: vec![],
            }
            .into());
        }
        self.check_origin(&url)?;
        let key = format!(
            "STATUS:{}:{}:{}:{}:{:?}:{:?}:{:?}:{}",
            navigation.is_some(),
            url,
            self.strict,
            self.open,
            self.allow_hosts,
            self.allowed_origins,
            self.fixture_fingerprint(),
            self.options.refresh
        );
        let (page, head, used_get) = self.memoized_with(
            &self.shared.memo,
            key,
            deadline,
            || {
                let mut head_status = None;
                let mut used_get = None;
                let persists = self.fixture_root.is_none()
                    && self.status_cache.is_some()
                    && pin_key(&url) != self.entry_host;
                if persists
                    && !self.options.refresh
                    && let Some(status) = self
                        .status_cache
                        .as_ref()
                        .and_then(|c| c.get(url.as_str()))
                        .filter(|s| *s < 400 || [404, 410].contains(s))
                {
                    return Ok((
                        FetchedPage {
                            url: url.clone(),
                            html: String::new(),
                            bytes: vec![],
                            headers: HashMap::new(),
                            status,
                            response_time_ms: 0.,
                            redirect_chain: vec![],
                        },
                        None,
                        None,
                    ));
                }
                let options = RequestOptions {
                    read_body: false,
                    retry_rate_limits: false,
                    memoize: false,
                    abandon_deadline: deadline,
                    ..Default::default()
                };
                let page = self.retry(&url, true, &options, || {
                    let head = self.send_with_navigation(
                        &url,
                        &RequestOptions {
                            method: "HEAD".into(),
                            ..options.clone()
                        },
                        navigation,
                    );
                    if head.as_ref().is_ok_and(|p| p.status > 0 && p.status < 400) {
                        head_status = None;
                        used_get = Some(false);
                        head
                    } else {
                        if head
                            .as_ref()
                            .is_err_and(|e| interrupted(e) || e.is::<CrawlRedirectDenied>())
                        {
                            return head;
                        }
                        head_status = head.as_ref().ok().map(|p| p.status);
                        used_get = Some(true);
                        self.send_with_navigation(&url, &options, navigation)
                            .map_err(|error| {
                                if let Some(head) = head_status
                                    && !interrupted(&error)
                                    && !error.is::<CrawlRedirectDenied>()
                                {
                                    let message = error.to_string();
                                    error.context(FallbackError { head, message })
                                } else {
                                    error
                                }
                            })
                    }
                })?;
                if persists
                    && (page.status < 400 || [404, 410].contains(&page.status))
                    && let Some(cache) = &self.status_cache
                {
                    cache.set(url.as_str(), page.status)
                }
                Ok((page, head_status, used_get))
            },
            |(page, head, used_get)| {
                Ok(MemoPage {
                    page: page.clone(),
                    head: *head,
                    used_get: *used_get,
                    body: None,
                })
            },
            |stored| Ok((stored.page.clone(), stored.head, stored.used_get)),
        )?;
        Ok((
            page,
            head,
            used_get.map(|get| if get { "GET" } else { "HEAD" }),
        ))
    }
    pub(crate) fn release_cached_responses(&self) {
        if let Ok(mut memo) = self.shared.memo.lock() {
            *memo = Default::default();
        }
    }

    pub(crate) fn configure_cache(&self, ceiling: u64) -> Result<()> {
        self.shared
            .memo
            .lock()
            .map_err(|_| anyhow!("HTTP memo poisoned"))?
            .configure(ceiling)?;
        self.shared
            .tls_memo
            .lock()
            .map_err(|_| anyhow!("TLS memo poisoned"))?
            .configure(ceiling)
    }

    pub(crate) fn check_body_staging(&self) -> Result<()> {
        if let Some(error) = &*self
            .shared
            .memo_bodies
            .failed
            .lock()
            .unwrap_or_else(|error| error.into_inner())
        {
            bail!("{error}");
        }
        Ok(())
    }

    pub fn request(&self, input: &str, mut options: RequestOptions) -> Result<FetchedPage> {
        let url = canonical(input)?;
        self.check_origin(&url)?;
        if options.prefix_bytes.is_some() {
            options.method = "GET".into()
        }
        let run = || {
            self.retry(&url, options.retry_rate_limits, &options, || {
                self.send(&url, &options)
            })
        };
        if !options.memoize {
            self.check(options.abandon_deadline)?;
            return run();
        }
        let mut headers = options
            .headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
            .collect::<Vec<_>>();
        headers.sort_by(|(a, _), (b, _)| a.cmp(b));
        let key = format!(
            "{}:{:?}:{:?}:{}:{:?}:{}:{:?}:{:?}:{}:{}:{}:{:?}:{:?}:{:?}:{:?}",
            url,
            options.method,
            headers,
            options.follow_redirects,
            (options.read_body, options.bytes_only),
            options.max_bytes,
            options.prefix_bytes,
            options.body,
            options.retry_rate_limits,
            self.strict,
            self.open,
            self.allow_hosts,
            self.allowed_origins,
            self.fixture_fingerprint(),
            options.private_origin
        );
        self.memoized_page(key, options.abandon_deadline, run)
    }
    fn check(&self, deadline: Option<Instant>) -> Result<()> {
        check_cancellation(Some(&self.cancel))?;
        check_cancellation(self.worker_stop.as_deref())?;
        if deadline.is_some_and(|d| Instant::now() >= d) {
            bail!("abandoned: Request abandoned by its caller")
        }
        Ok(())
    }
    fn memoized<T: Clone + Serialize + DeserializeOwned>(
        &self,
        memo: &Memo<T>,
        key: String,
        memoize: bool,
        deadline: Option<Instant>,
        run: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        if !memoize {
            self.check(deadline)?;
            return run();
        }
        self.memoized_with(
            memo,
            key,
            deadline,
            run,
            |value| Ok(value.clone()),
            |value| Ok(value.clone()),
        )
    }

    fn memoized_page(
        &self,
        key: String,
        deadline: Option<Instant>,
        run: impl FnOnce() -> Result<FetchedPage>,
    ) -> Result<FetchedPage> {
        let staging = &self.shared.memo_bodies;
        self.memoized_with(
            &self.shared.memo,
            key,
            deadline,
            run,
            |page| staging.record_error(staging.remember(page)),
            |stored| match &stored.body {
                Some(record) => staging.record_error(staging.restore(&stored.page, record)),
                None => Ok(stored.page.clone()),
            },
        )
    }

    fn memoized_with<T, C: Serialize + DeserializeOwned>(
        &self,
        memo: &Memo<C>,
        key: String,
        deadline: Option<Instant>,
        run: impl FnOnce() -> Result<T>,
        remember: impl FnOnce(&T) -> Result<C>,
        restore: impl FnOnce(&C) -> Result<T>,
    ) -> Result<T> {
        self.check(deadline)?;
        let (entry, owner) = {
            let mut memo = memo.lock().map_err(|_| anyhow!("HTTP memo poisoned"))?;
            if let Some(entry) = memo.pending.get(&key) {
                (entry.clone(), false)
            } else if let Some(cached) = self.shared.memo_bodies.record_error(memo.lookup(&key))? {
                drop(memo);
                return restore(cached?.as_ref());
            } else {
                let entry = Arc::new(MemoEntry {
                    value: Mutex::new(None),
                    ready: Condvar::new(),
                });
                memo.pending.insert(key.clone(), entry.clone());
                (entry, true)
            }
        };
        if owner {
            let result = run().and_then(|value| remember(&value).map(|stored| (value, stored)));
            let (mut result, mut cached) = match result {
                Ok((value, stored)) => (Ok(value), Ok(Arc::new(stored))),
                Err(error) => {
                    let cached = MemoError::from(&error);
                    (Err(error), Err(cached))
                }
            };
            // Publish under the same lock used by lookups. A disk error must
            // also wake all waiters and invalidate the audit evidence.
            {
                let mut memo = memo.lock().map_err(|_| anyhow!("HTTP memo poisoned"))?;
                if !result.as_ref().is_err_and(interrupted)
                    && let Err(error) = self
                        .shared
                        .memo_bodies
                        .record_error(memo.save(&key, &cached))
                {
                    cached = Err(MemoError::from(&error));
                    result = Err(error);
                }
                memo.pending.remove(&key);
                *entry
                    .value
                    .lock()
                    .map_err(|_| anyhow!("HTTP memo poisoned"))? = Some(cached);
                entry.ready.notify_all();
            }
            result
        } else {
            let mut value = entry
                .value
                .lock()
                .map_err(|_| anyhow!("HTTP memo poisoned"))?;
            loop {
                self.check(deadline)?;
                if let Some(ready) = value.as_ref().cloned() {
                    drop(value);
                    return restore(ready?.as_ref());
                }
                value = entry
                    .ready
                    .wait_timeout(value, Duration::from_millis(25))
                    .map_err(|_| anyhow!("HTTP memo poisoned"))?
                    .0
            }
        }
    }
    fn retry(
        &self,
        url: &Url,
        retry: bool,
        options: &RequestOptions,
        mut run: impl FnMut() -> Result<FetchedPage>,
    ) -> Result<FetchedPage> {
        for attempt in 0..=3 {
            self.check(options.abandon_deadline)?;
            let guard = if options.scheduled {
                Some(self.take_slot(&host(url), options.abandon_deadline)?)
            } else {
                None
            };
            let result = run();
            let wait = if retry && attempt < 3 {
                result
                    .as_ref()
                    .ok()
                    .filter(|p| matches!(p.status, 429 | 503))
                    .map(|p| {
                        parse_retry_after(p.header("retry-after"), epoch_ms())
                            .unwrap_or_else(|| {
                                self.options.backoff_base_ms.saturating_mul(1 << attempt)
                            })
                            .min(self.options.max_retry_after_ms)
                    })
            } else {
                None
            };
            if let Some(wait) = wait {
                let until = Instant::now() + Duration::from_millis(wait);
                {
                    let mut scheduler = self
                        .shared
                        .scheduler
                        .lock()
                        .map_err(|_| anyhow!("HTTP scheduler poisoned"))?;
                    let state = scheduler.hosts.entry(host(url)).or_default();
                    state.paused_until =
                        Some(state.paused_until.map_or(until, |old| old.max(until)));
                    self.shared.changed.notify_all();
                }
                drop(guard);
                if !options.scheduled {
                    while Instant::now() < until {
                        self.check(options.abandon_deadline)?;
                        std::thread::sleep(
                            until
                                .saturating_duration_since(Instant::now())
                                .min(Duration::from_millis(20)),
                        );
                    }
                }
                continue;
            }
            drop(guard);
            return result;
        }
        unreachable!("four bounded attempts return")
    }
    pub(crate) fn take_slot(&self, host: &str, deadline: Option<Instant>) -> Result<SlotGuard> {
        let mut scheduler = self
            .shared
            .scheduler
            .lock()
            .map_err(|_| anyhow!("HTTP scheduler poisoned"))?;
        let ticket = scheduler.next_ticket;
        scheduler.next_ticket += 1;
        scheduler
            .hosts
            .entry(host.into())
            .or_default()
            .waiting
            .push_back(ticket);
        loop {
            if let Err(error) = self.check(deadline) {
                scheduler
                    .hosts
                    .get_mut(host)
                    .unwrap()
                    .waiting
                    .retain(|t| *t != ticket);
                self.shared.changed.notify_all();
                return Err(error);
            }
            let state = &scheduler.hosts[host];
            if state.waiting.front() == Some(&ticket)
                && state.active < self.options.per_host_concurrency.max(1)
            {
                let state = scheduler.hosts.get_mut(host).unwrap();
                state.waiting.pop_front();
                state.active += 1;
                break;
            }
            scheduler = self
                .shared
                .changed
                .wait_timeout(scheduler, Duration::from_millis(25))
                .map_err(|_| anyhow!("HTTP scheduler poisoned"))?
                .0;
        }
        let mut guard = SlotGuard {
            shared: self.shared.clone(),
            host: host.into(),
            ticket,
            global: false,
        };
        let mut queued = false;
        loop {
            if let Err(error) = self.check(deadline) {
                drop(scheduler);
                return Err(error);
            }
            let paused = scheduler.hosts[host]
                .paused_until
                .is_some_and(|until| until > Instant::now());
            if paused && queued {
                scheduler.global_waiting.retain(|t| *t != ticket);
                queued = false;
            }
            if !paused && !queued {
                scheduler.global_waiting.push_back(ticket);
                queued = true;
            }
            if !paused
                && scheduler.global_waiting.front() == Some(&ticket)
                && scheduler.active < self.options.concurrency.max(1)
            {
                scheduler.global_waiting.pop_front();
                scheduler.active += 1;
                guard.global = true;
                drop(scheduler);
                return Ok(guard);
            }
            scheduler = self
                .shared
                .changed
                .wait_timeout(scheduler, Duration::from_millis(25))
                .map_err(|_| anyhow!("HTTP scheduler poisoned"))?
                .0;
        }
    }
    fn private_origin_allowed(
        &self,
        url: &Url,
        private_origin: Option<&Url>,
        addresses: &[SocketAddr],
    ) -> Result<()> {
        if self.open
            || self.allow_hosts.contains(&host(url))
            || private_origin.is_none()
            || !addresses.iter().any(|a| private_ip(a.ip()))
        {
            return Ok(());
        }
        let initial = private_origin.unwrap().origin().ascii_serialization();
        let target = url.origin().ascii_serialization();
        if target != initial
            && !self
                .shared
                .entry_origins
                .lock()
                .map_err(|_| anyhow!("HTTP policy poisoned"))?
                .contains(&target)
        {
            bail!("private-address: browser subrequest origin was not authorized by the entry URL")
        }
        Ok(())
    }
    async fn socket_addresses(
        &self,
        url: &Url,
        private_origin: Option<&Url>,
    ) -> Result<Vec<SocketAddr>> {
        self.check_origin(url)?;
        let key = pin_key(url);
        if !self.strict {
            let pins = self
                .shared
                .pins
                .lock()
                .map_err(|_| anyhow!("HTTP policy poisoned"))?;
            if let Some(ips) = pins.get(&key) {
                let addresses = ips
                    .iter()
                    .map(|ip| SocketAddr::new(*ip, url.port_or_known_default().unwrap_or(80)))
                    .collect::<Vec<_>>();
                self.private_origin_allowed(url, private_origin, &addresses)?;
                return Ok(addresses);
            }
        }
        let addresses = self.resolve_scoped_addresses(url).await?;
        if !self.strict && key == self.entry_host {
            let mut pins = self
                .shared
                .pins
                .lock()
                .map_err(|_| anyhow!("HTTP policy poisoned"))?;
            let first = !self.shared.entry_pin_decided.swap(true, Ordering::SeqCst);
            if first && !addresses.is_empty() && addresses.iter().all(|a| private_ip(a.ip())) {
                pins.insert(key.clone(), addresses.iter().map(|a| a.ip()).collect());
            }
            if let Some(ips) = pins.get(&key) {
                let pinned = ips
                    .iter()
                    .map(|ip| SocketAddr::new(*ip, url.port_or_known_default().unwrap_or(80)))
                    .collect::<Vec<_>>();
                drop(pins);
                self.private_origin_allowed(url, private_origin, &pinned)?;
                return Ok(pinned);
            }
        }
        if addresses.is_empty() {
            bail!("DNS returned no addresses")
        }
        if self.open || self.allow_hosts.contains(&host(url)) {
            return Ok(addresses);
        }
        if addresses.iter().any(|a| private_ip(a.ip())) {
            bail!(
                "private-address: destination resolves to a private, loopback or link-local address"
            )
        }
        Ok(addresses)
    }
    fn run_io<T>(
        &self,
        budget: Duration,
        deadline: Option<Instant>,
        future: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        self.check(deadline)?;
        let handle = self.shared.io_handle()?;
        handle.block_on(async {
            tokio::pin!(future);
            let timeout = tokio::time::sleep(budget);
            tokio::pin!(timeout);
            loop {
                self.check(deadline)?;
                let poll = deadline
                    .map(|d| d.saturating_duration_since(Instant::now()))
                    .unwrap_or(Duration::MAX)
                    .min(Duration::from_millis(20));
                tokio::select! {
                    biased;
                    _ = &mut timeout => {
                        self.check(deadline)?;
                        bail!("timeout: Request exceeded {} ms", budget.as_millis());
                    }
                    result = &mut future => {
                        self.check(deadline)?;
                        return result;
                    }
                    _ = tokio::time::sleep(poll) => {}
                }
            }
        })
    }
    fn send(&self, input: &Url, options: &RequestOptions) -> Result<FetchedPage> {
        self.send_with_navigation(input, options, None)
    }

    fn send_with_navigation(
        &self,
        input: &Url,
        options: &RequestOptions,
        navigation: Option<&NavigationPolicy<'_>>,
    ) -> Result<FetchedPage> {
        self.run_io(
            Duration::from_millis(options.timeout_ms.unwrap_or(self.options.timeout_ms)),
            options.abandon_deadline,
            self.send_async(input, options, navigation, None),
        )
    }

    /// Keep terminal response metadata if a diagnostic body cannot be read.
    pub(crate) fn observe_response(
        &self,
        input: &str,
        mut options: RequestOptions,
    ) -> Result<(FetchedPage, bool)> {
        let url = canonical(input)?;
        options.follow_redirects = false;
        let _slot = self.take_slot(&host(&url), options.abandon_deadline)?;
        let mut observed = None;
        let result = self.run_io(
            Duration::from_millis(options.timeout_ms.unwrap_or(self.options.timeout_ms)),
            options.abandon_deadline,
            self.send_async(&url, &options, None, Some(&mut observed)),
        );
        match result {
            Ok(page) => {
                let body_read = options.read_body && !diagnostic_metadata_only(&page);
                Ok((page, body_read))
            }
            Err(error) => observed.map(|page| (page, false)).ok_or(error),
        }
    }

    // Called only after checking this hop's origin, port and resolved addresses.
    // A changed DNS answer or trust root must never reuse a previous socket.
    fn http_client(&self, url: &Url, addresses: Vec<SocketAddr>) -> Result<Client> {
        let origin = url.origin();
        let authority = self.fixture_fingerprint().copied();
        let mut slot = self
            .shared
            .http
            .lock()
            .map_err(|_| anyhow!("HTTP client poisoned"))?;
        if let Some(cached) = slot.as_ref()
            && cached.origin == origin
            && cached.addresses == addresses
            && cached.authority == authority
            && cached.user_agent == self.options.user_agent
        {
            return Ok(cached.client.clone());
        }
        let mut tls = self.tls_config()?;
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        let mut builder = Client::builder().tls_backend_preconfigured(tls).no_proxy();
        if let Some(proxy) = self.network.as_ref().and_then(|n| n.proxy.as_ref()) {
            // socks5 (local resolution) uses the same pinned resolver below.
            builder = builder.proxy(proxy.clone());
        }
        let client = builder
            // Decode only in our bounded reader, preserving wire headers and sizes.
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .pool_max_idle_per_host(2)
            .pool_idle_timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(url.host_str().unwrap(), &addresses)
            .user_agent(&self.options.user_agent)
            .build()?;
        *slot = Some(HttpClient {
            origin,
            addresses,
            authority,
            user_agent: self.options.user_agent.clone(),
            client: client.clone(),
        });
        Ok(client)
    }

    async fn send_async(
        &self,
        input: &Url,
        options: &RequestOptions,
        navigation: Option<&NavigationPolicy<'_>>,
        observed: Option<&mut Option<FetchedPage>>,
    ) -> Result<FetchedPage> {
        let mut url = input.clone();
        let origin = input.origin();
        let start = Instant::now();
        let timeout = Duration::from_millis(options.timeout_ms.unwrap_or(self.options.timeout_ms));
        let mut method =
            Method::from_bytes(options.method.as_bytes()).context("Invalid HTTP method")?;
        let mut chain = vec![];
        for _ in 0..=20 {
            self.check(options.abandon_deadline)?;
            check_fetch_port(&url)?;
            let addresses = self
                .socket_addresses(&url, options.private_origin.as_ref())
                .await?;
            let remaining = timeout
                .checked_sub(start.elapsed())
                .filter(|d| !d.is_zero())
                .ok_or_else(|| anyhow!("timeout: Request exceeded {} ms", timeout.as_millis()))?;
            let remaining = options
                .abandon_deadline
                .map(|d| remaining.min(d.saturating_duration_since(Instant::now())))
                .unwrap_or(remaining);
            if remaining.is_zero() {
                bail!("abandoned: Request abandoned by its caller")
            }
            let client = self.http_client(&url, addresses)?;
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static("*/*"),
            );
            headers.insert(
                reqwest::header::ACCEPT_ENCODING,
                reqwest::header::HeaderValue::from_static("gzip, deflate, br"),
            );
            for (k, v) in &options.headers {
                if matches!(
                    k.to_ascii_lowercase().as_str(),
                    "host" | "content-length" | "connection" | "proxy-authorization"
                ) {
                    continue;
                }
                if url.origin() != origin
                    && matches!(k.to_ascii_lowercase().as_str(), "authorization" | "cookie")
                {
                    continue;
                }
                headers.insert(
                    reqwest::header::HeaderName::from_bytes(k.as_bytes())?,
                    reqwest::header::HeaderValue::from_str(v)?,
                );
            }
            if let Some(profile) = &self.network
                && url.origin() == profile.origin
            {
                if profile.private() && !matches!(method, Method::GET | Method::HEAD) {
                    bail!("Private request profiles permit GET and HEAD only");
                }
                for (key, value) in &profile.headers {
                    headers.insert(key, value.clone());
                }
            }
            if let Some(n) = options.prefix_bytes {
                headers.insert(
                    reqwest::header::RANGE,
                    reqwest::header::HeaderValue::from_str(&format!(
                        "bytes=0-{}",
                        n.saturating_sub(1)
                    ))?,
                );
            }
            let mut request = client
                .request(method.clone(), url.clone())
                .timeout(remaining)
                .headers(headers);
            if let Some(body) = &options.body
                && method != Method::GET
                && method != Method::HEAD
            {
                request = request.body(body.clone());
            }
            self.shared.request_count.fetch_add(1, Ordering::Relaxed);
            self.check(options.abandon_deadline)?;
            let response = match request.send().await {
                Ok(response) => response,
                Err(error) => {
                    self.check(options.abandon_deadline)?;
                    if self.network.as_ref().is_some_and(|n| n.proxy.is_some()) {
                        bail!("SOCKS5 route failed; direct fallback is disabled");
                    }
                    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&error);
                    while let Some(current) = cause {
                        if current
                            .downcast_ref::<std::io::Error>()
                            .is_some_and(|io| io.kind() == std::io::ErrorKind::ConnectionRefused)
                        {
                            bail!("refused: Connection refused")
                        }
                        cause = current.source();
                    }
                    if error.is_timeout() {
                        bail!("timeout: Request timed out")
                    }
                    return Err(error.into());
                }
            };
            self.check(options.abandon_deadline)?;
            if let Some(profile) = &self.network
                && profile.private()
            {
                for value in response.headers().values() {
                    profile.check_response(&String::from_utf8_lossy(value.as_bytes()))?;
                }
            }
            let status = response.status().as_u16();
            let mut hop = json!({"url":url.as_str(),"statusCode":status});
            if (300..400).contains(&status)
                && let Some(location) = response.headers().get("location")
            {
                hop["location"] = json!(location.to_str()?);
            }
            chain.push(hop);
            if options.follow_redirects
                && (300..400).contains(&status)
                && let Some(location) = response.headers().get("location")
            {
                let next = canonical(url.join(location.to_str()?)?.as_str())?;
                if options.bytes_only
                    && let Some(set) = self.capture.as_ref().filter(|s| s.warc)
                {
                    if self.can_capture(input)
                        && self.can_capture(&url)
                        && self.can_capture(&next)
                        && !response.headers().iter().any(|(name, value)| {
                            crate::captures::private_header(
                                name.as_str(),
                                value.to_str().unwrap_or_default(),
                            )
                        })
                    {
                        // Transport follows the Location without reading the redirect body.
                        set.record(url.as_str(),"warc-redirect",Some(&[]),json!({"status":status,"document":input.as_str(),"headers":{"location":next.as_str()}}));
                    } else {
                        set.omit();
                    }
                }
                if let Some(repeated) = chain.iter().find(|h| h["url"] == next.as_str()) {
                    chain.push(repeated.clone());
                    return Err(RedirectLoop(chain).into());
                }
                if navigation.is_some_and(|allowed| !allowed(&next)) {
                    return Err(CrawlRedirectDenied {
                        destination: next.to_string(),
                        hops: chain,
                    }
                    .into());
                }
                if status == 303 && method != Method::HEAD
                    || matches!(status, 301 | 302) && method == Method::POST
                {
                    method = Method::GET;
                }
                url = next;
                continue;
            }
            let mut headers = HashMap::with_capacity(response.headers().len());
            for (k, v) in response.headers() {
                headers
                    .entry(k.as_str().to_owned())
                    .and_modify(|s: &mut String| {
                        // RFC 6797 §8.1 requires processing the first HSTS field only.
                        if k.as_str() == "strict-transport-security" {
                            return;
                        }
                        s.push_str(match k.as_str() {
                            // Each X-Robots-Tag field starts a new crawler scope.
                            "set-cookie" | "x-robots-tag" => "\n",
                            _ => ", ",
                        });
                        s.push_str(v.to_str().unwrap_or(""));
                    })
                    .or_insert_with(|| v.to_str().unwrap_or("").to_owned());
            }
            let response_time_ms = super::response_millis(start.elapsed());
            let mut page = FetchedPage {
                url,
                html: String::new(),
                bytes: Vec::new(),
                headers,
                status,
                response_time_ms,
                redirect_chain: chain,
            };
            if let Some(observed) = observed {
                *observed = Some(page.clone());
                if diagnostic_metadata_only(&page) {
                    return Ok(page);
                }
            }
            if options.read_body && method != Method::HEAD {
                page.bytes = read_decoded_body(
                    response,
                    page.headers
                        .get("content-encoding")
                        .map(String::as_str)
                        .unwrap_or(""),
                    options.max_bytes,
                    options.prefix_bytes,
                )
                .await?;
                if let Some(profile) = &self.network
                    && profile.private()
                {
                    profile.check_response(&String::from_utf8_lossy(&page.bytes))?;
                }
                if !options.bytes_only {
                    page.html = String::from_utf8_lossy(&page.bytes).into_owned();
                }
            }
            return Ok(page);
        }
        bail!("Too many redirects")
    }
    pub fn pin_entry_redirects(&self, input: &str) -> Result<()> {
        if self.strict || self.open || self.simulated_robots.is_some() {
            return Ok(());
        }
        let mut current = canonical(input)?;
        self.run_io(
            Duration::from_millis(self.timeout_ms),
            None,
            self.socket_addresses(&current, None),
        )?;
        if self
            .shared
            .pins
            .lock()
            .map_err(|_| anyhow!("HTTP policy poisoned"))?
            .is_empty()
        {
            return Ok(());
        }
        for _ in 0..5 {
            self.check(None)?;
            let Ok(response) = self.send(
                &current,
                &RequestOptions {
                    follow_redirects: false,
                    read_body: false,
                    retry_rate_limits: false,
                    scheduled: false,
                    ..Default::default()
                },
            ) else {
                self.check(None)?;
                break;
            };
            if !(300..400).contains(&response.status) {
                break;
            }
            let Some(location) = response.header("location") else {
                break;
            };
            let Some(next) = current
                .join(location)
                .ok()
                .and_then(|url| canonical(url.as_str()).ok())
            else {
                break;
            };
            if self.check_origin(&next).is_err() {
                break;
            }
            let key = pin_key(&next);
            if !self
                .shared
                .pins
                .lock()
                .map_err(|_| anyhow!("HTTP policy poisoned"))?
                .contains_key(&key)
            {
                let ips = self
                    .run_io(
                        Duration::from_millis(self.timeout_ms),
                        None,
                        self.resolve_scoped_addresses(&next),
                    )
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| a.ip())
                    .collect::<Vec<_>>();
                if ips.is_empty()
                    || ips
                        .iter()
                        .any(|ip| !private_ip(*ip) || metadata_address(*ip))
                {
                    break;
                }
                self.shared
                    .pins
                    .lock()
                    .map_err(|_| anyhow!("HTTP policy poisoned"))?
                    .insert(key, ips);
            }
            self.shared
                .entry_origins
                .lock()
                .map_err(|_| anyhow!("HTTP policy poisoned"))?
                .insert(next.origin().ascii_serialization());
            current = next;
        }
        Ok(())
    }

    /// Re-establish address pins for the entry's saved redirect chain without refetching it.
    pub(crate) fn restore_entry_redirects(&self, input: &str, chain: &[Value]) -> Result<()> {
        if self.strict || self.open {
            return Ok(());
        }
        let entry = canonical(input)?;
        self.run_io(
            Duration::from_millis(self.timeout_ms),
            None,
            self.socket_addresses(&entry, None),
        )?;
        if self
            .shared
            .pins
            .lock()
            .map_err(|_| anyhow!("HTTP policy poisoned"))?
            .is_empty()
            || !chain
                .first()
                .and_then(|hop| hop["url"].as_str())
                .and_then(|url| canonical(url).ok())
                .is_some_and(|url| url.origin() == entry.origin())
        {
            return Ok(());
        }
        for hop in chain.iter().skip(1).take(5) {
            let Some(url) = hop["url"].as_str().and_then(|url| canonical(url).ok()) else {
                break;
            };
            if self.check_origin(&url).is_err() {
                break;
            }
            let ips = self
                .run_io(
                    Duration::from_millis(self.timeout_ms),
                    None,
                    self.resolve_scoped_addresses(&url),
                )?
                .into_iter()
                .map(|address| address.ip())
                .collect::<Vec<_>>();
            if ips.is_empty()
                || ips
                    .iter()
                    .any(|ip| !private_ip(*ip) || metadata_address(*ip))
            {
                break;
            }
            self.shared
                .pins
                .lock()
                .map_err(|_| anyhow!("HTTP policy poisoned"))?
                .insert(pin_key(&url), ips);
            self.shared
                .entry_origins
                .lock()
                .map_err(|_| anyhow!("HTTP policy poisoned"))?
                .insert(url.origin().ascii_serialization());
        }
        Ok(())
    }
}
fn diagnostic_metadata_only(page: &FetchedPage) -> bool {
    matches!(page.status, 301 | 302 | 303 | 307 | 308 | 429)
        || page.status == 503 && page.header("retry-after").is_some()
}
fn interrupted(error: &anyhow::Error) -> bool {
    let message = error.to_string();
    message.starts_with("aborted:") || message.starts_with("abandoned:")
}
pub(crate) struct SlotGuard {
    shared: Arc<Shared>,
    host: String,
    ticket: u64,
    global: bool,
}
impl Drop for SlotGuard {
    fn drop(&mut self) {
        if let Ok(mut scheduler) = self.shared.scheduler.lock() {
            if self.global {
                scheduler.active = scheduler.active.saturating_sub(1)
            }
            if let Some(state) = scheduler.hosts.get_mut(&self.host) {
                state.active = state.active.saturating_sub(1);
                state.waiting.retain(|t| *t != self.ticket);
                if state.active == 0
                    && state.waiting.is_empty()
                    && state.paused_until.is_none_or(|t| t <= Instant::now())
                {
                    scheduler.hosts.remove(&self.host);
                }
            }
            scheduler.global_waiting.retain(|t| *t != self.ticket);
            self.shared.changed.notify_all();
        }
    }
}
pub(crate) fn page_headers() -> Vec<(String, String)> {
    vec![
        (
            "Accept".into(),
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".into(),
        ),
        ("Accept-Language".into(), "en-US,en;q=0.5".into()),
    ]
}
fn all_address_families(
    mut builder: ResolverBuilder<TokioRuntimeProvider>,
) -> Result<TokioResolver, NetError> {
    builder.options_mut().ip_strategy = LookupIpStrategy::Ipv4AndIpv6;
    builder.build()
}
// DNS answers are optional. Never shorten an answer or evict an entry pin.
fn cache_dns(cache: &mut HashMap<String, DnsEntry>, host: &str, entry: DnsEntry) {
    const MAX_ENTRIES: usize = 256;
    const MAX_PAYLOAD: usize = 4096;
    let bytes = match &entry.result {
        Ok(addresses) => addresses.capacity().saturating_mul(size_of::<IpAddr>()),
        Err(message) => message.capacity(),
    };
    if host.len().saturating_add(bytes) > MAX_PAYLOAD {
        return;
    }
    if cache.len() >= MAX_ENTRIES {
        let now = Instant::now();
        cache.retain(|_, entry| entry.valid_until > now);
        if cache.len() >= MAX_ENTRIES
            && let Some(key) = cache
                .iter()
                .min_by_key(|(_, entry)| entry.valid_until)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&key);
        }
    }
    cache.insert(host.to_owned(), entry);
}

async fn resolve_addresses(
    url: &Url,
    cache: &Mutex<HashMap<String, DnsEntry>>,
) -> Result<Vec<SocketAddr>> {
    let hostname = url
        .host_str()
        .ok_or_else(|| anyhow!("URL has no host"))?
        .trim_matches(['[', ']']);
    let port = url.port_or_known_default().unwrap_or(80);
    if let Ok(ip) = hostname.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    {
        let mut cache = cache
            .lock()
            .map_err(|_| anyhow!("Name resolver cache poisoned"))?;
        if let Some(entry) = cache
            .get(hostname)
            .filter(|entry| entry.valid_until > Instant::now())
        {
            return entry
                .result
                .clone()
                .map(|ips| {
                    ips.into_iter()
                        .map(|ip| SocketAddr::new(ip, port))
                        .collect()
                })
                .map_err(anyhow::Error::msg);
        }
        cache.remove(hostname);
    }
    let resolver = TokioResolver::builder_tokio()
        .and_then(all_address_families)
        .context("network: Name resolver initialization failed")?;
    let ips = resolver
        .lookup_ip(hostname)
        .await
        .map_err(|error| match error {
            NetError::Dns(DnsError::NoRecordsFound(records))
                if matches!(
                    records.response_code,
                    ResponseCode::NXDomain | ResponseCode::NoError
                ) =>
            {
                let message = "dns: Domain does not resolve";
                if let Some(ttl) = records.negative_ttl.filter(|ttl| *ttl > 0)
                    && let Ok(mut cache) = cache.lock()
                {
                    cache_dns(
                        &mut cache,
                        hostname,
                        DnsEntry {
                            result: Err(message.into()),
                            valid_until: Instant::now() + Duration::from_secs(u64::from(ttl)),
                        },
                    );
                }
                anyhow!(message)
            }
            _ => anyhow!("network: Name resolution did not return a usable answer"),
        })?;
    let addresses = ips.iter().collect::<Vec<_>>();
    if let Ok(mut cache) = cache.lock() {
        cache_dns(
            &mut cache,
            hostname,
            DnsEntry {
                result: Ok(addresses.clone()),
                valid_until: ips.valid_until(),
            },
        );
    }
    Ok(addresses
        .into_iter()
        .map(|ip| SocketAddr::new(ip, port))
        .collect())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BodyLimitExceeded {
    pub limit: usize,
    pub decoded: bool,
}

impl BodyLimitExceeded {
    pub(crate) fn from_error(error: &anyhow::Error) -> Option<&Self> {
        error.chain().find_map(|cause| {
            cause.downcast_ref::<Self>().or_else(|| {
                cause
                    .downcast_ref::<std::io::Error>()?
                    .get_ref()?
                    .downcast_ref::<Self>()
            })
        })
    }
}

impl std::fmt::Display for BodyLimitExceeded {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Response exceeded {} byte safety limit",
            self.limit
        )
    }
}

impl std::error::Error for BodyLimitExceeded {}

fn content_codings(encoding: &str) -> impl DoubleEndedIterator<Item = &str> + Clone {
    encoding
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("identity"))
}

async fn read_decoded_body(
    response: reqwest::Response,
    encoding: &str,
    max_bytes: usize,
    prefix: Option<usize>,
) -> Result<Vec<u8>> {
    let mut wire_bytes = 0usize;
    let identity = content_codings(encoding).next().is_none();
    let mut stream = response
        .bytes_stream()
        .map_err(std::io::Error::other)
        .map(move |chunk| {
            let chunk = chunk?;
            wire_bytes = wire_bytes.saturating_add(chunk.len());
            if wire_bytes > max_bytes {
                return Err(std::io::Error::other(BodyLimitExceeded {
                    limit: max_bytes,
                    decoded: identity,
                }));
            }
            Ok(chunk)
        });
    if identity {
        // Copy each wire chunk directly into the result. The stream still
        // enforces the wire limit before any prefix truncation.
        let limit = prefix.unwrap_or(max_bytes).min(max_bytes);
        let mut bytes = Vec::new();
        while prefix.is_none() || bytes.len() < limit {
            let Some(chunk) = stream.next().await else {
                break;
            };
            let chunk = chunk?;
            let n = chunk.len().min(limit - bytes.len());
            if bytes.len() + n > bytes.capacity() && bytes.capacity() > limit / 2 {
                bytes.reserve_exact(limit - bytes.len());
            }
            bytes.extend_from_slice(&chunk[..n]);
            tokio::task::yield_now().await;
        }
        return Ok(bytes);
    }
    decode_reader(
        Box::new(tokio_util::io::StreamReader::new(stream)),
        encoding,
        max_bytes,
        prefix,
    )
    .await
}
pub(super) async fn decode_reader(
    mut reader: Box<dyn AsyncRead + Unpin + Send>,
    encoding: &str,
    max_bytes: usize,
    prefix: Option<usize>,
) -> Result<Vec<u8>> {
    // Each nested decoder retains its own buffers. Bound the chain before
    // constructing any decoder or reading a deflate header.
    const MAX_CODINGS: usize = 5;
    let codings = content_codings(encoding);
    if codings.clone().nth(MAX_CODINGS).is_some() {
        bail!("Content-Encoding exceeds the limit of {MAX_CODINGS} compression layers");
    }
    for coding in codings.rev() {
        reader = match coding.to_ascii_lowercase().as_str() {
            "gzip" | "x-gzip" => {
                let mut decoder =
                    async_compression::tokio::bufread::GzipDecoder::new(BufReader::new(reader));
                decoder.multiple_members(true);
                Box::new(decoder)
            }
            "br" => Box::new(async_compression::tokio::bufread::BrotliDecoder::new(
                BufReader::new(reader),
            )),
            "deflate" => {
                let mut buffered = BufReader::new(reader);
                let mut first = [0u8; 2];
                buffered.read_exact(&mut first).await?;
                let zlib = (first[0] & 0x0f) == 8
                    && (first[0] as u16 * 256 + first[1] as u16).is_multiple_of(31);
                let buffered = BufReader::new(std::io::Cursor::new(first).chain(buffered));
                if zlib {
                    Box::new(async_compression::tokio::bufread::ZlibDecoder::new(
                        buffered,
                    ))
                } else {
                    Box::new(async_compression::tokio::bufread::DeflateDecoder::new(
                        buffered,
                    ))
                }
            }
            other => bail!("Unsupported content encoding: {other}"),
        };
    }
    let limit = prefix.unwrap_or(max_bytes).min(max_bytes);
    let mut bytes = Vec::with_capacity(limit.min(8192));
    let mut chunk = [0; 8192];
    loop {
        if prefix.is_some() && bytes.len() == limit {
            break;
        }
        let need = if prefix.is_some() {
            chunk.len().min(limit - bytes.len())
        } else {
            chunk.len()
        };
        let n = reader.read(&mut chunk[..need]).await?;
        if n == 0 {
            break;
        }
        if bytes.len().saturating_add(n) > limit {
            return Err(BodyLimitExceeded {
                limit,
                decoded: true,
            }
            .into());
        }
        // Cap the last geometric growth at the admitted body size. A 50 MiB
        // sitemap would otherwise keep a 64 MiB vector.
        if bytes.len() + n > bytes.capacity() && bytes.capacity() > limit / 2 {
            bytes.reserve_exact(limit - bytes.len());
        }
        bytes.extend_from_slice(&chunk[..n]);
        tokio::task::yield_now().await;
    }
    Ok(bytes)
}
fn metadata_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_link_local()
                || v.octets() == [100, 100, 100, 200]
                || v.octets() == [192, 0, 0, 192]
        }
        IpAddr::V6(v) => {
            let g = v.segments();
            (g[0] & 0xffc0) == 0xfe80
                || (g[0] == 0x64 && g[1] == 0xff9b && g[2] == 1)
                || v == "fd00:ec2::254".parse::<std::net::Ipv6Addr>().unwrap()
                || super::embedded_ipv4(v).is_some_and(|v| metadata_address(IpAddr::V4(v)))
        }
    }
}

#[cfg(test)]
mod recovery_regressions {
    use super::*;
    use hickory_resolver::config::{NameServerConfig, ResolverConfig};

    #[test]
    fn proxy_obeys_origin_checks_and_cancellation_during_handshake() -> Result<()> {
        use std::{net::TcpListener, thread};
        let proxy = TcpListener::bind("127.0.0.1:0")?;
        let url = Url::parse("http://127.0.0.1:8111/")?;
        let settings = json!({"name":"test","allow_mcp":true,"origin":url.origin().ascii_serialization(),"proxy":format!("socks5://{}",proxy.local_addr()?)});
        let mut fetcher = Fetcher::new(&url, 5000);
        fetcher.network = Some(Arc::new(crate::network_profile::NetworkProfile::parse(
            &settings.to_string(),
            "test",
            &url,
            true,
        )?));
        let blocked = fetcher.clone().with_network_mode("strict", vec![]);
        assert!(
            blocked
                .request(url.as_str(), RequestOptions::default())
                .is_err()
        );
        proxy.set_nonblocking(true)?;
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let client = fetcher.with_cancel(cancel.clone());
        let worker = thread::spawn(move || client.request(url.as_str(), RequestOptions::default()));
        let start = Instant::now();
        let _socket = loop {
            match proxy.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(3) =>
                {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(error) => return Err(error.into()),
            }
        };
        let start = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        assert!(
            worker
                .join()
                .unwrap()
                .err()
                .unwrap()
                .to_string()
                .to_lowercase()
                .contains("cancel")
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        Ok(())
    }

    fn local_resolver(address: SocketAddr) -> ResolverBuilder<TokioRuntimeProvider> {
        let mut nameserver = NameServerConfig::udp_and_tcp(address.ip());
        nameserver.trust_negative_responses = false;
        for connection in &mut nameserver.connections {
            connection.port = address.port();
        }
        let config = ResolverConfig::from_name_servers(vec![nameserver]);
        TokioResolver::builder_with_config(config, TokioRuntimeProvider::default())
    }
    #[tokio::test]
    async fn pooled_requests_recheck_policy_and_preserve_wire_and_lossy_html() -> Result<()> {
        use axum::{Router, extract::ConnectInfo, routing::get};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = Url::parse(&format!("http://{}/", listener.local_addr()?))?;
        let connections = Arc::new(Mutex::new(HashSet::new()));
        let seen = connections.clone();
        let site = Router::new().route(
            "/",
            get(move |ConnectInfo(peer): ConnectInfo<SocketAddr>| {
                seen.lock().unwrap().insert(peer);
                async { b"a\xffb".as_slice() }
            }),
        );
        let server = axum::serve(
            listener,
            site.into_make_service_with_connect_info::<SocketAddr>(),
        );
        let requests = tokio::task::spawn_blocking(move || -> Result<()> {
            let f = Fetcher::new(&url, 5000);
            let first = f.fetch_page(url.as_str(), 5000)?;
            assert_eq!(first.bytes, b"a\xffb");
            assert_eq!(first.html, "a\u{fffd}b");
            let strict = f.clone().with_network_mode("strict", vec![]);
            let denied = strict.fetch_page(url.as_str(), 5000).unwrap_err();
            assert!(denied.to_string().contains("private-address"));
            for _ in 1..8 {
                let next = f.clone().fetch_crawl_page(url.as_str(), 5000, None)?;
                assert_eq!(next.html, first.html);
                assert!(next.bytes.is_empty());
            }
            assert_eq!(f.request_count(), 8);
            Ok(())
        });
        tokio::select! {
            result = server => bail!("Unexpected HTTP fixture exit: {result:?}"),
            result = requests => result??,
        }
        // A just-completed socket may still be returning to the pool.
        assert!((1..8).contains(&connections.lock().unwrap().len()));
        Ok(())
    }

    #[test]
    fn transport_clones_share_one_lazy_driver_and_can_drop_in_async_context() -> Result<()> {
        let f = Fetcher::offline(&Url::parse("https://example.test/")?, 1000);
        assert!(f.shared.runtime.lock().unwrap().is_none());
        let id = || async { Ok(Handle::current().id()) };
        let first = f.run_io(Duration::from_secs(1), None, id())?;
        let other = f.clone();
        let second = std::thread::spawn(move || other.run_io(Duration::from_secs(1), None, id()))
            .join()
            .unwrap()?;
        assert_eq!(first, second);
        let shared = Arc::downgrade(&f.shared);
        Builder::new_current_thread()
            .build()?
            .block_on(async move { drop(f) });
        assert!(shared.upgrade().is_none());
        Ok(())
    }

    #[test]
    fn pending_async_dns_is_cancelled_without_a_blocking_resolver_worker() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let address = socket.local_addr().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let f = Fetcher::offline(
            &Url::parse("https://pending.invalid.example/").unwrap(),
            300000,
        )
        .with_cancel(cancel.clone());
        let worker = std::thread::spawn(move || {
            f.run_io(Duration::from_secs(300), None, async {
                let resolver = local_resolver(address).build()?;
                resolver.lookup_ip("pending.invalid.example.").await?;
                Ok(())
            })
        });
        let mut query = [0; 512];
        assert!(socket.recv_from(&mut query).unwrap().0 > 0);
        let start = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        assert!(
            worker
                .join()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("aborted")
        );
        assert!(start.elapsed() < Duration::from_millis(500));
    }
    #[test]
    fn dns_cache_expiry_and_policy_checks_remain_independent() {
        let f = Fetcher::offline(&Url::parse("https://audited.example/").unwrap(), 1000);
        f.shared.dns.lock().unwrap().insert(
            "cached.example".into(),
            DnsEntry {
                result: Ok(vec!["127.0.0.1".parse().unwrap()]),
                valid_until: Instant::now() + Duration::from_secs(60),
            },
        );
        let target = Url::parse("http://cached.example:8765/").unwrap();
        for mode in ["auto", "strict"] {
            let guarded = f.clone().with_network_mode(mode, vec![]);
            assert!(
                guarded
                    .run_io(
                        Duration::from_secs(1),
                        None,
                        guarded.socket_addresses(&target, None)
                    )
                    .unwrap_err()
                    .to_string()
                    .contains("private-address")
            );
        }
        let open = f.clone().with_network_mode("open", vec![]);
        assert_eq!(
            open.run_io(
                Duration::from_secs(1),
                None,
                open.socket_addresses(&target, None)
            )
            .unwrap(),
            vec!["127.0.0.1:8765".parse().unwrap()]
        );
        f.shared.dns.lock().unwrap().insert(
            "localhost".into(),
            DnsEntry {
                result: Err("dns: stale negative".into()),
                valid_until: Instant::now() - Duration::from_millis(1),
            },
        );
        let ips = f
            .resolve_destination("http://localhost:8765/", 1000)
            .unwrap();
        assert!(!ips.is_empty());
        assert!(ips.iter().all(|ip| ip.is_loopback()));
        assert!(f.shared.dns.lock().unwrap()["localhost"].result.is_ok());
    }
    #[test]
    fn a_public_entry_cannot_gain_private_trust_after_a_later_dns_answer() {
        let url = Url::parse("http://rebound.example:8765/").unwrap();
        let f = Fetcher::offline(&url, 1000);
        for (ip, expected_private) in [("8.8.8.8", false), ("127.0.0.1", true)] {
            f.shared.dns.lock().unwrap().insert(
                "rebound.example".into(),
                DnsEntry {
                    result: Ok(vec![ip.parse().unwrap()]),
                    valid_until: Instant::now() + Duration::from_secs(60),
                },
            );
            let result = f.run_io(Duration::from_secs(1), None, f.socket_addresses(&url, None));
            if expected_private {
                assert!(result.unwrap_err().to_string().contains("private-address"));
            } else {
                assert_eq!(result.unwrap()[0].ip(), ip.parse::<IpAddr>().unwrap());
            }
        }
        assert!(f.shared.pins.lock().unwrap().is_empty());
        assert_eq!(f.request_count(), 0);
    }
    #[test]
    fn real_dns_collects_both_families_before_rejecting_a_mixed_private_answer() {
        use hickory_resolver::proto::{
            op::Message,
            rr::{
                RData, Record, RecordType,
                rdata::{A, AAAA},
            },
        };
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let address = socket.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let mut bytes = [0; 1024];
                let (size, peer) = socket.recv_from(&mut bytes).unwrap();
                let request = Message::from_vec(&bytes[..size]).unwrap();
                let query = request.queries[0].clone();
                let data = match query.query_type() {
                    RecordType::A => RData::A(A("8.8.8.8".parse().unwrap())),
                    RecordType::AAAA => RData::AAAA(AAAA("::1".parse().unwrap())),
                    kind => panic!("Unexpected query {kind:?}"),
                };
                let mut response = Message::response(request.metadata.id, request.metadata.op_code);
                response.metadata.authoritative = true;
                response.metadata.recursion_available = true;
                response
                    .add_queries([query.clone()])
                    .add_answer(Record::from_rdata(query.name().clone(), 60, data));
                socket.send_to(&response.to_vec().unwrap(), peer).unwrap();
            }
        });
        let url = Url::parse("http://mixed.example:8765/").unwrap();
        let f = Fetcher::offline(&url, 1000);
        let ips = f
            .run_io(Duration::from_secs(1), None, async {
                let resolver = all_address_families(local_resolver(address))?;
                Ok(resolver
                    .lookup_ip("mixed.example.")
                    .await?
                    .iter()
                    .collect::<Vec<_>>())
            })
            .unwrap();
        server.join().unwrap();
        assert!(ips.contains(&"8.8.8.8".parse().unwrap()));
        assert!(ips.contains(&"::1".parse().unwrap()));
        f.shared.dns.lock().unwrap().insert(
            "mixed.example".into(),
            DnsEntry {
                result: Ok(ips),
                valid_until: Instant::now() + Duration::from_secs(60),
            },
        );
        assert!(
            f.run_io(Duration::from_secs(1), None, f.socket_addresses(&url, None))
                .unwrap_err()
                .to_string()
                .contains("private-address")
        );
        assert_eq!(f.request_count(), 0);
    }
}

#[cfg(test)]
mod response_staging_tests {
    use super::*;

    #[test]
    fn status_fallback_is_retained_on_cache_hits_and_get_failure() {
        use std::{io::BufRead, net::TcpListener};
        for success in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
            let server = std::thread::spawn(move || {
                for (method, status) in [("HEAD", 405), ("GET", 200)] {
                    let (mut socket, _) = listener.accept().unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut lines = std::io::BufReader::new(&socket).lines().map(Result::unwrap);
                    assert!(lines.next().unwrap().starts_with(method));
                    for line in lines {
                        if line.is_empty() {
                            break;
                        }
                    }
                    if method == "GET" && !success {
                        break;
                    }
                    write!(
                        socket,
                        "HTTP/1.1 {status} Test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                }
            });
            let fetcher = Fetcher::new(&url, 2000);
            for _ in 0..2 {
                let observation = fetcher.status_observation(url.as_str(), None, None);
                if success {
                    let (page, head, method) = observation.unwrap();
                    assert_eq!((page.status, head, method), (200, Some(405), Some("GET")));
                } else {
                    assert_eq!(rejected_head(&observation.err().unwrap()), Some(405));
                }
            }
            server.join().unwrap();
        }
    }

    #[test]
    fn diagnostic_response_keeps_headers_when_body_is_unavailable() {
        use std::{io::BufRead, net::TcpListener};

        for (code, status) in [(403, "403 Forbidden"), (429, "429 Too Many Requests")] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(&mut socket);
                let mut line = String::new();
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                let _ = write!(
                    socket,
                    "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nRetry-After: 30\r\nContent-Length: 16\r\nConnection: close\r\n\r\noversized sample"
                );
            });
            let fetcher = Fetcher::new(&url, 2000);
            let (page, body_read) = fetcher
                .observe_response(
                    url.as_str(),
                    RequestOptions {
                        max_bytes: 4,
                        ..Default::default()
                    },
                )
                .unwrap();
            server.join().unwrap();
            assert!(!body_read);
            assert_eq!(page.status, code);
            assert_eq!(page.header("retry-after"), Some("30"));
            assert_eq!(page.redirect_chain[0]["statusCode"], code);
            assert_eq!(fetcher.request_count(), 1);
        }
    }

    #[test]
    fn exact_memo_reads_spilled_wire_and_lossy_text_without_retrying() {
        let url = Url::parse("https://example.test/").unwrap();
        let fetcher = Fetcher::offline(&url, 1000);
        let staging = &fetcher.shared.memo_bodies;
        let wire = b"<title>\xff\xfe</title>";
        let text = String::from_utf8_lossy(wire).into_owned();
        let first = fetcher
            .memoized_page("key".into(), None, || {
                Ok(FetchedPage {
                    url: url.clone(),
                    bytes: wire.to_vec(),
                    html: text.clone(),
                    headers: HashMap::from([("content-length".into(), wire.len().to_string())]),
                    status: 404,
                    response_time_ms: 0.12345678901234567,
                    redirect_chain: vec![json!({"url":url,"statusCode":404})],
                })
            })
            .unwrap();
        let hit = fetcher
            .memoized_page("key".into(), None, || {
                panic!("cached requests keep their original response")
            })
            .unwrap();
        assert_eq!(hit.bytes, wire);
        assert_eq!(hit.html, text);
        assert_eq!(hit.headers, first.headers);
        assert_eq!(hit.url, first.url);
        assert_eq!(hit.status, first.status);
        assert_eq!(hit.redirect_chain, first.redirect_chain);
        assert_eq!(
            hit.response_time_ms.to_bits(),
            first.response_time_ms.to_bits()
        );
        let mut file = staging.file.lock().unwrap();
        file.as_mut().unwrap().set_len(0).unwrap();
        drop(file);
        assert!(
            fetcher
                .memoized_page("key".into(), None, || unreachable!())
                .is_err()
        );
        assert!(fetcher.check_body_staging().is_err());
    }
}
