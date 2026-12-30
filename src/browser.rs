//! Native Chromium DevTools capture. Remote HTTP responses are fulfilled by the
//! DNS-pinned Rust transport; a rejecting local proxy fences browser networking.
pub(crate) mod lighthouse;
pub(crate) mod signin;
use crate::context::{Fetcher, RequestOptions, validate_url};
use anyhow::{Context as _, Result, anyhow, bail};
use base64::{
    Engine as _, display::Base64Display, engine::general_purpose::STANDARD, read::DecoderReader,
};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{ErrorKind, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tungstenite::{HandshakeError, WebSocket, protocol::Message};
const DEFAULT_UA: &str = crate::AUDIT_USER_AGENT;
pub(crate) const MOBILE_VERSION_ERROR: &str =
    "Mobile parity not measured - Browser.getVersion did not provide a valid Chromium version";

fn chromium_major(product: &Value) -> Result<u32> {
    let invalid = || anyhow!(MOBILE_VERSION_ERROR);
    let (name, version) = product
        .as_str()
        .and_then(|s| s.split_once('/'))
        .ok_or_else(invalid)?;
    let mut parts = version.split('.');
    let major = parts.next().unwrap_or_default();
    if !matches!(name, "Chrome" | "HeadlessChrome")
        || !major.bytes().all(|b| b.is_ascii_digit())
        || parts.any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(invalid());
    }
    major.parse().ok().filter(|n| *n > 0).ok_or_else(invalid)
}

#[derive(Clone, Debug)]
pub struct BrowserOptions {
    pub timeout_ms: u64,
    pub mobile: bool,
    pub simulate_interaction: bool,
    pub executable: Option<PathBuf>,
    pub user_agent: Option<String>,
}
impl Default for BrowserOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 30000,
            mobile: false,
            simulate_interaction: false,
            executable: None,
            user_agent: None,
        }
    }
}
/// Optional controls shared by every configured audit entry point.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct RenderingProfile {
    timeout_ms: Option<u64>,
    ready_selector: Option<String>,
    settle_ms: Option<u64>,
    block_resources: Vec<String>,
    authorize_interactions: bool,
    interactions: Vec<Interaction>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Interaction {
    Scroll(u16),
    Mouseover(String),
}

impl RenderingProfile {
    pub(crate) fn from_config(value: &Value) -> Result<Self> {
        let Some(value) = value
            .get("crawler")
            .and_then(|crawler| crawler.get("rendering"))
        else {
            return Ok(Self::default());
        };
        let mut profile = Self::deserialize(value)?;
        if profile
            .timeout_ms
            .is_some_and(|value| !(1000..=300_000).contains(&value))
        {
            bail!("timeout_ms must be an integer between 1000 and 300000");
        }
        if profile.settle_ms.is_some_and(|value| value > 5000) {
            bail!("settle_ms must be an integer between 0 and 5000");
        }
        if profile
            .ready_selector
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.len() > 512)
        {
            bail!("ready_selector must be a nonblank CSS selector of at most 512 bytes");
        }
        if profile.block_resources.iter().any(|resource| {
            !matches!(
                resource.as_str(),
                "image" | "font" | "media" | "stylesheet" | "script" | "fetch" | "xhr"
            )
        }) {
            bail!(
                "block_resources may only contain image, font, media, stylesheet, script, fetch or xhr"
            );
        }
        if !profile.interactions.is_empty() && !profile.authorize_interactions {
            bail!("Interactions require authorize_interactions = true");
        }
        if profile.interactions.len() > 5
            || profile.interactions.iter().any(|action| match action {
                Interaction::Scroll(n) => !(1..=2000).contains(n),
                Interaction::Mouseover(s) => {
                    s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control)
                }
            })
        {
            bail!(
                "Use up to five actions with scroll (1–2000 pixels) or mouseover (CSS selector up to 256 bytes)"
            );
        }
        profile.block_resources.sort_unstable();
        profile.block_resources.dedup();
        if let Some(selector) = &mut profile.ready_selector
            && selector.trim().len() != selector.len()
        {
            *selector = selector.trim().to_owned();
        }
        Ok(profile)
    }

    fn capture_timeout(&self, request_timeout: u64) -> u64 {
        self.timeout_ms
            .unwrap_or(u64::MAX)
            .min(request_timeout.saturating_add(22_000))
    }

    pub(crate) fn evidence(&self, request_timeout: u64) -> Option<Value> {
        let timeout = self.capture_timeout(request_timeout);
        (timeout != request_timeout.saturating_add(22_000)
            || self.ready_selector.is_some()
            || self.settle_ms.is_some()
            || !self.block_resources.is_empty()
            || !self.interactions.is_empty())
        .then(|| {
            let mut evidence = json!({
                "timeoutMs": timeout,
                "navigationTimeoutMs": request_timeout.min(timeout),
                "readySelector": self.ready_selector,
                "settleMs": self.settle_ms,
                "blockedResourceTypes": self.block_resources,
                "comparableLabMetrics": false
            });
            if !self.interactions.is_empty() {
                evidence["interactions"] = json!(self.interactions);
                evidence["interactionNetwork"] = json!("blocked");
            }
            evidence
        })
    }
}

#[derive(Clone, Debug)]
pub struct BrowserResult {
    pub html: String,
    pub status_code: u16,
    pub response_time_ms: f64,
    pub cwv: Value,
    pub diagnostics: Value,
    pub assets: Vec<Value>,
    pub probes: Value,
    pub coverage: Option<Value>,
    pub mobile_html: Option<String>,
}

impl BrowserResult {
    fn usable_for_parity(&self) -> bool {
        (200..300).contains(&self.status_code)
            && !self.html.is_empty()
            && self.diagnostics["mobileCaptureState"] != "ineligible"
    }
}

#[derive(Debug)]
struct CaptureError {
    source: anyhow::Error,
    diagnostics: Value,
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.source, f)
    }
}

impl std::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.source.as_ref())
    }
}

fn describe_failure(diagnostics: &mut Value, error: &anyhow::Error) {
    let message = error.to_string();
    diagnostics["captureState"] = json!(if message.starts_with("timeout:") {
        "timeout"
    } else {
        "incomplete"
    });
    if message.starts_with("Chromium unavailable:") {
        diagnostics["browserUnavailable"] = json!(true);
    }
    diagnostics["renderError"] = json!(message);
}

fn capture_failure(error: anyhow::Error, mut diagnostics: Value, phase: &str) -> anyhow::Error {
    describe_failure(&mut diagnostics, &error);
    if diagnostics["captureState"] == "timeout" {
        diagnostics["timeoutPhase"] = json!(phase);
    }
    CaptureError {
        source: error,
        diagnostics,
    }
    .into()
}

pub(crate) fn failure_diagnostics(error: anyhow::Error) -> Value {
    match error.downcast::<CaptureError>() {
        Ok(error) => error.diagnostics,
        Err(error) => {
            let mut diagnostics = json!({});
            describe_failure(&mut diagnostics, &error);
            diagnostics
        }
    }
}
pub(crate) const MAX_CAPTURED_ASSETS: usize = 500;
pub(crate) const MAX_CAPTURED_FAILED_REQUESTS: usize = 50;
pub(crate) const MAX_BROWSER_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file()
}

fn browser_in(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    dir.is_absolute().then_some(())?;
    names
        .iter()
        .map(|name| dir.join(name))
        .find(|p| executable(p))
}

pub fn discover_executable() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("SONJOO_CHROMIUM") {
        let p = PathBuf::from(p);
        if executable(&p) {
            return Ok(p);
        }
        bail!("Check SONJOO_CHROMIUM. The configured browser is missing or not executable.")
    }
    #[cfg(windows)]
    for root in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "ProgramW6432",
    ] {
        if let Some(dir) = std::env::var_os(root)
            && let Some(browser) = browser_in(
                Path::new(&dir),
                &[
                    r"Google\Chrome\Application\chrome.exe",
                    r"Microsoft\Edge\Application\msedge.exe",
                    r"Chromium\Application\chrome.exe",
                ],
            )
        {
            return Ok(browser);
        }
    }
    #[cfg(target_os = "macos")]
    for dir in std::iter::once(PathBuf::from("/Applications"))
        .chain(std::env::home_dir().map(|home| home.join("Applications")))
    {
        if let Some(browser) = browser_in(
            &dir,
            &[
                "Google Chrome.app/Contents/MacOS/Google Chrome",
                "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
                "Chromium.app/Contents/MacOS/Chromium",
            ],
        ) {
            return Ok(browser);
        }
    }
    #[cfg(windows)]
    let names = &["chrome.exe", "msedge.exe", "chromium.exe"];
    #[cfg(not(windows))]
    let names = &[
        "chromium-headless-shell",
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "microsoft-edge",
        "microsoft-edge-stable",
        "chrome",
        "msedge",
    ];
    #[cfg(target_os = "linux")]
    for dir in ["/usr/bin", "/snap/bin"] {
        if let Some(browser) = browser_in(Path::new(dir), names) {
            return Ok(browser);
        }
    }
    if let Some(path) = std::env::var_os("PATH")
        && let Some(browser) = std::env::split_paths(&path).find_map(|dir| browser_in(&dir, names))
    {
        return Ok(browser);
    }
    bail!(
        "playwright-missing: Install Google Chrome, Microsoft Edge or Chromium for browser checks, or use --no-render."
    )
}
pub fn available() -> bool {
    discover_executable().is_ok()
}
fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("aborted: Browser render cancelled")
    }
    Ok(())
}
fn remaining_render_time(deadline: Instant) -> Result<Duration> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        bail!("timeout: Browser render exceeded its time budget")
    }
    Ok(remaining)
}
fn connect_cdp(
    endpoint: &str,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<WebSocket<TcpStream>> {
    let u = url::Url::parse(endpoint)?;
    let ip: IpAddr = u
        .host_str()
        .ok_or_else(|| anyhow!("CDP endpoint has no host"))?
        .parse()?;
    if u.scheme() != "ws" || !ip.is_loopback() {
        bail!("CDP endpoint must use a loopback WebSocket")
    }
    let port = u
        .port()
        .ok_or_else(|| anyhow!("CDP endpoint has no port"))?;
    let timeout = remaining_render_time(deadline)?.min(Duration::from_secs(2));
    let stream = TcpStream::connect_timeout(&SocketAddr::new(ip, port), timeout)?;
    stream.set_nodelay(true)?;
    // Chromium can expose DevTools before it is ready to answer the upgrade.
    // Resume the same handshake so partial responses and cancellation are preserved.
    stream.set_nonblocking(true)?;
    let mut handshake = tungstenite::client(endpoint, stream);
    while let Err(HandshakeError::Interrupted(pending)) = handshake {
        thread::sleep(remaining_render_time(deadline)?.min(Duration::from_millis(5)));
        cancelled(cancel)?;
        remaining_render_time(deadline)?;
        handshake = pending.handshake();
    }
    let (socket, _) = handshake?;
    let remaining = remaining_render_time(deadline)?;
    socket.get_ref().set_nonblocking(false)?;
    socket.get_ref().set_read_timeout(Some(remaining))?;
    socket.get_ref().set_write_timeout(Some(remaining))?;
    Ok(socket)
}
struct ProfileCleanup(PathBuf);
impl Drop for ProfileCleanup {
    fn drop(&mut self) {
        // A Chromium helper can create files while its browser is exiting.
        // Retry only the owned directory when that races directory removal.
        for _ in 0..2 {
            match fs::remove_dir_all(&self.0) {
                Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {
                    thread::sleep(Duration::from_millis(10));
                }
                _ => return,
            }
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct ProxyCleanup {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Drop for ProxyCleanup {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
struct Chrome {
    _telemetry: crate::resource::telemetry::Browser,
    child: Child,
    endpoint: Option<String>,
    profile: PathBuf,
    _profile: ProfileCleanup,
    #[cfg(target_os = "linux")]
    _scratch: tempfile::TempDir,
    _proxy: ProxyCleanup,
}

fn devtools_endpoint(profile: &Path) -> Option<String> {
    let mut active_port = String::new();
    fs::File::open(profile.join("DevToolsActivePort"))
        .ok()?
        .take(4097)
        .read_to_string(&mut active_port)
        .ok()?;
    if active_port.len() > 4096 {
        return None;
    }
    let mut lines = active_port.lines();
    let port = lines.next()?;
    let path = lines.next()?;
    (port.parse::<u16>().is_ok() && path.starts_with("/devtools/browser/"))
        .then(|| format!("ws://127.0.0.1:{port}{path}"))
}

impl Drop for Chrome {
    fn drop(&mut self) {
        const GRACE: Duration = Duration::from_millis(750);
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        let mut deadline = Instant::now() + GRACE;
        let ready = self.endpoint.is_some();
        let mut endpoint = self.endpoint.take();
        while endpoint.is_none() && Instant::now() < deadline {
            // Cancellation can arrive before Chromium starts serving DevTools.
            // Give an already launching browser its existing grace window to
            // finish startup so Browser.close can shut down its helpers.
            endpoint = devtools_endpoint(&self.profile);
            if endpoint.is_none() {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        if let Some(endpoint) = endpoint {
            let timeout =
                Duration::from_millis(250).min(deadline.saturating_duration_since(Instant::now()));
            if !timeout.is_zero()
                && let Ok(mut socket) =
                    connect_cdp(&endpoint, Instant::now() + timeout, &AtomicBool::new(false))
            {
                let _ = socket.send(Message::Text(
                    json!({"id":1,"method":"Browser.close"}).to_string().into(),
                ));
            }
            if ready {
                deadline = Instant::now() + GRACE;
            }
        }
        while Instant::now() < deadline {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Chrome {
    fn launch(
        options: &BrowserOptions,
        cancel: &AtomicBool,
        crawl_deadline: Option<Instant>,
    ) -> Result<(Self, String)> {
        cancelled(cancel)?;
        if let Some(deadline) = crawl_deadline {
            remaining_render_time(deadline)?;
        }
        let executable = options
            .executable
            .clone()
            .map(Ok)
            .unwrap_or_else(discover_executable)?;
        let temp = std::env::temp_dir();
        let profile = temp.join(format!(
            "sonjoo-browser-{}-{:016x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&profile)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&profile)?;
        let profile_cleanup = ProfileCleanup(profile.clone());
        #[cfg(target_os = "linux")]
        let scratch = chromium_scratch(&temp)?;
        let proxy = TcpListener::bind("127.0.0.1:0")?;
        let proxy_address = proxy.local_addr()?;
        proxy.set_nonblocking(true)?;
        let proxy_stop = Arc::new(AtomicBool::new(false));
        let stop = proxy_stop.clone();
        let stderr = fs::File::create(profile.join("chromium.log"))?;
        let proxy_thread = thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match proxy.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
                        let _=stream.write_all(b"HTTP/1.1 502 Browser network blocked\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(_) => break,
                }
            }
        });
        let proxy_cleanup = ProxyCleanup {
            stop: proxy_stop,
            thread: Some(proxy_thread),
        };
        cancelled(cancel)?;
        if let Some(deadline) = crawl_deadline {
            remaining_render_time(deadline)?;
        }
        let mut command = Command::new(&executable);
        command.env_remove(crate::network_profile::VARIABLE);
        #[cfg(target_os = "linux")]
        command.env("TMPDIR", scratch.path());
        let child = command
            .args([
                "--headless",
                "--disable-dev-shm-usage",
                "--disable-gpu",
                "--disable-accelerated-2d-canvas",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-sync",
                "--disable-extensions",
                "--disable-default-apps",
                "--disable-quic",
                "--no-pings",
                "--metrics-recording-only",
                "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
                "--proxy-bypass-list=<-loopback>",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
                "--remote-debugging-address=127.0.0.1",
                "--remote-debugging-port=0",
                "--log-level=3",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--proxy-server=http://{proxy_address}"))
            .args(
                if std::env::var("SONJOO_CHROMIUM_NO_SANDBOX").as_deref() == Ok("1") {
                    vec!["--no-sandbox", "--disable-setuid-sandbox"]
                } else {
                    vec![]
                },
            )
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .context("Could not launch Chromium")?;
        let mut guard = Self {
            _telemetry: crate::resource::telemetry::Browser::register(child.id()),
            child,
            endpoint: None,
            profile,
            _profile: profile_cleanup,
            #[cfg(target_os = "linux")]
            _scratch: scratch,
            _proxy: proxy_cleanup,
        };
        let start = Instant::now();
        loop {
            cancelled(cancel)?;
            let sleep = Duration::from_millis(20);
            let sleep = match crawl_deadline {
                Some(deadline) => sleep.min(remaining_render_time(deadline)?),
                None => sleep,
            };
            if let Some(endpoint) = devtools_endpoint(&guard.profile) {
                guard.endpoint = Some(endpoint.clone());
                return Ok((guard, endpoint));
            }
            if let Some(status) = guard.child.try_wait()? {
                let mut log = Vec::new();
                if let Ok(file) = fs::File::open(guard.profile.join("chromium.log")) {
                    let _ = file.take(8000).read_to_end(&mut log);
                }
                let log = String::from_utf8_lossy(&log);
                bail!(
                    "Chromium exited ({status}): {}",
                    log.chars().take(2000).collect::<String>()
                )
            }
            if start.elapsed() > Duration::from_secs(10) {
                bail!("Chromium did not expose its debugging endpoint within 10 seconds")
            }
            thread::sleep(sleep);
        }
    }
}

#[cfg(target_os = "linux")]
fn chromium_scratch(parent: &Path) -> Result<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;

    let mut builder = tempfile::Builder::new();
    builder.permissions(fs::Permissions::from_mode(0o700));
    // Chromium appends its own directory and SingletonSocket. Keep that path
    // below the Linux Unix-domain socket limit, even with a long profile path.
    if parent.as_os_str().as_encoded_bytes().len() > 48
        && let Ok(directory) = builder.tempdir_in("/tmp")
    {
        return Ok(directory);
    }
    builder
        .tempdir_in(parent)
        .context("Could not create Chromium scratch directory")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CdpCommand<'a, P> {
    id: u64,
    method: &'a str,
    params: P,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<&'a str>,
}

#[derive(Serialize)]
struct FulfilledHeader<'a> {
    name: &'a str,
    value: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FulfilledResponse<'a> {
    request_id: &'a str,
    response_code: u16,
    response_headers: Vec<FulfilledHeader<'a>>,
    body: EncodedBody<'a>,
}

struct EncodedBody<'a>(&'a [u8]);

impl Serialize for EncodedBody<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&Base64Display::new(self.0, &STANDARD))
    }
}

const MAX_BROWSER_POST_BYTES: usize = 1024 * 1024;

enum PostBody {
    Absent,
    Captured(Vec<u8>),
    TooLarge,
}

impl PostBody {
    fn from_text(text: &str) -> Self {
        if text.len() <= MAX_BROWSER_POST_BYTES {
            Self::Captured(text.as_bytes().to_vec())
        } else {
            Self::TooLarge
        }
    }

    fn from_entries(entries: &[Value]) -> Result<Self> {
        let chunks = || entries.iter().filter_map(|part| part["bytes"].as_str());
        let capacity = chunks()
            .map(|part| base64::decoded_len_estimate(part.len()))
            .fold(0, usize::saturating_add)
            .min(MAX_BROWSER_POST_BYTES);
        let mut data = Vec::with_capacity(capacity);
        let mut buffer = [0; 8192];
        let mut too_large = false;
        for chunk in chunks() {
            let mut reader = DecoderReader::new(chunk.as_bytes(), &STANDARD);
            loop {
                let read = reader.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                let space = MAX_BROWSER_POST_BYTES - data.len();
                data.extend_from_slice(&buffer[..read.min(space)]);
                // Continue validating base64 even if a body is too large.
                too_large |= read > space;
            }
        }
        Ok(if too_large {
            Self::TooLarge
        } else {
            Self::Captured(data)
        })
    }
}

/// One capture includes desktop and mobile. Keep the decoded-message
/// allowance until the last consumer drops the page or spools its evidence.
/// Admission failure is sticky, even when an optional probe handles errors.
pub(crate) struct CaptureMemory {
    budget: crate::resource::MemoryBudget,
    retained: Option<crate::resource::Reservation>,
    scratch: Option<crate::resource::Reservation>,
    failure: Option<String>,
    _worker: Option<crate::resource::Reservation>,
}

impl CaptureMemory {
    pub(crate) fn new(budget: crate::resource::MemoryBudget) -> Self {
        Self {
            budget,
            retained: None,
            scratch: None,
            failure: None,
            _worker: None,
        }
    }

    // Public rendering, browser probes and local printing have no crawl worker.
    fn standalone() -> Result<Self> {
        let budget = crate::resource::MemoryBudget::new(true, crate::resource::AUTOMATIC)?;
        budget.refresh();
        let worker = budget.reserve().ok_or_else(|| budget.exhausted())?;
        Ok(Self {
            _worker: Some(worker),
            ..Self::new(budget)
        })
    }

    pub(crate) fn check(&self) -> Result<()> {
        if let Some(error) = &self.failure {
            bail!("{error}");
        }
        Ok(())
    }

    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.check()?;
        let phase = "browser evidence";
        let result = if let Some(lease) = &mut self.retained {
            lease.grow(phase, bytes)
        } else {
            self.budget
                .acquire(phase, bytes)
                .map(|lease| self.retained = Some(lease))
        };
        result.inspect_err(|error| self.failure = Some(error.to_string()))
    }

    fn decode(&mut self, text: &str, transient: Option<u64>) -> Result<Value> {
        self.check()?;
        let data = text.as_bytes();
        let cost = crate::resource::JsonCost::estimate(data)
            .inspect_err(|error| self.failure = Some(error.to_string()))?;
        // A PDF chunk or source text is consumed before requesting the next.
        // Interleaved notifications and nested replies still need their own charge.
        if let Some(id) = transient {
            let result = if let Some(scratch) = &mut self.scratch {
                scratch.cover_json(data)
            } else {
                self.budget
                    .acquire("browser scratch", cost)
                    .map(|lease| self.scratch = Some(lease))
            };
            result.inspect_err(|error| self.failure = Some(error.to_string()))?;
            let value: Value = serde_json::from_str(text)?;
            if value["id"].as_u64() != Some(id) {
                self.charge(cost)?;
            }
            return Ok(value);
        }
        self.charge(cost)?;
        Ok(serde_json::from_str(text)?)
    }
}

const FRAME_BYTES: usize = 64 * 1024;
struct FrameResponse {
    loader: String,
    url: String,
    sample: String,
    limited: bool,
    committed: bool,
}

fn frame_sample(html: &str) -> (String, bool) {
    let document = scraper::Html::parse_document(html);
    let mut sample = String::new();
    let mut chars = 0;
    let complete = crate::context::Context::visit_primary_text(&document, |part| {
        for ch in part.unwrap_or(" ").chars() {
            if chars == 160 {
                return false;
            }
            sample.push(ch);
            chars += 1;
        }
        true
    });
    (
        sample.split_whitespace().collect::<Vec<_>>().join(" "),
        !complete,
    )
}

struct Cdp<'a> {
    frames: HashMap<String, FrameResponse>,
    memory: &'a mut CaptureMemory,
    socket: WebSocket<TcpStream>,
    next_id: u64,
    responses: HashMap<u64, Value>,
    waiting: HashSet<u64>,
    transient: Option<u64>,
    session: String,
    fetcher: Option<&'a Fetcher>,
    cancel: Arc<AtomicBool>,
    deadline: Instant,
    read_timeout: Duration,
    write_timeout: Duration,
    requests: HashMap<String, Value>,
    network_assets: HashMap<String, Vec<usize>>,
    assets: Vec<Value>,
    diagnostics: Value,
    styles: HashMap<String, String>,
    loaded: bool,
    last_network: Instant,
    page_script: bool,
    status: u16,
    empty_document: bool,
    interacting: bool,
    main_frame: Option<String>,
    user_agent: String,
    private_origin: Option<url::Url>,
    mobile_viewport: bool,
    private_content: bool,
    blocked_resource_types: &'a [String],
    blocked_requests: HashSet<(String, String)>,
}
impl<'a> Cdp<'a> {
    fn new(
        endpoint: &str,
        memory: &'a mut CaptureMemory,
        fetcher: &'a Fetcher,
        cancel: Arc<AtomicBool>,
        timeout_ms: u64,
    ) -> Result<Self> {
        Self::connect(endpoint, memory, Some(fetcher), cancel, timeout_ms)
    }
    fn connect(
        endpoint: &str,
        memory: &'a mut CaptureMemory,
        fetcher: Option<&'a Fetcher>,
        cancel: Arc<AtomicBool>,
        timeout_ms: u64,
    ) -> Result<Self> {
        Self::connect_until(
            endpoint,
            memory,
            fetcher,
            cancel,
            Instant::now() + Duration::from_millis(timeout_ms),
        )
    }
    fn connect_until(
        endpoint: &str,
        memory: &'a mut CaptureMemory,
        fetcher: Option<&'a Fetcher>,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<Self> {
        cancelled(&cancel)?;
        let connection_deadline = deadline.min(Instant::now() + Duration::from_secs(10));
        let socket = connect_cdp(endpoint, connection_deadline, &cancel)
            .map_err(|error| remaining_render_time(deadline).err().unwrap_or(error))?;
        remaining_render_time(deadline)?;
        let read_timeout = Duration::from_millis(50);
        let write_timeout = Duration::from_secs(2);
        socket.get_ref().set_read_timeout(Some(read_timeout))?;
        socket.get_ref().set_write_timeout(Some(write_timeout))?;
        Ok(Self {
            memory,
            socket,
            next_id: 1,
            responses: HashMap::new(),
            waiting: HashSet::new(),
            transient: None,
            session: String::new(),
            fetcher,
            cancel,
            deadline,
            read_timeout,
            write_timeout,
            requests: HashMap::new(),
            network_assets: HashMap::new(),
            assets: vec![],
            diagnostics: json!({"pageErrors":[],"consoleMessages":[],"failedRequests":[]}),
            styles: HashMap::new(),
            loaded: false,
            last_network: Instant::now(),
            page_script: false,
            status: 0,
            empty_document: false,
            interacting: false,
            main_frame: None,
            frames: HashMap::new(),
            user_agent: DEFAULT_UA.into(),
            private_origin: None,
            mobile_viewport: false,
            private_content: false,
            blocked_resource_types: &[],
            blocked_requests: HashSet::new(),
        })
    }
    fn check(&self) -> Result<()> {
        self.memory.check()?;
        cancelled(&self.cancel)?;
        remaining_render_time(self.deadline).map(|_| ())
    }
    fn send_message(&mut self, message: Message) -> Result<()> {
        let timeout = remaining_render_time(self.deadline)?.min(Duration::from_secs(2));
        if timeout != self.write_timeout {
            self.socket.get_ref().set_write_timeout(Some(timeout))?;
            self.write_timeout = timeout;
        }
        self.socket.send(message).map_err(|error| {
            remaining_render_time(self.deadline)
                .err()
                .unwrap_or_else(|| error.into())
        })
    }
    fn send(&mut self, method: &str, params: impl Serialize, session: Option<&str>) -> Result<u64> {
        self.check()?;
        let id = self.next_id;
        self.next_id = id.checked_add(1).context("CDP command ID overflow")?;
        let command = CdpCommand {
            id,
            method,
            params,
            session_id: session.filter(|session| !session.is_empty()),
        };
        let message = serde_json::to_string(&command)?;
        self.send_message(Message::Text(message.into()))?;
        Ok(id)
    }
    fn notify(&mut self, method: &str, params: Value, session: &str) -> Result<()> {
        self.send(method, params, Some(session))?;
        Ok(())
    }
    fn call(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<Value> {
        let id = self.send(method, params, session)?;
        self.waiting.insert(id);
        if matches!(
            method,
            "IO.read" | "Debugger.getScriptSource" | "CSS.getStyleSheetText"
        ) {
            self.transient = Some(id);
        }
        let result = (|| loop {
            self.check()?;
            if let Some(mut response) = self.responses.remove(&id) {
                if let Some(error) = response.get("error") {
                    bail!("CDP {method}: {error}")
                }
                return Ok(response.get_mut("result").map_or(Value::Null, Value::take));
            }
            self.pump()?;
        })();
        if self.transient == Some(id) {
            self.transient = None;
        }
        self.waiting.remove(&id);
        result
    }
    fn page(&mut self, method: &str, params: Value) -> Result<Value> {
        let s = self.session.clone();
        self.call(method, params, Some(&s))
    }
    fn attach_page(&mut self, context: &str) -> Result<()> {
        let target = self.call(
            "Target.createTarget",
            json!({"url":"about:blank","browserContextId":context,"background":false}),
            None,
        )?;
        let target = target["targetId"]
            .as_str()
            .ok_or_else(|| anyhow!("Chromium returned no page target"))?;
        let attached = self.call(
            "Target.attachToTarget",
            json!({"targetId":target,"flatten":true}),
            None,
        )?;
        self.session = attached["sessionId"]
            .as_str()
            .ok_or_else(|| anyhow!("Chromium returned no target session"))?
            .to_string();
        Ok(())
    }
    // A URL or a sibling index alone cannot distinguish reloads or repeated embeds.
    // Ask the committed frame itself for its current DOM path in an isolated world.
    fn compare_frames(&mut self, rows: &mut [Value]) -> Result<()> {
        let ids: Vec<_> = self
            .frames
            .iter()
            .filter(|(_, r)| {
                r.committed
                    && rows
                        .iter()
                        .any(|row| row["state"] == "readable" && row["sourceUrl"] == r.url)
            })
            .map(|(id, r)| (id.clone(), r.loader.clone()))
            .collect();
        for (id, loader) in ids {
            let Ok(world) = self.page("Page.createIsolatedWorld", json!({"frameId":id})) else {
                self.check()?;
                continue;
            };
            let Some(context_id) = world["executionContextId"].as_u64() else {
                continue;
            };
            let Ok(result) = self.page("Runtime.evaluate",json!({"contextId":context_id,"returnByValue":true,
                "expression":r#"(() => {
                    let child = window;
                    const path = [];
                    while (child !== top && path.length < 10) {
                        const element = child.frameElement;
                        if (!element) return null;
                        path.unshift(Array.prototype.indexOf.call(element.ownerDocument.querySelectorAll('iframe,frame'),element));
                        child = child.parent;
                    }
                    if (child !== top || !document.body) return null;
                    const html = document.documentElement.outerHTML;
                    return html.length <= 65536 ? {path, url:location.href, html} : null;
                })()"#})) else { self.check()?; continue };
            let observed = &result["result"]["value"];
            let Some(frame) = self
                .frames
                .get(&id)
                .filter(|r| r.committed && r.loader == loader && observed["url"] == r.url)
            else {
                continue;
            };
            let Some(row) = rows.iter_mut().find(|row| {
                row["state"] == "readable"
                    && row["sourceUrl"] == frame.url
                    && row["framePath"] == observed["path"]
            }) else {
                continue;
            };
            let Some(html) = observed["html"].as_str().filter(|s| s.len() <= FRAME_BYTES) else {
                continue;
            };
            let _lease = self.memory.budget.acquire(
                "rendered frame",
                crate::resource::html_cost(html, &frame.url)?,
            )?;
            let (sample, limited) = frame_sample(html);
            // The DOM excerpt was recorded earlier. Only the two samples taken
            // with the same extractor and verified navigation are comparable.
            row["comparison"] = json!({
                "provenance":"response-and-rendered",
                "responseTextSample":frame.sample, "responseSampleLimited":frame.limited,
                "renderedTextSample":sample, "renderedSampleLimited":limited,
                "samplesEqual":sample == frame.sample
            });
        }
        Ok(())
    }
    fn eval(&mut self, expression: &str, await_promise: bool) -> Result<Value> {
        let mut r = self.page(
            "Runtime.evaluate",
            json!({"expression":expression,"awaitPromise":await_promise,"returnByValue":true,"userGesture":true,"timeout":15000}),
        )?;
        if let Some(e) = r.get("exceptionDetails") {
            bail!("Browser evaluation failed: {e}")
        }
        Ok(r.get_mut("result")
            .and_then(|result| result.get_mut("value"))
            .map_or(Value::Null, Value::take))
    }
    fn pump(&mut self) -> Result<()> {
        self.pump_for(Duration::from_millis(50))
    }
    fn pump_for(&mut self, limit: Duration) -> Result<()> {
        self.memory.check()?;
        cancelled(&self.cancel)?;
        let timeout = remaining_render_time(self.deadline)?
            .min(limit)
            .min(Duration::from_millis(50));
        if timeout != self.read_timeout {
            self.socket.get_ref().set_read_timeout(Some(timeout))?;
            self.read_timeout = timeout;
        }
        match self.socket.read() {
            Ok(Message::Text(text)) => {
                let m = self.memory.decode(&text, self.transient)?;
                if let Some(id) = m["id"].as_u64() {
                    if self.waiting.contains(&id) {
                        self.responses.insert(id, m);
                    }
                    return Ok(());
                }
                self.event(m)
            }
            Ok(Message::Ping(data)) => {
                self.send_message(Message::Pong(data))?;
                Ok(())
            }
            Ok(Message::Close(_)) => bail!("Chromium closed the debugging connection"),
            Ok(_) => Ok(()),
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                Ok(())
            }
            Err(e) => Err(e.into()),
        }
    }
    fn wait(&mut self, millis: u64) -> Result<()> {
        let until = Instant::now() + Duration::from_millis(millis);
        while let Some(remaining) = until
            .checked_duration_since(Instant::now())
            .filter(|t| !t.is_zero())
        {
            self.pump_for(remaining)?;
        }
        Ok(())
    }
    fn settle(&mut self, modified: bool) -> Result<()> {
        let start = Instant::now();
        let until = start + Duration::from_secs(1);
        // Only desktop's default profile tracks executed scripts via the debugger.
        let mut early = !modified && !self.mobile_viewport && !self.page_script;
        loop {
            let quiet = Duration::from_millis(if early { 200 } else { 500 });
            let ready = if modified {
                self.last_network
            } else {
                self.last_network.max(start)
            } + quiet;
            let remaining = ready.min(until).saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                self.pump_for(remaining)?;
                continue;
            }
            if modified || Instant::now() >= until {
                return Ok(());
            }
            let state = self
                .eval("globalThis.seoAuditReadings?.().readiness?.()", false)
                .or_else(|_| {
                    self.check()?;
                    Ok::<_, anyhow::Error>(Value::Null)
                })?;
            if early && (self.page_script || state != "static") {
                early = false;
                continue;
            }
            if self.last_network.elapsed() < quiet {
                continue;
            }
            if state != "changing" && !self.requests.keys().any(|id| id.starts_with("network:")) {
                return Ok(());
            }
            self.wait(150.min(until.saturating_duration_since(Instant::now()).as_millis() as u64))?;
        }
    }

    fn event(&mut self, event: Value) -> Result<()> {
        let method = event["method"].as_str().unwrap_or("");
        let p = &event["params"];
        let session = event["sessionId"].as_str().unwrap_or("").to_string();
        match method {
            "Fetch.requestPaused" => self.fulfill(p, &session)?,
            // The browser-level event is the page we explicitly attach and
            // configure before navigating. Auto-attached children still need
            // interception before they can resume.
            "Target.attachedToTarget" if self.fetcher.is_some() && !session.is_empty() => {
                let child = p["sessionId"].as_str().unwrap_or("").to_string();
                self.notify(
                    "Fetch.enable",
                    json!({"patterns":[{"urlPattern":"*","requestStage":"Request"}]}),
                    &child,
                )?;
                self.notify("Network.enable", json!({}), &child)?;
                self.notify(
                    "Network.setBlockedURLs",
                    json!({"urls":["ws://*","wss://*"]}),
                    &child,
                )?;
                self.notify(
                    "Target.setAutoAttach",
                    json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true}),
                    &child,
                )?;
                self.notify("Runtime.runIfWaitingForDebugger", json!({}), &child)?;
            }
            "Page.frameNavigated" if session == self.session => {
                let frame = &p["frame"];
                if let Some(record) = frame["id"].as_str().and_then(|id| self.frames.get_mut(id)) {
                    record.committed =
                        frame["loaderId"] == record.loader && frame["url"] == record.url;
                }
            }
            "Page.frameDetached" if session == self.session => {
                if let Some(id) = p["frameId"].as_str() {
                    self.frames.remove(id);
                }
            }
            "Page.loadEventFired" if session == self.session => self.loaded = true,
            // A bootstrap script may remove itself after scheduling a timer.
            "Debugger.scriptParsed" if p["url"].as_str().is_some_and(|url| !url.is_empty()) => {
                self.page_script = true;
            }
            "Runtime.exceptionThrown" => {
                let e = &p["exceptionDetails"];
                let text = e["exception"]["description"]
                    .as_str()
                    .or_else(|| e["text"].as_str())
                    .unwrap_or("JavaScript error");
                let text = text.lines().next().unwrap_or(text);
                let text = text
                    .split_once(": ")
                    .filter(|(name, _)| name.ends_with("Error"))
                    .map(|(_, text)| text)
                    .unwrap_or(text);
                let list = self.diagnostics["pageErrors"].as_array_mut().unwrap();
                if list.len() < 25 {
                    list.push(json!(text.chars().take(2000).collect::<String>()));
                }
            }
            "Runtime.consoleAPICalled" => {
                let kind = p["type"].as_str().unwrap_or("");
                if matches!(kind, "error" | "warning" | "warn") {
                    let list = self.diagnostics["consoleMessages"].as_array_mut().unwrap();
                    if list.len() < 50 {
                        let text = p["args"]
                            .as_array()
                            .map(|a| a.iter().map(console_preview).collect::<Vec<_>>().join(" "))
                            .unwrap_or_default();
                        let mut v = json!({"level":if kind=="error"{"error"}else{"warning"},"text":text.chars().take(500).collect::<String>()});
                        if let Some(frame) = p["stackTrace"]["callFrames"]
                            .as_array()
                            .and_then(|a| a.first())
                        {
                            if let Some(url) = frame["url"].as_str().filter(|s| !s.is_empty()) {
                                v["sourceUrl"] = json!(url)
                            }
                            if let Some(line) = frame["lineNumber"].as_u64() {
                                v["line"] = json!(line)
                            }
                        }
                        list.push(v);
                    }
                }
            }
            "Network.requestWillBeSent" => {
                if let Some(id) = p["requestId"].as_str() {
                    let r = &p["request"];
                    let resource_type = p["type"].as_str().unwrap_or("Other").to_ascii_lowercase();
                    if let Some(indices) = self.network_assets.get(id) {
                        for i in indices {
                            if resource_type != "other" {
                                self.assets[*i]["resourceType"] = json!(resource_type)
                            }
                        }
                    }
                    for f in self.diagnostics["failedRequests"].as_array_mut().unwrap() {
                        if f["url"] == r["url"] {
                            f["resourceType"] = json!(resource_type)
                        }
                    }
                    self.requests.insert(
                        format!("network:{id}"),
                        json!({"url":r["url"],"method":r["method"],"type":resource_type,"loader":p["loaderId"]}),
                    );
                }
            }
            "Network.loadingFailed" => {
                if let Some(id) = p["requestId"].as_str() {
                    self.network_assets.remove(id);
                    let request = self.requests.remove(&format!("network:{id}"));
                    if !self.blocked_requests.is_empty()
                        && self.blocked_requests.remove(&(session, id.to_owned()))
                    {
                        return Ok(());
                    }
                    if let Some(r) = request
                        && let Some(url) = r["url"].as_str()
                    {
                        self.failed(
                            url,
                            r["type"].as_str().unwrap_or("other"),
                            r["method"].as_str().unwrap_or("GET"),
                            p["errorText"].as_str().unwrap_or("Request failed"),
                            None,
                        )
                    }
                }
            }
            "Network.loadingFinished" => {
                if let Some(id) = p["requestId"].as_str() {
                    self.requests.remove(&format!("network:{id}"));
                    self.network_assets.remove(id);
                    self.blocked_requests.remove(&(session, id.to_owned()));
                }
            }
            "Log.entryAdded" => {
                let e = &p["entry"];
                let level = e["level"].as_str().unwrap_or("");
                if matches!(level, "error" | "warning") {
                    let text = e["text"].as_str().unwrap_or("");
                    let mut m =
                        json!({"level":level,"text":text.chars().take(500).collect::<String>()});
                    if let Some(u) = e["url"].as_str().filter(|s| !s.is_empty()) {
                        m["sourceUrl"] = json!(u)
                    }
                    m["line"] = json!(e["lineNumber"].as_u64().unwrap_or(0));
                    let list = self.diagnostics["consoleMessages"].as_array_mut().unwrap();
                    if list.len() < 50 && !list.contains(&m) {
                        list.push(m)
                    }
                }
            }
            "CSS.styleSheetAdded" => {
                let h = &p["header"];
                if let (Some(id), Some(url)) = (h["styleSheetId"].as_str(), h["sourceURL"].as_str())
                {
                    self.styles.insert(id.into(), url.into());
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn failed(
        &mut self,
        url: &str,
        resource_type: &str,
        method: &str,
        failure: &str,
        status: Option<u16>,
    ) {
        let list = self.diagnostics["failedRequests"].as_array_mut().unwrap();
        let mut v =
            json!({"url":url,"resourceType":resource_type,"method":method,"failure":failure});
        if let Some(s) = status {
            v["statusCode"] = json!(s)
        }
        if let Some(existing) = list.iter_mut().find(|r| r["url"] == url) {
            if status.is_some() {
                *existing = v
            }
        } else if list.len() < MAX_CAPTURED_FAILED_REQUESTS {
            list.push(v)
        }
    }
    fn fulfill(&mut self, p: &Value, session: &str) -> Result<()> {
        self.last_network = Instant::now();
        let id = p["requestId"]
            .as_str()
            .ok_or_else(|| anyhow!("Paused request has no ID"))?;
        let Some(fetcher) = self.fetcher else {
            return self.notify(
                "Fetch.failRequest",
                json!({"requestId":id,"errorReason":"BlockedByClient"}),
                session,
            );
        };
        let request = &p["request"];
        let url = request["url"].as_str().unwrap_or("");
        let method = request["method"].as_str().unwrap_or("GET");
        let mut resource_type = p["networkId"]
            .as_str()
            .and_then(|id| self.requests.get(&format!("network:{id}")))
            .and_then(|r| r["type"].as_str())
            .unwrap_or_else(|| p["resourceType"].as_str().unwrap_or("Other"))
            .to_ascii_lowercase();
        if ["data:", "blob:", "about:"]
            .iter()
            .any(|scheme| url.starts_with(scheme))
        {
            self.notify("Fetch.continueRequest", json!({"requestId":id}), session)?;
            return Ok(());
        }
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            self.notify(
                "Fetch.failRequest",
                json!({"requestId":id,"errorReason":"BlockedByClient"}),
                session,
            )?;
            return Ok(());
        }
        let frame = p["frameId"].as_str().unwrap_or("");
        // Document navigations share the crawl gate. Asset requests still use the render transport.
        let main_document = (resource_type == "document" || p["resourceType"] == "Document")
            && session == self.session
            && self.main_frame.as_deref().is_none_or(|id| id == frame);
        if main_document && !fetcher.crawl_navigation_allowed(url) {
            self.notify(
                "Fetch.failRequest",
                json!({"requestId":id,"errorReason":"BlockedByClient"}),
                session,
            )?;
            bail!("Browser navigation blocked by crawl policy");
        }
        let blocked_type = p["resourceType"]
            .as_str()
            .filter(|kind| *kind != "Other")
            .unwrap_or(&resource_type);
        if self.interacting
            || !main_document
                && self
                    .blocked_resource_types
                    .iter()
                    .any(|blocked| blocked.eq_ignore_ascii_case(blocked_type))
        {
            let count = self.diagnostics["blockedRequestCount"]
                .as_u64()
                .unwrap_or(0);
            self.diagnostics["blockedRequestCount"] = json!(count + 1);
            let rows = self.diagnostics["blockedRequests"].as_array_mut().unwrap();
            if rows.len() < MAX_CAPTURED_FAILED_REQUESTS {
                rows.push(json!({"url":url.chars().take(2048).collect::<String>(),"resourceType":blocked_type.to_ascii_lowercase(),"method":method,"reason":"rendering-profile"}));
            }
            self.notify(
                "Fetch.failRequest",
                json!({"requestId":id,"errorReason":"BlockedByClient"}),
                session,
            )?;
            if let Some(id) = p["networkId"].as_str() {
                if self.blocked_requests.len() >= MAX_CAPTURED_ASSETS {
                    bail!("Chromium exceeded the pending profile-block tracking limit");
                }
                self.blocked_requests
                    .insert((session.to_owned(), id.to_owned()));
            }
            return Ok(());
        }
        let mut body = if let Some(body) = request["postData"].as_str() {
            PostBody::from_text(body)
        } else if let Some(parts) = request["postDataEntries"].as_array() {
            PostBody::from_entries(parts)?
        } else {
            PostBody::Absent
        };
        if request["hasPostData"] == true
            && matches!(body, PostBody::Absent)
            && let Some(network_id) = p["networkId"].as_str()
            && let Ok(mut data) = self.call(
                "Network.getRequestPostData",
                json!({"requestId":network_id}),
                Some(session),
            )
            && let Some(Value::String(text)) = data.get_mut("postData").map(Value::take)
        {
            body = if text.len() <= MAX_BROWSER_POST_BYTES {
                PostBody::Captured(text.into_bytes())
            } else {
                PostBody::TooLarge
            };
        }
        let body = match body {
            PostBody::Captured(bytes) => Some(bytes),
            PostBody::Absent if request["hasPostData"] != true => None,
            blocked => {
                let reason = if matches!(blocked, PostBody::TooLarge) {
                    "Browser request body exceeds 1 MiB limit"
                } else {
                    "Browser request body is unavailable"
                };
                self.failed(url, &resource_type, method, reason, None);
                self.notify(
                    "Fetch.failRequest",
                    json!({"requestId":id,"errorReason":"BlockedByClient"}),
                    session,
                )?;
                return Ok(());
            }
        };
        let mut headers = vec![("user-agent".to_string(), self.user_agent.clone())];
        if let Some(h) = request["headers"].as_object() {
            for (k, v) in h {
                if ![
                    "host",
                    "content-length",
                    "accept-encoding",
                    "connection",
                    "proxy-connection",
                    "user-agent",
                ]
                .contains(&k.to_ascii_lowercase().as_str())
                    && let Some(v) = v.as_str()
                {
                    headers.push((k.clone(), v.into()));
                }
            }
        }
        let opts = RequestOptions {
            method: method.to_string(),
            headers,
            body,
            follow_redirects: false,
            read_body: method != "HEAD",
            max_bytes: MAX_BROWSER_RESPONSE_BYTES,
            timeout_ms: Some(
                self.deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(fetcher.timeout_ms as u128) as u64,
            ),
            retry_rate_limits: false,
            private_origin: self.private_origin.clone(),
            scheduled: true,
            memoize: false,
            abandon_deadline: Some(self.deadline),
            ..RequestOptions::default()
        };
        let sensitive = fetcher.capture.is_some()
            && (method != "GET"
                || opts.body.is_some()
                || opts.headers.iter().any(|(name, _)| {
                    matches!(
                        name.to_ascii_lowercase().as_str(),
                        "cookie" | "authorization" | "proxy-authorization"
                    )
                }));
        let response = fetcher.request(url, opts);
        if let Some(set) = &fetcher.capture {
            self.private_content |= sensitive
                || response
                    .as_ref()
                    .is_ok_and(|page| crate::captures::private_response(&page.headers));
            if set.warc {
                if !sensitive
                    && let Ok(page) = &response
                    && let Some(document) = &self.private_origin
                {
                    fetcher.archive_response(
                        page,
                        if self.mobile_viewport {
                            "warc-mobile"
                        } else {
                            "warc-desktop"
                        },
                        document,
                    );
                } else {
                    set.omit();
                }
            }
        }
        match response {
            Ok(response) => {
                let status = response.status;
                if resource_type == "other"
                    && response
                        .header("content-type")
                        .is_some_and(|s| s.contains("javascript"))
                {
                    resource_type = "script".into()
                }
                // Keep only a sample from the intercepted HTML. Never fetch a frame again.
                if !main_document
                    && session == self.session
                    && resource_type == "document"
                    && !frame.is_empty()
                {
                    self.frames.remove(frame);
                    if self.frames.len() < 10
                        && status == 200
                        && url.len() <= 512
                        && response.bytes.len() <= FRAME_BYTES
                        && response.header("content-type").is_some_and(|v| {
                            v.split(';')
                                .next()
                                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/html"))
                        })
                        && let Some(loader) = p["networkId"]
                            .as_str()
                            .and_then(|id| self.requests.get(&format!("network:{id}")))
                            .and_then(|r| r["loader"].as_str())
                            .filter(|id| !id.is_empty())
                    {
                        let _lease = self
                            .memory
                            .budget
                            .acquire("frame response", response.parser_cost()?)?;
                        let (sample, limited) = frame_sample(&response.html);
                        self.frames.insert(
                            frame.into(),
                            FrameResponse {
                                loader: loader.into(),
                                url: url.into(),
                                sample,
                                limited,
                                committed: false,
                            },
                        );
                    }
                }
                // CDP uses the original bytes. Release the transport's text
                // representation before building the fulfillment message.
                drop(response.html);
                let mut response_headers = Vec::new();
                for (name, value) in &response.headers {
                    if [
                        "content-encoding",
                        "content-length",
                        "transfer-encoding",
                        "connection",
                        "proxy-connection",
                    ]
                    .contains(&name.as_str())
                    {
                        continue;
                    }
                    // The transport stores independent header fields on separate lines.
                    for value in value.split('\n') {
                        response_headers.push(FulfilledHeader { name, value });
                    }
                }
                self.send(
                    "Fetch.fulfillRequest",
                    FulfilledResponse {
                        request_id: id,
                        response_code: status,
                        response_headers,
                        body: EncodedBody(&response.bytes),
                    },
                    Some(session),
                )?;
                if main_document {
                    self.main_frame.get_or_insert_with(|| frame.to_string());
                    self.status = status;
                    self.empty_document = response.bytes.trim_ascii().is_empty();
                }
                // Redirect history can repeat earlier URLs many times. Charge the
                // additional copies before cloning any chain into asset evidence.
                let mut chain = Vec::new();
                if let Some(prev) = p["redirectedRequestId"]
                    .as_str()
                    .and_then(|id| self.requests.get(id))
                {
                    let history = prev["chain"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    let bytes = history.iter().chain([prev]).fold(0usize, |total, hop| {
                        total.saturating_add(1024).saturating_add(
                            (hop["url"].as_str().unwrap_or("").len()
                                + hop["location"].as_str().unwrap_or("").len())
                            .saturating_mul(6),
                        )
                    });
                    self.memory.charge(bytes)?;
                    chain.extend_from_slice(history);
                    chain.push(json!({"url":prev["url"],"statusCode":prev["status"],"location":prev["location"]}));
                }
                if main_document {
                    self.diagnostics["documentBodyBytes"] = json!(response.bytes.len());
                } else if resource_type == "document" {
                    let bytes = self.diagnostics["frameBodyBytes"]
                        .as_u64()
                        .unwrap_or_default();
                    self.diagnostics["frameBodyBytes"] =
                        json!(bytes.saturating_add(response.bytes.len() as u64));
                    if matches!(status, 206 | 304) {
                        self.diagnostics["partialFrameBody"] = json!(true);
                    }
                }
                if resource_type != "document" && self.assets.len() < MAX_CAPTURED_ASSETS {
                    let kept = response
                        .headers
                        .iter()
                        .filter(|(k, _)| {
                            [
                                "cache-control",
                                "content-encoding",
                                "content-length",
                                "content-type",
                                "expires",
                                "age",
                                "etag",
                            ]
                            .contains(&k.as_str())
                        })
                        .collect::<HashMap<_, _>>();
                    self.memory
                        .charge(kept.iter().fold(0usize, |total, (name, value)| {
                            total
                                .saturating_add(192)
                                .saturating_add(name.len())
                                .saturating_add(value.len())
                        }))?;
                    let (asset_chain, looped) = asset_redirect_chain(url, chain.clone());
                    if let Some(network_id) = p["networkId"].as_str() {
                        self.network_assets
                            .entry(network_id.to_string())
                            .or_default()
                            .push(self.assets.len());
                    }
                    self.assets.push(json!({"url":url,"bodyBytes":response.bytes.len(),"resourceType":resource_type,"statusCode":status,"headers":kept,"redirectChain":asset_chain,"redirectLoop":looped}));
                }
                let mut record = json!({"url":url,"status":status});
                if let Some(location) = response.headers.get("location") {
                    self.memory.charge(location.len())?;
                    record["location"] = json!(location);
                }
                record["chain"] = Value::Array(chain);
                self.requests.insert(id.into(), record);
                if status >= 400 && resource_type != "document" {
                    self.failed(
                        url,
                        &resource_type,
                        method,
                        &format!("HTTP {status}"),
                        Some(status),
                    );
                }
            }
            Err(error) => {
                self.failed(url, &resource_type, method, &error.to_string(), None);
                self.notify(
                    "Fetch.failRequest",
                    json!({"requestId":id,"errorReason":"BlockedByClient"}),
                    session,
                )?;
                if main_document {
                    bail!("Browser navigation failed: {error}")
                }
            }
        }
        self.last_network = Instant::now();
        Ok(())
    }
}
pub(crate) struct RenderContext<'a> {
    pub profile: &'a RenderingProfile,
    pub crawl_deadline: Option<Instant>,
    pub memory: &'a mut CaptureMemory,
    pub activity: &'a mut dyn FnMut(&str),
    pub on_settle: &'a dyn Fn(),
    pub mobile_slots: Option<&'a crate::crawl_store::MobileSlots>,
}

/// A shared browser with independent disposable contexts and CDP connections.
pub struct BrowserSession {
    _chrome: Chrome,
    endpoint: String,
}
impl BrowserSession {
    pub fn new(options: &BrowserOptions, cancel: Arc<AtomicBool>) -> Result<Self> {
        Self::new_until(options, cancel, None)
    }
    pub(crate) fn new_until(
        options: &BrowserOptions,
        cancel: Arc<AtomicBool>,
        deadline: Option<Instant>,
    ) -> Result<Self> {
        let (chrome, endpoint) = Chrome::launch(options, &cancel, deadline)?;
        Ok(Self {
            _chrome: chrome,
            endpoint,
        })
    }
    pub fn render(
        &self,
        url: &str,
        fetcher: &Fetcher,
        options: &BrowserOptions,
        cancel: Arc<AtomicBool>,
    ) -> Result<BrowserResult> {
        self.render_with_profile(
            url,
            fetcher,
            options,
            cancel,
            RenderContext {
                profile: &RenderingProfile::default(),
                crawl_deadline: None,
                memory: &mut CaptureMemory::standalone()?,
                activity: &mut |_| {},
                on_settle: &|| {},
                mobile_slots: None,
            },
        )
    }

    pub(crate) fn render_with_profile(
        &self,
        url: &str,
        fetcher: &Fetcher,
        options: &BrowserOptions,
        cancel: Arc<AtomicBool>,
        mut rendering: RenderContext<'_>,
    ) -> Result<BrowserResult> {
        validate_url(url)?;
        cancelled(&cancel)?;
        let mut result = capture(
            &self.endpoint,
            url,
            fetcher,
            options,
            &mut rendering,
            cancel.clone(),
            false,
        )?;
        if options.mobile && result.usable_for_parity() {
            cancelled(&cancel)?;
            if let Some(slots) = rendering.mobile_slots {
                if rendering
                    .crawl_deadline
                    .is_some_and(|end| Instant::now() >= end)
                {
                    result.diagnostics["mobileCaptureState"] = json!("deadline");
                    return Ok(result);
                }
                if !slots.reserve()? {
                    result.diagnostics["mobileCaptureState"] = json!("budget");
                    return Ok(result);
                }
            }
            match capture(
                &self.endpoint,
                url,
                fetcher,
                options,
                &mut rendering,
                cancel.clone(),
                true,
            ) {
                Ok(m) if !m.usable_for_parity() => {
                    result.diagnostics["mobileCaptureState"] = json!("unusable");
                    result.diagnostics["mobileRenderError"] =
                        json!(format!("No usable mobile HTML (HTTP {})", m.status_code));
                }
                Ok(mut m) => {
                    result.diagnostics["mobileCaptureState"] = json!("complete");
                    result.diagnostics["mobileBrowserMajor"] = m.diagnostics["browserMajor"].take();
                    result.mobile_html = Some(m.html);
                    if let Some(count) = m.diagnostics.get_mut("blockedRequestCount") {
                        result.diagnostics["mobileBlockedRequestCount"] = count.take();
                    }
                    if let Some(layout) = m.probes.as_object_mut().and_then(|p| p.remove("layout"))
                    {
                        result.probes["mobileLayout"] = layout;
                    }
                }
                Err(e) => {
                    cancelled(&cancel)?;
                    rendering.memory.check()?;
                    result.diagnostics["mobileRenderError"] =
                        json!(e.to_string().chars().take(500).collect::<String>());
                    result.diagnostics["mobileCaptureState"] =
                        failure_diagnostics(e)["captureState"].take();
                }
            }
        }
        Ok(result)
    }
}
pub fn render(
    url: &str,
    fetcher: &Fetcher,
    options: &BrowserOptions,
    cancel: Arc<AtomicBool>,
) -> Result<BrowserResult> {
    let browser = BrowserSession::new(options, cancel.clone())?;
    browser.render(url, fetcher, options, cancel)
}
pub fn probe() -> Result<()> {
    let cancel = Arc::new(AtomicBool::new(false));
    let options = BrowserOptions::default();
    let browser = BrowserSession::new(&options, cancel.clone())?;
    let url = validate_url("http://127.0.0.1/")?;
    let fetcher = Fetcher::new(&url, 1000);
    let mut memory = CaptureMemory::standalone()?;
    let mut c = Cdp::new(&browser.endpoint, &mut memory, &fetcher, cancel, 2000)?;
    c.call("Browser.getVersion", json!({}), None)?;
    Ok(())
}

/// Print a Sonjoo-authored HTML stream in a fresh, offline document.
pub(crate) fn print_local_html(
    mut html: impl Read,
    mut output: impl Write,
    cancel: Arc<AtomicBool>,
) -> Result<()> {
    cancelled(&cancel)?;
    let executable = discover_executable().map_err(|_| {
        anyhow!("Install Google Chrome, Microsoft Edge or Chromium to export a PDF, or set SONJOO_CHROMIUM.")
    })?;
    let options = BrowserOptions {
        executable: Some(executable),
        ..BrowserOptions::default()
    };
    let (_browser, endpoint) = Chrome::launch(&options, &cancel, None)?;
    let mut memory = CaptureMemory::standalone()?;
    let mut c = Cdp::connect(&endpoint, &mut memory, None, cancel, 120_000)?;
    let context = c.call(
        "Target.createBrowserContext",
        json!({"disposeOnDetach":true}),
        None,
    )?;
    let context = context["browserContextId"]
        .as_str()
        .ok_or_else(|| anyhow!("Chromium returned no browser context"))?;
    c.attach_page(context)?;
    c.page("Page.enable", json!({}))?;
    c.page("Network.enable", json!({}))?;
    c.page(
        "Network.setBlockedURLs",
        json!({"urls":["http://*","https://*","ws://*","wss://*","ftp://*","file://*"]}),
    )?;
    c.page(
        "Emulation.setScriptExecutionDisabled",
        json!({"value":true}),
    )?;
    // Stream into about:blank. No file URL permissions or local server are needed.
    // Base64 keeps markup out of the expression and TextDecoder joins split UTF-8.
    c.eval(
        "document.open(); const decoder = new TextDecoder('utf-8', {fatal:true});",
        false,
    )?;
    let mut buffer = [0; 48 * 1024];
    loop {
        let n = html.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        c.eval(
            &format!(
                "document.write(decoder.decode(Uint8Array.from(atob('{}'), b => b.charCodeAt(0)), {{stream:true}}))",
                STANDARD.encode(&buffer[..n])
            ),
            false,
        )?;
    }
    c.loaded = false;
    c.eval("document.write(decoder.decode()); document.close()", false)?;
    while !c.loaded {
        c.pump()?;
    }
    if c.eval("document.fonts.ready.then(() => document.readyState)", true)? != "complete" {
        bail!("Chromium did not finish loading the PDF report document");
    }
    let response = c.page(
        "Page.printToPDF",
        json!({"preferCSSPageSize":true,"printBackground":true,"displayHeaderFooter":false,
            "transferMode":"ReturnAsStream","generateTaggedPDF":true,"generateDocumentOutline":true}),
    )?;
    let handle = response["stream"]
        .as_str()
        .ok_or_else(|| anyhow!("Chromium did not return a PDF stream"))?;
    loop {
        // Keep the CDP frame and its JSON string small. Decode directly into the writer.
        let chunk = c.page("IO.read", json!({"handle":handle,"size":48*1024}))?;
        let data = chunk["data"]
            .as_str()
            .ok_or_else(|| anyhow!("Chromium returned invalid PDF data"))?;
        if chunk["base64Encoded"] == true {
            std::io::copy(
                &mut DecoderReader::new(data.as_bytes(), &STANDARD),
                &mut output,
            )?;
        } else {
            output.write_all(data.as_bytes())?;
        }
        if chunk["eof"] == true {
            break;
        }
    }
    c.page("IO.close", json!({"handle":handle}))?;
    Ok(())
}

fn capture(
    endpoint: &str,
    url: &str,
    fetcher: &Fetcher,
    options: &BrowserOptions,
    rendering: &mut RenderContext<'_>,
    cancel: Arc<AtomicBool>,
    mobile: bool,
) -> Result<BrowserResult> {
    let RenderContext {
        profile,
        crawl_deadline,
        memory,
        activity,
        on_settle,
        mobile_slots,
    } = rendering;
    let deadline =
        Instant::now() + Duration::from_millis(profile.capture_timeout(options.timeout_ms));
    let mut c = Cdp::connect_until(
        endpoint,
        memory,
        Some(fetcher),
        cancel,
        crawl_deadline.map_or(deadline, |crawl| crawl.min(deadline)),
    )
    .map_err(|error| capture_failure(error, json!({}), "connection"))?;
    c.private_origin = Some(validate_url(url)?);
    c.mobile_viewport = mobile;
    c.blocked_resource_types = &profile.block_resources;
    let modified = if let Some(evidence) = profile.evidence(options.timeout_ms) {
        c.diagnostics["renderingProfile"] = evidence;
        c.diagnostics["blockedRequests"] = json!([]);
        c.diagnostics["blockedRequestCount"] = json!(0);
        true
    } else {
        false
    };
    c.user_agent = if mobile {
        let version = c
            .call("Browser.getVersion", json!({}), None)
            .context(MOBILE_VERSION_ERROR)?;
        let major = chromium_major(&version["product"])?;
        c.diagnostics["browserMajor"] = json!(major);
        format!(
            "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 Chrome/{major}.0.0.0 Mobile Safari/537.36 Sonjoo/{}",
            env!("CARGO_PKG_VERSION")
        )
    } else {
        options
            .user_agent
            .clone()
            .unwrap_or_else(|| DEFAULT_UA.into())
    };
    let context = c
        .call(
            "Target.createBrowserContext",
            json!({"disposeOnDetach":true}),
            None,
        )
        .map_err(|error| capture_failure(error, std::mem::take(&mut c.diagnostics), "context"))?;
    let context = context["browserContextId"]
        .as_str()
        .ok_or_else(|| anyhow!("Chromium returned no browser context"))?
        .to_string();
    // A cold browser can exhaust the capture deadline before navigation.
    // Only report a selector timeout when we actually attempted the check.
    let mut phase = "setup";
    let result = (|| {
        c.attach_page(&context)?;
        c.page("Page.enable", json!({}))?;
        c.page("Runtime.enable", json!({}))?;
        c.page("Log.enable", json!({}))?;
        c.page(
            "Network.enable",
            json!({"maxTotalBufferSize":10485760,"maxResourceBufferSize":10485760}),
        )?;
        c.page("Network.setCacheDisabled", json!({"cacheDisabled":true}))?;
        c.page("Network.setBypassServiceWorker", json!({"bypass":true}))?;
        c.page(
            "Network.setBlockedURLs",
            json!({"urls":["ws://*","wss://*"]}),
        )?;
        c.page(
            "Network.setUserAgentOverride",
            json!({"userAgent":c.user_agent}),
        )?;
        c.page(
            "Fetch.enable",
            json!({"patterns":[{"urlPattern":"*","requestStage":"Request"}]}),
        )?;
        c.page(
            "Target.setAutoAttach",
            json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true}),
        )?;
        c.page("Emulation.setDeviceMetricsOverride",json!({"width":if mobile{393}else{1280},"height":if mobile{852}else{720},"deviceScaleFactor":if mobile{3}else{1},"mobile":mobile,"screenWidth":if mobile{393}else{1280},"screenHeight":if mobile{852}else{720}}))?;
        if mobile {
            c.page(
                "Emulation.setTouchEmulationEnabled",
                json!({"enabled":true,"maxTouchPoints":1}),
            )?;
        }
        if !modified {
            let init = concat!(
                include_str!("../assets/browser/web-vitals.attribution.iife.js"),
                "\n",
                include_str!("../assets/browser/collect.js")
            );
            c.page(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source":init}),
            )?;
        }
        if !mobile && !modified {
            c.page("DOM.enable", json!({}))?;
            c.page("CSS.enable", json!({}))?;
            c.page("Profiler.enable", json!({}))?;
            c.page("Debugger.enable", json!({}))?;
            c.page(
                "Profiler.startPreciseCoverage",
                json!({"callCount":true,"detailed":true}),
            )?;
            c.page("CSS.startRuleUsageTracking", json!({}))?;
        }
        c.loaded = false;
        phase = "navigation";
        activity(if mobile {
            "Loading the mobile page and its resources in Chromium…"
        } else {
            "Loading the page and its resources in Chromium…"
        });
        let navigation = Instant::now();
        let capture_deadline = c.deadline;
        // Intercepted resource fetches run inside pump(). Bound them by the
        // navigation deadline too, including for the default rendering profile.
        c.deadline = capture_deadline.min(navigation + Duration::from_millis(options.timeout_ms));
        let navigate = c.page("Page.navigate", json!({"url":url}))?;
        if let Some(e) = navigate["errorText"].as_str() {
            bail!("Browser navigation failed: {e}")
        }
        while !c.loaded {
            c.pump()?;
        }
        c.check()?;
        c.deadline = capture_deadline;
        let response_time_ms = crate::context::response_millis(navigation.elapsed());
        if let Some(selector) = &profile.ready_selector {
            phase = "readiness";
            activity("Waiting for the configured page element in Chromium…");
            let selector = serde_json::to_string(selector)?;
            let wait = format!(
                "(() => {{ const selector = {selector}; if (document.querySelector(selector)) return true; return new Promise(resolve => {{ const timer = setInterval(() => {{ if (document.querySelector(selector)) {{ clearInterval(timer); resolve(true); }} }}, 100); }}); }})()"
            );
            match c.eval(&wait, true) {
                Ok(Value::Bool(true)) => c.diagnostics["readinessObserved"] = json!(true),
                Ok(_) => bail!("Chromium could not verify the readiness selector"),
                Err(error) if error.to_string().starts_with("timeout:") => {
                    bail!(
                        "timeout: Chromium did not match the readiness selector within the capture budget"
                    );
                }
                Err(error) => return Err(error),
            }
        }
        if !profile.interactions.is_empty() {
            phase = "interaction";
            // Fail closed on all network activity from the first action until teardown.
            c.interacting = true;
            let frame = c
                .main_frame
                .clone()
                .context("No main frame for browser interaction")?;
            let world = c.page("Page.createIsolatedWorld", json!({"frameId":frame}))?;
            let context_id = world["executionContextId"]
                .as_u64()
                .context("No isolated interaction context")?;
            for (index, action) in profile.interactions.iter().enumerate() {
                let expression = match action {
                    Interaction::Scroll(pixels) => {
                        format!("window.scrollBy({{top:{pixels},behavior:'instant'}}); true")
                    }
                    Interaction::Mouseover(selector) => format!(
                        "document.querySelector({})?.dispatchEvent(new MouseEvent('mouseover',{{bubbles:true}}))",
                        serde_json::to_string(selector)?
                    ),
                };
                let response=c.page("Runtime.evaluate",json!({"contextId":context_id,"expression":expression,"returnByValue":true,"timeout":500,"userGesture":false}))?;
                if response["result"]["value"] != true {
                    bail!(
                        "Browser interaction {} failed or its target was absent",
                        index + 1
                    );
                }
                c.diagnostics["completedInteractions"] = json!(index + 1);
                c.wait(100)?;
            }
        }
        phase = "settling";
        // After the mobile budget is exhausted, desktop is the last navigation again.
        if (mobile == options.mobile || mobile_slots.is_some_and(|slots| slots.exhausted()))
            && (200..400).contains(&c.status)
        {
            on_settle();
        }
        activity("Waiting for the rendered page to settle…");
        if let Some(ms) = profile.settle_ms {
            c.wait(ms)?;
        } else {
            c.settle(modified)?;
        }
        phase = "collection";
        activity(if mobile {
            "Collecting mobile browser measurements…"
        } else {
            "Collecting browser measurements…"
        });
        let mut snapshot = c.eval(
            "({
                html: (document.doctype ? new XMLSerializer().serializeToString(document.doctype) : '')
                    + document.documentElement.outerHTML,
                documentUrl: location.href,
                contentType: document.contentType,
                documentBaseUrl: document.baseURI,
                frameEvidence: (() => {
                    const frames = [];
                    const pending = [[document, []]];
                    const excluded = 'script,style,noscript,template,nav,footer,header,aside,[hidden],[aria-hidden=true i]';
                    let truncated = false;
                    while (pending.length) {
                        const [parent, path] = pending.shift();
                        const children = parent.querySelectorAll('iframe,frame');
                        for (let index = 0; index < children.length; index++) {
                            if (frames.length === 10) {
                                truncated = true;
                                break;
                            }
                            const frame = children[index];
                            const framePath = [...path, index];
                            const child = frame.contentDocument;
                            const url = child?.URL;
                            const state = !child ? 'inaccessible'
                                : !child.body || (url === 'about:blank' && frame.getAttribute('src'))
                                    || url?.startsWith('chrome-error:') ? 'not-observed' : 'readable';
                            const source = /^https?:/.test(url || '') ? url : frame.src;
                            let sourceUrl = url === 'about:srcdoc' ? url : null;
                            if (/^https?:/.test(source || '')) {
                                const address = new URL(source);
                                address.username = '';
                                address.password = '';
                                sourceUrl = address.href.slice(0, 512);
                            }
                            const row = { framePath, sourceUrl, state, provenance: 'unmeasured' };
                            if (state === 'readable') {
                                row.provenance = 'rendered-only';
                                const root = child.querySelector('main,[role=main]') || child.body;
                                const walker = child.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
                                    acceptNode: node => node.nodeType === Node.ELEMENT_NODE && node.matches(excluded)
                                        ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
                                });
                                let sample = '';
                                let count = 0;
                                let node;
                                while (count++ < 96 && sample.length < 160 && (node = walker.nextNode())) {
                                    if (node.nodeType === Node.TEXT_NODE) sample += node.nodeValue.slice(0, 160 - sample.length);
                                }
                                row.textSample = sample.replace(/[\\uD800-\\uDFFF]/gu, '\\uFFFD').trim();
                                row.sampleLimited = count > 96 || sample.length === 160;
                                pending.push([child, framePath]);
                            }
                            frames.push(row);
                        }
                    }
                    return { frames, truncated };
                })(),
                layout: (() => {
                    const root = document.scrollingElement;
                    if (!root || !root.clientWidth) return null;
                    const hidden = element => element && ['hidden', 'clip'].includes(getComputedStyle(element).overflowX);
                    return { viewportWidth: root.clientWidth, documentWidth: root.scrollWidth,
                        clipped: hidden(root) || hidden(document.body) };
                })(),
                captionAudio: (() => {
                    let checked = 0, missing = 0, unknown = 0;
                    for (const video of document.querySelectorAll('video')) {
                        if (!video.isConnected || video.closest('[hidden],[inert],[aria-hidden=true i]')) continue;
                        if (video.muted || video.volume === 0 || !video.webkitAudioDecodedByteCount) {
                            unknown++;
                            continue;
                        }
                        const tracks = [...video.textTracks];
                        if (tracks.some(track => track.kind === 'captions'
                            && Array.from(track.cues || []).some(cue => cue.text?.trim()))) {
                            checked++;
                        } else if (tracks.some(track => ['captions', 'subtitles'].includes(track.kind))
                            || video.hasAttribute('aria-describedby')
                            || video.parentElement?.querySelector('a[href*=transcript i],figcaption')) {
                            unknown++;
                        } else {
                            checked++;
                            missing++;
                        }
                    }
                    return { checked, missing, unknown };
                })()
            })",
            false,
        )?;
        let Some(Value::String(html)) = snapshot.get_mut("html").map(Value::take) else {
            bail!("Chromium did not return the rendered HTML")
        };
        c.diagnostics["documentUrl"] = snapshot["documentUrl"].clone();
        c.diagnostics["documentBaseUrl"] = snapshot["documentBaseUrl"].clone();
        c.diagnostics["documentStatus"] = json!(c.status);
        // Chromium also creates an HTML wrapper for empty responses and JSON viewers.
        if c.empty_document
            || !matches!(
                snapshot["contentType"].as_str(),
                Some("text/html" | "application/xhtml+xml")
            )
        {
            c.diagnostics["mobileCaptureState"] = json!("ineligible");
        }
        if !mobile
            && snapshot["frameEvidence"]["frames"]
                .as_array()
                .is_some_and(|frames| !frames.is_empty())
        {
            c.compare_frames(snapshot["frameEvidence"]["frames"].as_array_mut().unwrap())?;
            c.diagnostics["frameEvidence"] = snapshot["frameEvidence"].take();
        }
        if options.simulate_interaction && !mobile && !modified {
            synthetic_interaction(&mut c)?;
        }
        let mut cwv = if modified {
            Value::Null
        } else {
            c.eval(include_str!("../assets/browser/summary.js"), false)?
        };
        if let Some(source) = cwv
            .as_object_mut()
            .and_then(|metrics| metrics.remove("inpSource"))
        {
            c.diagnostics["metricSources"] = json!({"inp":source});
        }
        if options.simulate_interaction && cwv.get("inp").is_some() {
            cwv["inpSynthetic"] = json!(true)
        }
        // Measure page code through interaction, before V8 instruments axe
        // or its DOM probes affect the page's CSS usage.
        let coverage = if mobile || modified {
            None
        } else {
            let final_url = c
                .eval("location.href", false)?
                .as_str()
                .unwrap_or(url)
                .to_string();
            match collect_coverage(&mut c, &final_url) {
                Ok(v) => Some(v),
                Err(e) => {
                    c.check()?;
                    c.diagnostics["coverageError"] =
                        json!(e.to_string().chars().take(500).collect::<String>());
                    None
                }
            }
        };
        let mut probes = json!({});
        if mobile {
            if !snapshot["layout"].is_null() {
                let mut layout = snapshot["layout"].take();
                layout["documentUrl"] = c.diagnostics["documentUrl"].clone();
                layout["documentStatus"] = json!(c.status);
                probes["layout"] = layout;
            }
        } else {
            probes["captionAudio"] = snapshot["captionAudio"].take();
            if let Ok(images) = c.eval(include_str!("../assets/browser/images.js"), false) {
                probes["imageSizing"] = images
            }
            let axe = concat!(
                include_str!("../assets/browser/axe.min.js"),
                "\n",
                include_str!("../assets/browser/accessibility.js")
            );
            match c.eval(axe, true) {
                Ok(axe) => probes["axe"] = axe,
                Err(e) => {
                    c.check()?;
                    c.diagnostics["probeErrors"] =
                        json!({"axe":e.to_string().chars().take(500).collect::<String>()});
                }
            }
        }
        c.check()?;
        if let Some(set) = &fetcher.capture
            && !c.private_content
            && fetcher.can_capture(&validate_url(url)?)
            && c.diagnostics["documentUrl"]
                .as_str()
                .and_then(|u| validate_url(u).ok())
                .is_some_and(|u| fetcher.can_capture(&u))
        {
            let device = if mobile { "mobile" } else { "desktop" };
            let meta = json!({"url":c.diagnostics["documentUrl"],"status":c.status});
            set.record(
                url,
                &format!("{device}-dom"),
                Some(html.as_bytes()),
                meta.clone(),
            );
            let png = c
                .page(
                    "Page.captureScreenshot",
                    json!({"format":"png","captureBeyondViewport":false,"fromSurface":true}),
                )
                .ok()
                .and_then(|r| STANDARD.decode(r["data"].as_str()?).ok());
            c.check()?;
            if !c.private_content {
                set.record(url, &format!("{device}-png"), png.as_deref(), meta);
            }
        } else if let Some(set) = &fetcher.capture {
            set.omit();
        }
        c.diagnostics["captureState"] = json!("complete");
        Ok(BrowserResult {
            html,
            status_code: c.status,
            response_time_ms,
            cwv,
            // Disposal can still pump late events, including profile blocks.
            diagnostics: std::mem::replace(
                &mut c.diagnostics,
                json!({"pageErrors":[],"consoleMessages":[],"failedRequests":[],"blockedRequests":[]}),
            ),
            assets: std::mem::take(&mut c.assets),
            probes,
            coverage,
            mobile_html: None,
        })
    })();
    // Indices into the transferred asset vector no longer belong to CDP.
    c.network_assets.clear();
    let disposed = c.call(
        "Target.disposeBrowserContext",
        json!({"browserContextId":context}),
        None,
    );
    let diagnostics = std::mem::take(&mut c.diagnostics);
    drop(c);
    // disposeOnDetach also applies to the dropped socket if admission failed.
    memory.check()?;
    if disposed.is_err()
        && let Ok(mut cleanup) = Cdp::new(
            endpoint,
            memory,
            fetcher,
            Arc::new(AtomicBool::new(false)),
            1000,
        )
    {
        let _ = cleanup.call(
            "Target.disposeBrowserContext",
            json!({"browserContextId":context}),
            None,
        );
    }
    memory.check()?;
    result.map_err(|error| capture_failure(error, diagnostics, phase))
}
fn synthetic_interaction(c: &mut Cdp<'_>) -> Result<()> {
    let point=c.eval(r#"(() => { document.addEventListener('click',event=>event.preventDefault(),true);document.addEventListener('submit',event=>event.preventDefault(),true);window.scrollBy(0,600);const target=document.querySelector('a[href],button,[role="button"],input:not([type="hidden"]),select,textarea');if(!target)return null;target.scrollIntoView({block:'center'});const box=target.getBoundingClientRect();return {x:box.x+box.width/2,y:box.y+box.height/2};})()"#,false)?;
    if let (Some(x), Some(y)) = (point["x"].as_f64(), point["y"].as_f64()) {
        c.page(
            "Input.dispatchMouseEvent",
            json!({"type":"mouseMoved","x":x,"y":y}),
        )?;
        c.page(
            "Input.dispatchMouseEvent",
            json!({"type":"mousePressed","x":x,"y":y,"button":"left","clickCount":1}),
        )?;
        c.page(
            "Input.dispatchMouseEvent",
            json!({"type":"mouseReleased","x":x,"y":y,"button":"left","clickCount":1}),
        )?;
    }
    c.page("Input.dispatchKeyEvent",json!({"type":"keyDown","key":"Tab","code":"Tab","windowsVirtualKeyCode":9,"nativeVirtualKeyCode":9}))?;
    c.page("Input.dispatchKeyEvent",json!({"type":"keyUp","key":"Tab","code":"Tab","windowsVirtualKeyCode":9,"nativeVirtualKeyCode":9}))?;
    c.wait(500)?;
    Ok(())
}
fn collect_coverage(c: &mut Cdp<'_>, page_url: &str) -> Result<Value> {
    let measured = c.page("Profiler.takePreciseCoverage", json!({}))?;
    c.page("Profiler.stopPreciseCoverage", json!({}))?;
    let mut js = Vec::new();
    for script in measured["result"].as_array().into_iter().flatten() {
        let url = script["url"].as_str().unwrap_or("");
        if url.is_empty() || url == page_url {
            continue;
        }
        let Some(id) = script["scriptId"].as_str() else {
            continue;
        };
        if let Ok(source) = c.page("Debugger.getScriptSource", json!({"scriptId":id}))
            && let Some(s) = source["scriptSource"].as_str()
        {
            js.push(json!({"url":url,"totalBytes":s.encode_utf16().count(),"unusedBytes":unused_js(&script["functions"])}));
        }
    }
    let measured = c.page("CSS.stopRuleUsageTracking", json!({}))?;
    let mut groups: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    for rule in measured["ruleUsage"].as_array().into_iter().flatten() {
        if rule["used"] != true {
            continue;
        }
        if let (Some(id), Some(start), Some(end)) = (
            rule["styleSheetId"].as_str(),
            rule["startOffset"].as_u64(),
            rule["endOffset"].as_u64(),
        ) {
            groups
                .entry(id.into())
                .or_default()
                .push((start as usize, end as usize));
        }
    }
    let styles = std::mem::take(&mut c.styles);
    let mut css = Vec::new();
    for (id, url) in styles {
        if url.is_empty() || url == page_url {
            continue;
        }
        if let Ok(text) = c.page("CSS.getStyleSheetText", json!({"styleSheetId":id}))
            && let Some(text) = text["text"].as_str()
        {
            let total = text.encode_utf16().count();
            let ranges = groups.remove(&id).unwrap_or_default();
            css.push(json!({"url":url,"totalBytes":total,"unusedBytes":unused_css(total,ranges)}));
        }
    }
    Ok(json!({"js":js,"css":css}))
}
fn asset_redirect_chain(current: &str, history: Vec<Value>) -> (Vec<Value>, bool) {
    let mut seen = HashSet::from([current.to_string()]);
    let mut reverse = Vec::new();
    let mut looped = false;
    for hop in history.into_iter().rev() {
        let url = hop["url"].as_str().unwrap_or("").to_string();
        if !seen.insert(url) {
            looped = true;
            break;
        }
        reverse.push(hop)
    }
    reverse.reverse();
    (reverse, looped)
}
fn unused_js(functions: &Value) -> usize {
    let mut ranges = functions
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|f| f["ranges"].as_array().into_iter().flatten())
        .filter_map(|r| {
            Some((
                r["startOffset"].as_u64()? as usize,
                r["endOffset"].as_u64()? as usize,
                r["count"].as_u64()?,
            ))
        })
        .collect::<Vec<_>>();
    ranges.sort_by_key(|(start, end, _)| (*start, std::cmp::Reverse(*end)));
    let mut open: Vec<(usize, usize, u64)> = Vec::new();
    let mut unused = 0;
    let mut position = 0;
    for range in ranges {
        while open.last().is_some_and(|r| r.1 <= range.0) {
            let done = open.pop().unwrap();
            if done.2 == 0 {
                unused += done.1.saturating_sub(position)
            }
            position = position.max(done.1);
        }
        if let Some(last) = open.last()
            && last.2 == 0
        {
            unused += range.0.saturating_sub(position)
        }
        position = position.max(range.0);
        open.push(range);
    }
    while let Some(done) = open.pop() {
        if done.2 == 0 {
            unused += done.1.saturating_sub(position)
        }
        position = position.max(done.1);
    }
    unused
}
/// Match Playwright's CDP console preview, including primitive values that
/// deliberately have no `description` field in the protocol.
fn console_preview(remote: &Value) -> String {
    if remote["type"] == "undefined" {
        return "undefined".into();
    }
    if let Some(value) = remote.get("value") {
        return match value {
            Value::String(value) => value.clone(),
            Value::Number(value) => {
                let number = value.as_f64().unwrap_or(0.);
                if number == 0. {
                    "0".into()
                } else if number.abs() >= 1e21 || number.abs() < 1e-6 {
                    let text = format!("{number:e}");
                    if let Some((mantissa, exponent)) = text.split_once('e') {
                        format!(
                            "{mantissa}e{}{exponent}",
                            if exponent.starts_with('-') { "" } else { "+" }
                        )
                    } else {
                        text
                    }
                } else {
                    number.to_string()
                }
            }
            _ => value.to_string(),
        };
    }
    if let Some(value) = remote["unserializableValue"].as_str() {
        if value == "-0" {
            return "0".into();
        }
        if remote["type"] == "bigint" {
            // The pinned Playwright primitive parser handles only NaN,
            // infinities and -0; BigInt previews therefore read undefined.
            return "undefined".into();
        }
        return value.into();
    }
    let properties = remote["preview"]["properties"].as_array();
    if remote["description"] == "Object"
        && let Some(properties) = properties
    {
        return format!(
            "{{{}}}",
            properties
                .iter()
                .map(|p| format!(
                    "{}: {}",
                    p["name"].as_str().unwrap_or(""),
                    p["value"].as_str().unwrap_or("undefined")
                ))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if remote["subtype"] == "array"
        && let Some(properties) = properties
    {
        let mut entries = properties
            .iter()
            .filter_map(|p| {
                Some((
                    p["name"].as_str()?.parse::<usize>().ok()?,
                    p["value"].as_str().unwrap_or("undefined"),
                ))
            })
            .collect::<Vec<_>>();
        entries.sort_by_key(|(index, _)| *index);
        let mut next = 0;
        let mut tokens = Vec::new();
        for (index, value) in entries {
            let missing = index.saturating_sub(next);
            if missing == 1 {
                tokens.push("empty".into());
            } else if missing > 1 {
                tokens.push(format!("empty x {missing}"));
            }
            tokens.push(value.to_string());
            next = index.saturating_add(1);
        }
        return format!("[{}]", tokens.join(", "));
    }
    remote["description"].as_str().unwrap_or("").to_string()
}
fn unused_css(total: usize, mut ranges: Vec<(usize, usize)>) -> usize {
    ranges.sort_by_key(|r| r.0);
    let (mut used, mut reached) = (0, 0);
    for (start, end) in ranges {
        let start = start.max(reached);
        if end > start {
            used += end - start
        }
        reached = reached.max(end)
    }
    total.saturating_sub(used)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_discovery_skips_missing_paths_directories_and_relative_search_roots() {
        let dir = tempfile::tempdir().unwrap();
        let browser = dir.path().join("msedge.exe");
        fs::create_dir(dir.path().join("chrome.exe")).unwrap();
        fs::write(&browser, b"test").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&browser, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let names = ["missing", "chrome.exe", "msedge.exe"];
        assert_eq!(browser_in(dir.path(), &names), Some(browser));
        assert_eq!(browser_in(Path::new("."), &names), None);
    }

    #[test]
    fn mobile_major_comes_from_chromium_product() {
        assert_eq!(chromium_major(&json!("Chrome/134.0.6998.35")).unwrap(), 134);
        assert_eq!(
            chromium_major(&json!("HeadlessChrome/156.0.8078.79")).unwrap(),
            156
        );
        for product in [
            json!(null),
            json!(""),
            json!("Other/123.0"),
            json!("Chrome/0.0"),
            json!("Chrome/"),
            json!("Chrome/bad"),
            json!("Chrome/132..0"),
            json!("Chrome/134.bad"),
        ] {
            assert!(chromium_major(&product).is_err(), "{product}");
        }
    }

    #[test]
    fn capture_reuses_only_transient_replies_and_keeps_rejection_sticky() -> Result<()> {
        let budget = crate::resource::MemoryBudget::new(true, crate::resource::MIN_BYTES)?;
        let before = budget.available();
        let mut memory = CaptureMemory::new(budget.clone());
        let reply = r#"{"id":7,"result":{"data":"abc"}}"#;
        memory.decode(reply, Some(7))?;
        let remaining = budget.available();
        assert!(remaining < before);
        memory.decode(reply, Some(7))?;
        assert_eq!(budget.available(), remaining);
        memory.decode(reply, Some(8))?;
        assert!(budget.available() < remaining);
        assert!(memory.charge(usize::MAX).is_err());
        assert!(memory.decode("{}", None).is_err());
        drop(memory);
        assert_eq!(budget.available(), before);
        Ok(())
    }

    #[test]
    fn expired_budget_stops_launch_and_capture_before_browser_io() {
        let expired = Instant::now();
        let cancel = Arc::new(AtomicBool::new(false));
        let options = BrowserOptions::default();
        let launch = BrowserSession::new_until(&options, cancel.clone(), Some(expired));
        assert!(launch.is_err_and(|error| error.to_string().starts_with("timeout:")));
        let url = validate_url("https://example.test/").unwrap();
        let fetcher = Fetcher::offline(&url, options.timeout_ms);
        let capture = capture(
            "not a WebSocket endpoint",
            url.as_str(),
            &fetcher,
            &options,
            &mut RenderContext {
                profile: &RenderingProfile::default(),
                crawl_deadline: Some(expired),
                memory: &mut CaptureMemory::standalone().unwrap(),
                activity: &mut |_| {},
                on_settle: &|| {},
                mobile_slots: None,
            },
            cancel,
            false,
        );
        let error = capture.unwrap_err();
        assert!(error.to_string().starts_with("timeout:"));
        let diagnostics = failure_diagnostics(error);
        assert_eq!(diagnostics["captureState"], "timeout");
        assert_eq!(diagnostics["timeoutPhase"], "connection");
        assert!(diagnostics.get("readinessObserved").is_none());
    }

    #[test]
    fn rendering_controls_validate_bounds_and_report_effective_settings() {
        assert!(
            RenderingProfile::from_config(&json!({}))
                .unwrap()
                .evidence(30_000)
                .is_none()
        );
        for invalid in [
            json!({"timeout_ms":999}),
            json!({"settle_ms":5001}),
            json!({"interactions":[{"scroll":100}]}),
            json!({"authorize_interactions":true,"interactions":[{"mouseover":""}]}),
            json!({"authorize_interactions":true,"interactions":[{"scroll":2001}]}),
            json!({"authorize_interactions":true,"interactions":[{"click":"button"}]}),
            json!({"ready_selector":"  "}),
            json!({"block_resources":["document"]}),
            json!({"unexpected":true}),
        ] {
            assert!(
                RenderingProfile::from_config(&json!({"crawler":{"rendering":invalid}})).is_err()
            );
        }
        let profile = RenderingProfile::from_config(&json!({"crawler":{"rendering":{
            "timeout_ms":300_000,
            "ready_selector":"  #ready ",
            "settle_ms":0,
            "block_resources":["media","font","media"]
        }}}))
        .unwrap();
        assert_eq!(
            profile.evidence(3000),
            Some(json!({
                "timeoutMs":25_000,
                "navigationTimeoutMs":3000,
                "readySelector":"#ready",
                "settleMs":0,
                "blockedResourceTypes":["font","media"],
                "comparableLabMetrics":false
            }))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn chromium_scratch_is_private_and_removes_owned_files() {
        use std::os::unix::fs::PermissionsExt;

        let parent = tempfile::tempdir_in("/tmp").unwrap();
        let directory = chromium_scratch(parent.path()).unwrap();
        let path = directory.path().to_owned();
        assert_eq!(path.parent(), Some(parent.path()));
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
        fs::write(path.join("child-file"), b"owned scratch").unwrap();
        drop(directory);
        assert!(!path.exists());
    }

    #[test]
    fn streamed_fulfillment_matches_the_previous_wire_message() {
        let bytes: Vec<u8> = (0..9000).map(|i| (i % 251) as u8).collect();
        let request_id = "request-ƛ";
        for count in [0, 1, 2, 3, 10, 1024, 4097, bytes.len()] {
            for session in [None, Some("session-1")] {
                let body = &bytes[..count];
                let mut baseline = json!({
                    "id": 8, "method": "Fetch.fulfillRequest",
                    "params": {
                        "requestId": request_id, "responseCode": 201,
                        "responseHeaders": [
                            {"name": "set-cookie", "value": "left=\"quoted\""},
                            {"name": "set-cookie", "value": "right=plain"}
                        ],
                        "body": STANDARD.encode(body)
                    }
                });
                if let Some(session_id) = session {
                    baseline["sessionId"] = json!(session_id);
                }
                let typed = CdpCommand {
                    id: 8,
                    method: "Fetch.fulfillRequest",
                    params: FulfilledResponse {
                        request_id,
                        response_code: 201,
                        response_headers: vec![
                            FulfilledHeader {
                                name: "set-cookie",
                                value: "left=\"quoted\"",
                            },
                            FulfilledHeader {
                                name: "set-cookie",
                                value: "right=plain",
                            },
                        ],
                        body: EncodedBody(body),
                    },
                    session_id: session,
                };
                assert_eq!(serde_json::to_string(&typed).unwrap(), baseline.to_string());
            }
        }
    }

    #[test]
    fn intercepted_post_entries_respect_the_existing_decoded_byte_limit() {
        let first = vec![b'a'; MAX_BROWSER_POST_BYTES - 1];
        let first_encoded = STANDARD.encode(&first);
        let allowed = [json!({"bytes":first_encoded}), json!({"bytes":"Yg=="})];
        let PostBody::Captured(bytes) = PostBody::from_entries(&allowed).unwrap() else {
            panic!("body at exactly the existing limit was rejected");
        };
        assert_eq!(bytes.len(), MAX_BROWSER_POST_BYTES);
        assert_eq!(&bytes[..first.len()], first);
        assert_eq!(bytes[bytes.len() - 1], b'b');

        let over = [json!({"bytes":first_encoded}), json!({"bytes":"YmM="})];
        assert!(matches!(
            PostBody::from_entries(&over).unwrap(),
            PostBody::TooLarge
        ));
        let malformed = [over[0].clone(), over[1].clone(), json!({"bytes":"!"})];
        assert!(PostBody::from_entries(&malformed).is_err());
    }

    #[test]
    #[ignore = "requires a Chromium executable"]
    fn pdf_stops_on_write_failure_and_cancellation() {
        struct Sink(Option<Arc<AtomicBool>>);
        impl Write for Sink {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                let Some(cancel) = &self.0 else {
                    return Err(ErrorKind::BrokenPipe.into());
                };
                cancel.store(true, Ordering::Relaxed);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let document = "<h1>Local report</h1>".as_bytes();
        let cancel = Arc::new(AtomicBool::new(false));
        let error = print_local_html(document, Sink(None), cancel.clone()).unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            ErrorKind::BrokenPipe
        );
        let error = print_local_html(document, Sink(Some(cancel.clone())), cancel).unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
    }

    #[test]
    #[ignore = "requires a Chromium executable"]
    fn pdf_stream_prints_local_html_without_network_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let prefix = "<!doctype html><meta charset=utf-8><title>Offline SEO report</title><h1>SEO report</h1><p>";
        // Split the first Persian character between CDP chunks.
        let document = format!(
            "{prefix}{}آزمون</p>\
             <img src=\"http://{address}/probe-image\">\
             <script>fetch('http://{address}/probe-script')</script>",
            " ".repeat(48 * 1024 - prefix.len() - 1)
        );
        let mut bytes = Vec::new();
        let cancel = Arc::new(AtomicBool::new(false));
        print_local_html(document.as_bytes(), &mut bytes, cancel).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(bytes.windows(5).any(|window| window == b"%%EOF"));
        assert!(
            matches!(listener.accept(), Err(error) if error.kind() == ErrorKind::WouldBlock),
            "a local PDF document tried to access a network resource"
        );
    }

    #[test]
    fn coverage_nested_ranges_match_reference() {
        let f = json!([{"ranges":[{"startOffset":0,"endOffset":100,"count":1},{"startOffset":20,"endOffset":80,"count":0},{"startOffset":40,"endOffset":50,"count":1}]}]);
        assert_eq!(unused_js(&f), 50);
        assert_eq!(unused_css(100, vec![(0, 20), (10, 40)]), 60);
    }
    #[test]
    fn cancelled_render_never_starts_browser() {
        let c = Arc::new(AtomicBool::new(true));
        let u = validate_url("http://127.0.0.1/").unwrap();
        let f = Fetcher::new(&u, 1000);
        assert!(
            render(u.as_str(), &f, &BrowserOptions::default(), c)
                .unwrap_err()
                .to_string()
                .contains("aborted")
        );
    }
    #[test]
    fn redirect_history_cuts_at_repeat_like_reference() {
        let (h, l) = asset_redirect_chain(
            "https://example.com/a",
            vec![
                json!({"url":"https://example.com/a","statusCode":302}),
                json!({"url":"https://example.com/b","statusCode":302}),
            ],
        );
        assert!(l);
        assert_eq!(
            h,
            vec![json!({"url":"https://example.com/b","statusCode":302})]
        );
    }
    #[test]
    fn slow_debugging_handshake_uses_the_remaining_render_budget() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = format!("ws://{}/devtools/browser/slow", listener.local_addr()?);
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            thread::sleep(Duration::from_millis(2200));
            tungstenite::accept(stream).is_ok()
        });
        let mut memory = CaptureMemory::standalone()?;
        let connection = Cdp::connect(
            &endpoint,
            &mut memory,
            None,
            Arc::new(AtomicBool::new(false)),
            5000,
        );
        let accepted = server.join().unwrap();
        assert!(connection?.socket.get_ref().nodelay()?);
        assert!(accepted);
        Ok(())
    }

    #[test]
    fn cancelled_debugging_handshake_stops_waiting() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = format!("ws://{}/devtools/browser/cancel", listener.local_addr()?);
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream.read_exact(&mut [0]).unwrap();
            signal.store(true, Ordering::Relaxed);
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        });
        let error =
            connect_cdp(&endpoint, Instant::now() + Duration::from_secs(5), &cancel).unwrap_err();
        server.join().unwrap();
        assert!(error.to_string().starts_with("aborted:"), "{error}");
        Ok(())
    }

    #[test]
    fn stalled_debugging_handshake_has_a_deadline() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("ws://{}/devtools/browser/stalled", l.local_addr().unwrap());
        let (release, hold) = std::sync::mpsc::channel();
        let server = thread::spawn(move || {
            let (_socket, _) = l.accept().unwrap();
            let _ = hold.recv_timeout(Duration::from_secs(2));
        });
        let start = Instant::now();
        assert!(
            connect_cdp(
                &endpoint,
                Instant::now() + Duration::from_millis(50),
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert!(start.elapsed() < Duration::from_secs(1));
        let _ = release.send(());
        server.join().unwrap();
    }

    #[test]
    #[ignore = "requires a Chromium executable"]
    fn chromium_discovery_captures_the_live_base_and_enforces_top_level_scope() {
        use axum::{
            Router,
            response::{Html, Redirect},
            routing::get,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let blocked_hit = Arc::new(AtomicBool::new(false));
        let hit = blocked_hit.clone();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let server = thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let site = Router::new()
                        .route("/start", get(|| async { Redirect::temporary("/landing/") }))
                        .route("/landing/", get(|| async {
                            Html("<!doctype html><body><main></main><script src=/asset.js></script>")
                        }))
                        .route("/asset.js", get(|| async {
                            ([ ("content-type", "text/javascript") ], r#"
                                history.replaceState(null, '', '/virtual/folder/view');
                                const base = document.createElement('base');
                                base.href = 'relative/';
                                document.head.append(base);
                                document.querySelector('main').innerHTML = '<a href="item">Article</a>';
                            "#)
                        }))
                        .route("/blocked-redirect", get(|| async { Redirect::temporary("/blocked") }))
                        .route("/blocked", get(move || {
                            let hit = hit.clone();
                            async move {
                                hit.store(true, Ordering::Relaxed);
                                Html("<p>Blocked by browser crawl policy</p>")
                            }
                        }));
                    axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), site)
                        .with_graceful_shutdown(async { let _ = stopped.await; })
                        .await
                        .unwrap();
                });
        });

        let url = validate_url(&format!("http://{address}/start")).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let options = BrowserOptions {
            timeout_ms: 5000,
            ..BrowserOptions::default()
        };
        let fetcher = Fetcher::new(&url, options.timeout_ms)
            .with_cancel(cancel.clone())
            .with_crawl_navigation(|url| !matches!(url.path(), "/blocked" | "/asset.js"));
        let session = BrowserSession::new(&options, cancel.clone()).unwrap();
        let result = session
            .render(url.as_str(), &fetcher, &options, cancel.clone())
            .unwrap();
        assert_eq!(
            result.diagnostics["documentUrl"],
            format!("http://{address}/virtual/folder/view")
        );
        assert_eq!(result.diagnostics["documentStatus"], 200);
        let mut context = crate::context::Context::from_html(url.as_str(), "");
        context.apply_browser_result(result);
        assert_eq!(
            context.rendered_discovery_links().unwrap(),
            [(url.join("/virtual/folder/relative/item").unwrap(), false)]
        );

        let redirect = url.join("/blocked-redirect").unwrap();
        assert!(
            session
                .render(redirect.as_str(), &fetcher, &options, cancel)
                .unwrap_err()
                .to_string()
                .contains("blocked by crawl policy")
        );
        assert!(!blocked_hit.load(Ordering::Relaxed));
        stop.send(()).unwrap();
        server.join().unwrap();
    }

    #[test]
    #[ignore = "requires a Chromium executable"]
    fn cancelled_page_disposes_its_context_in_a_shared_browser() {
        use std::io::Read;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url =
            validate_url(&format!("http://{}/cancel", listener.local_addr().unwrap())).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let request_cancel = cancel.clone();
        let server = thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until {
                match listener.accept() {
                    Ok((mut s, _)) => {
                        s.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                        let mut r = [0u8; 4096];
                        let _ = s.read(&mut r);
                        request_cancel.store(true, Ordering::Relaxed);
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                        return;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("fixture accept: {e}"),
                }
            }
            panic!("Chromium never requested cancellation fixture")
        });
        let o = BrowserOptions::default();
        let browser = BrowserSession::new(&o, cancel.clone()).unwrap();
        let f = Fetcher::new(&url, 2000).with_cancel(cancel.clone());
        assert!(
            browser
                .render(url.as_str(), &f, &o, cancel)
                .unwrap_err()
                .to_string()
                .contains("aborted")
        );
        server.join().unwrap();
        let mut memory = CaptureMemory::standalone().unwrap();
        let mut inspector = Cdp::new(
            &browser.endpoint,
            &mut memory,
            &f,
            Arc::new(AtomicBool::new(false)),
            2000,
        )
        .unwrap();
        let contexts = inspector
            .call("Target.getBrowserContexts", json!({}), None)
            .unwrap();
        assert_eq!(contexts["browserContextIds"], json!([]));
    }
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a Chromium executable"]
    fn actual_chromium_process_tree_exits_and_profile_is_removed() {
        let (chrome, _) =
            Chrome::launch(&BrowserOptions::default(), &AtomicBool::new(false), None).unwrap();
        let pid = chrome.child.id();
        let profile = chrome.profile.clone();
        fn descendants(pid: u32, out: &mut Vec<u32>) {
            if out.len() > 100 {
                return;
            }
            let children =
                fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
            for child in children
                .split_whitespace()
                .filter_map(|s| s.parse::<u32>().ok())
            {
                if !out.contains(&child) {
                    out.push(child);
                    descendants(child, out);
                }
            }
        }
        thread::sleep(Duration::from_millis(100));
        let mut processes = vec![pid];
        descendants(pid, &mut processes);
        drop(chrome);
        let start = Instant::now();
        while processes
            .iter()
            .any(|p| std::path::Path::new(&format!("/proc/{p}")).exists())
            && start.elapsed() < Duration::from_secs(2)
        {
            thread::sleep(Duration::from_millis(20));
        }
        let alive = processes
            .into_iter()
            .filter(|p| std::path::Path::new(&format!("/proc/{p}")).exists())
            .collect::<Vec<_>>();
        assert!(
            alive.is_empty(),
            "Chromium subprocesses remain after cleanup: {alive:?}"
        );
        assert!(!profile.exists());
    }
    #[test]
    #[ignore = "100-page Chromium stress test"]
    fn hundred_page_browser_contexts_and_process_are_cleaned() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let server = thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                    let site = axum::Router::new().fallback(|| async {
                        axum::response::Html("<!doctype html><html lang=en><head><title>Browser lifecycle fixture</title></head><body><main><h1>Stable content</h1><p>A small complete document for repeated real browser capture.</p></main></body></html>")
                    });
                    axum::serve(listener, site)
                        .with_graceful_shutdown(async { let _ = stopped.await; })
                        .await
                        .unwrap();
                });
        });
        let url = validate_url(&format!("http://{address}/")).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let f = Fetcher::new(&url, 3000).with_cancel(cancel.clone());
        let o = BrowserOptions {
            timeout_ms: 5000,
            ..BrowserOptions::default()
        };
        let session = BrowserSession::new(&o, cancel.clone()).unwrap();
        let pid = session._chrome.child.id();
        let start = Instant::now();
        let rss = |pid: u32| {
            fs::read_to_string(format!("/proc/{pid}/status"))
                .ok()
                .and_then(|s| {
                    s.lines()
                        .find(|line| line.starts_with("VmRSS:"))
                        .and_then(|s| s.split_whitespace().nth(1))
                        .and_then(|s| s.parse::<u64>().ok())
                })
        };
        let initial = rss(pid);
        for index in 0..100 {
            let r = session
                .render(url.as_str(), &f, &o, cancel.clone())
                .unwrap();
            assert_eq!(r.status_code, 200);
            assert!(r.probes["axe"]["violations"].is_array());
            let mut memory = CaptureMemory::standalone().unwrap();
            let mut inspector =
                Cdp::new(&session.endpoint, &mut memory, &f, cancel.clone(), 2000).unwrap();
            let contexts = inspector
                .call("Target.getBrowserContexts", json!({}), None)
                .unwrap();
            assert_eq!(
                contexts["browserContextIds"],
                json!([]),
                "retained context after page {}",
                index + 1
            );
            if (index + 1) % 10 == 0 {
                eprintln!(
                    "lifecycle: {} pages, {}ms, browser VmRSS {:?} KiB",
                    index + 1,
                    start.elapsed().as_millis(),
                    rss(pid)
                );
            }
        }
        let final_rss = rss(pid);
        eprintln!(
            "browser lifecycle benchmark {}",
            json!({"pages":100,"elapsedMs":start.elapsed().as_millis(),"initialBrowserRssKiB":initial,"finalBrowserRssKiB":final_rss,"leakedContexts":0})
        );
        drop(session);
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
        stop.send(()).unwrap();
        server.join().unwrap();
    }
}
