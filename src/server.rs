//! Loopback-only dashboard preserving the reference HTTP contract and React UI.
use crate::{
    engine::{self, AuditOptions},
    reports,
    storage::{self, Store},
};
use anyhow::{bail, Result};
use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::any,
    Router,
};
use base64::Engine as _;
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;
use tokio_stream::{wrappers::WatchStream, StreamExt};
#[derive(Clone)]
struct App {
    store: Store,
    inner: Arc<Mutex<Session>>,
    sender: watch::Sender<Value>,
    token: String,
    port: u16,
    started: Instant,
    assets: PathBuf,
    active: Arc<AtomicBool>,
    streams: Arc<std::sync::atomic::AtomicUsize>,
}
struct Session {
    state: Value,
    result: Option<Value>,
    finished: Option<Instant>,
    cancel: Arc<AtomicBool>,
}
fn routes() -> Value {
    json!([
     {"method":"GET","path":"/api","purpose":"Route index"},
     {"method":"GET","path":"/api/info","purpose":"Build facts and capabilities"},
     {"method":"GET","path":"/api/audits","purpose":"List saved audits"},
     {"method":"GET","path":"/api/audits/:id","purpose":"Saved audit detail"},
     {"method":"DELETE","path":"/api/audits/:id","purpose":"Delete a saved audit"},
     {"method":"GET","path":"/api/audits/:id/rules/:ruleId/pages","purpose":"Per-page rule evidence"},
     {"method":"GET","path":"/api/audits/:id/export","purpose":"Download a saved report"},
     {"method":"GET","path":"/api/audits/:id/compare","purpose":"Compare audit findings"},
     {"method":"GET","path":"/api/domains","purpose":"Domain summaries"},
     {"method":"GET","path":"/api/domains/:domain/trend","purpose":"Domain score history"},
     {"method":"POST","path":"/api/runs","purpose":"Start an audit"},
     {"method":"GET","path":"/api/runs/current","purpose":"Current run state"},
     {"method":"DELETE","path":"/api/runs/current","purpose":"Cancel the current run"},
     {"method":"GET","path":"/api/runs/:runId","purpose":"Run state by identifier"},
     {"method":"GET","path":"/api/runs/:runId/result","purpose":"Retained run result"},
     {"method":"GET","path":"/api/runs/:runId/export","purpose":"Download a retained report"},
     {"method":"POST","path":"/api/runs/:runId/save","purpose":"Save an unsaved completed run"},
     {"method":"GET","path":"/api/events","purpose":"Live audit progress"}
    ])
}
fn allowed_methods(path: &str) -> Vec<String> {
    let path_parts = path.split('/').collect::<Vec<_>>();
    let mut methods = vec![];
    for route in routes().as_array().expect("static route inventory") {
        let pattern = route["path"].as_str().expect("static route path");
        let pattern_parts = pattern.split('/').collect::<Vec<_>>();
        if pattern_parts.len() == path_parts.len()
            && pattern_parts.iter().zip(&path_parts).all(|(a, b)| {
                if a.starts_with(':') {
                    !b.is_empty()
                } else {
                    a == b
                }
            })
        {
            let method = route["method"].as_str().expect("static method").to_owned();
            if !methods.contains(&method) {
                methods.push(method);
            }
        }
    }
    methods
}
async fn termination_signal() {
    #[cfg(unix)]
    {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                tokio::select! {_=tokio::signal::ctrl_c()=>{},_=signal.recv()=>{}}
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
fn idle() -> Value {
    json!({"status":"idle","runId":null,"url":null,"args":null,"phase":"starting","startedAt":null,"finishedAt":null,"crawl":null,"pages":{"completed":0,"total":0,"currentUrl":null},"firstPageAt":null,"lastPageAt":null,"categories":[],"recentRules":[],"activity":null,"auditId":null,"error":null})
}
fn fail(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        axum::Json(json!({"error":{"code":code,"message":message.into()}})),
    )
        .into_response()
}
fn good(v: Value) -> Response {
    axum::Json(v).into_response()
}
fn option_error(e: impl ToString) -> Response {
    fail(StatusCode::BAD_REQUEST, "invalid-option", e.to_string())
}
fn constant_token(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}
fn guard(app: &App, h: &HeaderMap) -> Result<(), Box<Response>> {
    let host = h.get("host").and_then(|h| h.to_str().ok()).unwrap_or("");
    let hosts = [
        format!("127.0.0.1:{}", app.port),
        format!("localhost:{}", app.port),
        format!("[::1]:{}", app.port),
    ];
    if !hosts.iter().any(|s| s == host) {
        return Err(Box::new(fail(
            StatusCode::FORBIDDEN,
            "bad-origin",
            "Invalid Host header",
        )));
    }
    if let Some(origin) = h.get("origin").and_then(|v| v.to_str().ok()) {
        if origin != "null" && !hosts.iter().any(|s| format!("http://{s}") == origin) {
            return Err(Box::new(fail(
                StatusCode::FORBIDDEN,
                "bad-origin",
                "Invalid Origin header",
            )));
        }
    }
    if h.get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v != "none" && v != "same-origin")
    {
        return Err(Box::new(fail(
            StatusCode::FORBIDDEN,
            "bad-origin",
            "Cross-site requests are refused",
        )));
    }
    if h.get("sec-fetch-dest")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| matches!(v, "iframe" | "embed" | "object" | "frame"))
    {
        return Err(Box::new(fail(
            StatusCode::FORBIDDEN,
            "bad-origin",
            "Embedding the dashboard is refused",
        )));
    }
    Ok(())
}
fn authenticated(app: &App, h: &HeaderMap) -> bool {
    let header = h.get("x-seomator-token").and_then(|v| v.to_str().ok());
    let cookie = h.get("cookie").and_then(|v| v.to_str().ok()).and_then(|v| {
        v.split(';')
            .find_map(|c| c.trim().strip_prefix("seomator_token="))
    });
    header
        .or(cookie)
        .is_some_and(|s| constant_token(s, &app.token))
}
fn secured(mut r: Response) -> Response {
    let h = r.headers_mut();
    if !h.contains_key("cache-control") {
        h.insert("cache-control", HeaderValue::from_static("no-store"));
    }
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    r
}
fn bounded(
    q: &[(String, String)],
    key: &str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, Box<Response>> {
    let Some((_, s)) = q.iter().find(|(k, _)| k == key) else {
        return Ok(default);
    };
    let n = s
        .parse::<usize>()
        .map_err(|_| option_error(format!("{key} must be an integer")))?;
    if !(min..=max).contains(&n) {
        return Err(Box::new(option_error(format!(
            "{key} must be between {min} and {max}"
        ))));
    }
    Ok(n)
}
fn field<'a>(q: &'a [(String, String)], key: &str) -> Option<&'a str> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}
fn valid_id(id: &str) -> bool {
    regex::Regex::new(r"^\d{4}-\d{2}-\d{2}-[a-z0-9]{1,12}$")
        .unwrap()
        .is_match(id)
}
fn export(result: &Value, format: &str, id: &str) -> Response {
    match reports::render(result, format) {
        Ok(text) => {
            let (ext, mime) = match format {
                "json" => ("json", "application/json"),
                "html" => ("html", "text/html; charset=utf-8"),
                "markdown" => ("md", "text/markdown; charset=utf-8"),
                "llm" => ("txt", "text/plain; charset=utf-8"),
                _ => return option_error("format must be html, markdown, json or llm"),
            };
            let mut r = ([(header::CONTENT_TYPE, mime)], text).into_response();
            r.headers_mut().insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&format!("attachment; filename=\"seo-report-{id}.{ext}\""))
                    .unwrap(),
            );
            r
        }
        Err(e) => option_error(e),
    }
}
fn notify(app: &App, state: Value) {
    app.sender.send_replace(state);
}
fn start_run(app: App, mut opts: AuditOptions) -> Result<Value, Box<Response>> {
    let categories = engine::categories();
    opts.categories
        .retain(|id| categories.iter().any(|c| c["id"] == *id));
    opts.validate().map_err(option_error)?;
    if app
        .active
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(Box::new(fail(
            StatusCode::CONFLICT,
            "run-in-progress",
            "An audit is already running",
        )));
    }
    let run_id = storage::id();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut s = idle();
    s["status"] = json!("running");
    s["runId"] = json!(run_id);
    s["url"] = json!(opts.url);
    s["args"] = serde_json::to_value(&opts).unwrap();
    s["startedAt"] = json!(engine::now());
    let initial = s.clone();
    {
        let mut session = app.inner.lock().unwrap();
        session.state = s;
        session.result = None;
        session.finished = None;
        session.cancel = cancel.clone();
    }
    notify(&app, initial.clone());
    tokio::task::spawn_blocking(move || {
        let outcome = engine::audit(&opts, cancel.clone(), |update| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let mut session = app.inner.lock().unwrap();
            if let Some(obj) = update.as_object() {
                for (k, v) in obj {
                    session.state[k] = v.clone();
                }
            }
            if session.state["firstPageAt"].is_null()
                && session.state["pages"]["completed"].as_u64().unwrap_or(0) > 0
            {
                session.state["firstPageAt"] = json!(engine::now());
            }
            notify(&app, session.state.clone());
        });
        let mut session = app.inner.lock().unwrap();
        session.finished = Some(Instant::now());
        session.state["finishedAt"] = json!(engine::now());
        session.state["phase"] = json!("done");
        if cancel.load(Ordering::Relaxed) {
            session.state["status"] = json!("cancelled");
        } else {
            match outcome {
                Ok(mut result) => {
                    result["run"]["maxPages"] = json!(opts.max_pages);
                    result["run"]["concurrency"] = json!(opts.concurrency);
                    result["run"]["enableRules"] = json!([]);
                    let saved = if opts.save {
                        app.store.save(&result, "dashboard").map(Some)
                    } else {
                        Ok(None)
                    };
                    match saved {
                        Ok(id) => {
                            session.state["status"] = json!("complete");
                            session.state["auditId"] = json!(id);
                        }
                        Err(e) => {
                            session.state["status"] = json!("complete");
                            session.state["error"] = json!({"code":"unknown","message":format!("Audit completed but saving failed: {e}")});
                        }
                    }
                    session.result = Some(result);
                }
                Err(e) => {
                    session.state["status"] = json!("error");
                    let text = e.to_string();
                    let code = if text.contains("DNS") {
                        "dns"
                    } else if text.contains("private-address") {
                        "private-address"
                    } else if text.contains("timed out") {
                        "timeout"
                    } else if text.contains("non-html") {
                        "non-html"
                    } else if text.contains("http-error") {
                        "http-error"
                    } else {
                        "unreachable"
                    };
                    session.state["error"] = json!({"code":code,"message":text});
                }
            }
        }
        notify(&app, session.state.clone());
        app.active.store(false, Ordering::SeqCst);
    });
    Ok(json!({"runId":initial["runId"],"run":initial}))
}
async fn dispatch(State(app): State<App>, req: Request) -> Response {
    let response = dispatch_inner(app, req).await;
    secured(response)
}
async fn dispatch_inner(app: App, req: Request) -> Response {
    if let Err(r) = guard(&app, req.headers()) {
        return *r;
    }
    let path = req.uri().path().to_string();
    let method = req.method().to_string();
    let query = url::form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    if path == "/api" || path.starts_with("/api/") {
        if !authenticated(&app, req.headers()) {
            return fail(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Dashboard token required",
            );
        }
        let seg = path.trim_start_matches('/').split('/').collect::<Vec<_>>();
        let allowed = allowed_methods(&path);
        if allowed.is_empty() {
            return fail(StatusCode::NOT_FOUND, "unknown-route", "Unknown API route");
        }
        if !allowed.is_empty() && !allowed.iter().any(|m| m == &method) {
            let mut r = fail(
                StatusCode::METHOD_NOT_ALLOWED,
                "method-not-allowed",
                "This method is not supported for this route",
            );
            r.headers_mut().insert(
                header::ALLOW,
                HeaderValue::from_str(&allowed.join(", ")).expect("static HTTP methods"),
            );
            return r;
        }
        if method == "GET" && path == "/api/events" {
            if app.streams.fetch_add(1, Ordering::SeqCst) >= 8 {
                app.streams.fetch_sub(1, Ordering::SeqCst);
                return fail(
                    StatusCode::TOO_MANY_REQUESTS,
                    "too-many-streams",
                    "At most 8 event streams",
                );
            }
            struct StreamGuard(Arc<std::sync::atomic::AtomicUsize>);
            impl Drop for StreamGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let counter = StreamGuard(app.streams.clone());
            let mut first = true;
            let stream = WatchStream::new(app.sender.subscribe()).map(move |state| {
                let _ = &counter;
                let name = if first {
                    first = false;
                    "snapshot"
                } else {
                    "state"
                };
                Ok::<_, Infallible>(Event::default().event(name).json_data(state).unwrap())
            });
            return Sse::new(stream)
                .keep_alive(
                    KeepAlive::new()
                        .interval(Duration::from_secs(15))
                        .text("heartbeat"),
                )
                .into_response();
        }
        if method == "GET" && path == "/api/info" {
            return good(
                json!({"name":"SEO Audit with Rust","version":env!("CARGO_PKG_VERSION"),"ruleCount":engine::registry().len(),"categoryCount":20,"categories":engine::categories(),"dbPath":app.store.path.to_string_lossy(),"capabilities":{"browserRender":false,"mobileParity":false,"simulateInteraction":false,"persistence":true,"imageSizing":false,"accessibilityEngine":false,"codeCoverage":false},"invocation":"global","uptimeSeconds":app.started.elapsed().as_secs()}),
            );
        }
        if method == "GET" && path == "/api" {
            return good(
                json!({"name":"SEO Audit with Rust","version":env!("CARGO_PKG_VERSION"),"routes":routes()}),
            );
        }
        if path == "/api/runs" && method == "POST" {
            if !req
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s.split(';').next().unwrap_or("").trim() == "application/json")
            {
                return fail(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "unsupported-media-type",
                    "Use application/json",
                );
            }
            let bytes = match to_bytes(req.into_body(), 65536).await {
                Ok(b) => b,
                Err(_) => {
                    return fail(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "payload-too-large",
                        "Run body exceeds 65536 bytes",
                    )
                }
            };
            let value: Value = match serde_json::from_slice(&bytes) {
                Ok(v) => v,
                Err(e) => return option_error(e),
            };
            let value = value
                .get("options")
                .filter(|v| v.is_object())
                .unwrap_or(&value);
            let opts: AuditOptions = match serde_json::from_value(value.clone()) {
                Ok(o) => o,
                Err(e) => return option_error(e),
            };
            return match start_run(app, opts) {
                Ok(v) => {
                    let mut r = (StatusCode::ACCEPTED, axum::Json(v)).into_response();
                    r.headers_mut().insert(
                        header::LOCATION,
                        HeaderValue::from_static("/api/runs/current"),
                    );
                    r
                }
                Err(r) => *r,
            };
        }
        if path == "/api/runs/current" {
            let mut s = app.inner.lock().unwrap();
            if method == "GET" {
                return good(
                    json!({"run":if s.state["runId"].is_null(){Value::Null}else{s.state.clone()}}),
                );
            }
            if method == "DELETE" {
                if !app.active.load(Ordering::SeqCst) {
                    return StatusCode::NO_CONTENT.into_response();
                }
                s.cancel.store(true, Ordering::SeqCst);
                s.state["status"] = json!("cancelled");
                notify(&app, s.state.clone());
                return (StatusCode::ACCEPTED, axum::Json(json!({"cancelled":true})))
                    .into_response();
            }
        }
        if seg.len() >= 3 && seg[1] == "runs" {
            let id = seg[2];
            if !valid_id(id) {
                return fail(StatusCode::BAD_REQUEST, "invalid-id", "Malformed run id");
            }
            let mut s = app.inner.lock().unwrap();
            if s.state["runId"] != id {
                return fail(StatusCode::NOT_FOUND, "not-found", "Run not found");
            }
            if seg.len() == 3 && method == "GET" {
                return good(s.state.clone());
            }
            if s.finished
                .is_some_and(|t| t.elapsed() > Duration::from_secs(900))
            {
                s.result = None;
            }
            let Some(result) = s.result.as_ref() else {
                return fail(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    "Run has no retained result",
                );
            };
            if seg.get(3) == Some(&"result") && method == "GET" {
                return good(storage::transient_detail(result.clone(), id));
            }
            if seg.get(3) == Some(&"export") && method == "GET" {
                return export(result, field(&query, "format").unwrap_or("html"), id);
            }
            if seg.get(3) == Some(&"save") && method == "POST" {
                if !s.state["auditId"].is_null() {
                    return fail(StatusCode::NOT_FOUND, "not-found", "Run already saved");
                }
                return match app.store.save(result, "dashboard") {
                    Ok(audit_id) => {
                        s.state["auditId"] = json!(audit_id);
                        let domain = url::Url::parse(s.state["url"].as_str().unwrap())
                            .unwrap()
                            .host_str()
                            .unwrap()
                            .to_string();
                        notify(&app, s.state.clone());
                        good(json!({"auditId":audit_id,"domain":domain}))
                    }
                    Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
                };
            }
        }
        if path == "/api/audits" && method == "GET" {
            let limit = match bounded(&query, "limit", 50, 1, 200) {
                Ok(v) => v,
                Err(e) => return *e,
            };
            let offset = match bounded(&query, "offset", 0, 0, 1000000) {
                Ok(v) => v,
                Err(e) => return *e,
            };
            if field(&query, "status").is_some_and(|s| s != "completed") {
                return good(json!([]));
            }
            return match app.store.list(field(&query, "domain"), limit, offset) {
                Ok(v) => good(json!(v)),
                Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
            };
        }
        if seg.len() >= 3 && seg[1] == "audits" {
            let id = seg[2];
            if !valid_id(id) {
                return fail(StatusCode::BAD_REQUEST, "invalid-id", "Malformed audit id");
            }
            let detail = match app.store.detail(id) {
                Ok(v) => v,
                Err(_) => return fail(StatusCode::NOT_FOUND, "not-found", "Audit not found"),
            };
            if seg.len() == 3 {
                if method == "GET" {
                    return good(detail);
                }
                if method == "DELETE" {
                    return match app.store.delete(id) {
                        Ok(_) => StatusCode::NO_CONTENT.into_response(),
                        Err(e) => {
                            fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
                        }
                    };
                }
            }
            if seg.get(3) == Some(&"export") && method == "GET" {
                let format = field(&query, "format").unwrap_or("html");
                if format == "json" {
                    return export(&detail, "json", id);
                }
                return export(&detail["result"], format, id);
            }
            if seg.get(3) == Some(&"compare") && method == "GET" {
                return match app.store.compare(id, field(&query, "against")) {
                    Ok(v) => good(v),
                    Err(e) => fail(StatusCode::NOT_FOUND, "not-found", e.to_string()),
                };
            }
            if seg.len() == 6 && seg[3] == "rules" && seg[5] == "pages" && method == "GET" {
                let limit = match bounded(&query, "limit", 100, 1, 200) {
                    Ok(v) => v,
                    Err(r) => return *r,
                };
                let offset = match bounded(&query, "offset", 0, 0, 1000000) {
                    Ok(v) => v,
                    Err(r) => return *r,
                };
                let raw = app.store.raw(id).unwrap();
                let rows=raw["categoryResults"].as_array().unwrap().iter().flat_map(|c|c["results"].as_array().unwrap()).filter(|r|r["ruleId"]==seg[4]).map(|r|json!({"pageUrl":r["details"]["pageUrl"],"status":r["status"],"score":r["score"],"message":r["message"],"notMeasured":r["status"]=="not-measured"})).collect::<Vec<_>>();
                return good(
                    json!({"total":rows.len(),"pages":rows.into_iter().skip(offset).take(limit).collect::<Vec<_>>()}),
                );
            }
        }
        if path == "/api/domains" && method == "GET" {
            return match app.store.domains() {
                Ok(v) => good(json!(v)),
                Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
            };
        }
        if seg.len() == 4 && seg[1] == "domains" && seg[3] == "trend" && method == "GET" {
            let limit = match bounded(&query, "limit", 10, 1, 100) {
                Ok(v) => v,
                Err(r) => return *r,
            };
            return match app.store.trend(seg[2], limit) {
                Ok(v) => good(json!(v)),
                Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
            };
        }
        return fail(StatusCode::NOT_FOUND, "unknown-route", "Unknown API route");
    }
    if method != "GET" && method != "HEAD" {
        return fail(
            StatusCode::METHOD_NOT_ALLOWED,
            "method-not-allowed",
            "Static assets require GET or HEAD",
        );
    }
    let lower = path.to_lowercase();
    if lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
        || lower.contains("%00")
        || path.contains('\\')
        || path.split('/').any(|p| p == "..")
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let relative = path.trim_start_matches('/');
    let file = app.assets.join(relative);
    let file = if file.is_file() {
        file
    } else if std::path::Path::new(relative).extension().is_none() {
        app.assets.join("index.html")
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let data =
        match tokio::fs::read(&file).await {
            Ok(b) => b,
            Err(_) => return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Dashboard assets missing; run npm ci --prefix web && npm run build --prefix web",
            )
                .into_response(),
        };
    let mime = match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "application/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    let mut r = Response::new(if method == "HEAD" {
        Body::empty()
    } else {
        Body::from(data)
    });
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    let is_index = file.file_name().is_some_and(|name| name == "index.html");
    let hashed = regex::Regex::new(r"-[A-Za-z0-9_-]{8,}\.[^.]+$")
        .expect("static asset hash expression")
        .is_match(
            file.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(""),
        );
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if is_index {
            "no-store"
        } else if hashed {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    if file.file_name().is_some_and(|n| n == "index.html") {
        r.headers_mut().insert(
            header::SET_COOKIE,
            HeaderValue::from_str(&format!(
                "seomator_token={}; HttpOnly; SameSite=Strict; Path=/",
                app.token
            ))
            .unwrap(),
        );
        r.headers_mut()
            .insert("x-frame-options", HeaderValue::from_static("DENY"));
        r.headers_mut().insert("content-security-policy",HeaderValue::from_static("default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'"));
    }
    r
}
pub async fn serve(port: u16, no_open: bool) -> Result<()> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web/dist");
    if !assets.join("index.html").is_file() {
        bail!("Dashboard assets missing; run npm ci --prefix web && npm run build --prefix web");
    }
    let store = Store::open()?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
    let (sender, _) = watch::channel(idle());
    let app = App {
        store,
        inner: Arc::new(Mutex::new(Session {
            state: idle(),
            result: None,
            finished: None,
            cancel: Arc::new(AtomicBool::new(false)),
        })),
        sender,
        token: token.clone(),
        port,
        started: Instant::now(),
        assets,
        active: Arc::new(AtomicBool::new(false)),
        streams: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    };
    let file = storage::home().join("serve.json");
    let content = serde_json::to_vec_pretty(
        &json!({"port":port,"token":token,"pid":std::process::id(),"startedAt":engine::now()}),
    )?;
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut handle = opts.open(&file)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            handle.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        handle.write_all(&content)?;
    }
    println!("SEO Audit with Rust — http://127.0.0.1:{port}");
    if !no_open && std::env::var("BROWSER").unwrap_or_default() != "none" {
        let url = format!("http://127.0.0.1:{port}");
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&url).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open")
            .arg(&url)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn();
    }
    let shutdown_app = app.clone();
    let shutdown_file = file.clone();
    let outcome = axum::serve(
        listener,
        Router::new().fallback(any(dispatch)).with_state(app),
    )
    .with_graceful_shutdown(async move {
        termination_signal().await;
        shutdown_app
            .inner
            .lock()
            .unwrap()
            .cancel
            .store(true, Ordering::Relaxed);
        let _ = std::fs::remove_file(&shutdown_file);
        tokio::spawn(async move {
            termination_signal().await;
            let _ = std::fs::remove_file(shutdown_file);
            std::process::exit(130);
        });
    })
    .await;
    let _ = std::fs::remove_file(file);
    outcome?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokens_and_ids() {
        assert!(constant_token("abc", "abc"));
        assert!(!constant_token("abc", "abd"));
        assert!(!constant_token("abc", "ab"));
        assert!(valid_id("2026-11-23-ab123"));
        assert!(!valid_id("../../secret"));
    }
}

#[cfg(test)]
mod contract_regressions {
    use super::*;
    #[test]
    fn inventory_covers_the_dashboard_workflow_and_methods() {
        assert_eq!(routes().as_array().unwrap().len(), 18);
        for (path, method) in [
            ("/api/runs", "POST"),
            ("/api/runs/current", "DELETE"),
            ("/api/runs/2026-11-23-abc/result", "GET"),
            ("/api/runs/2026-11-23-abc/save", "POST"),
            (
                "/api/audits/2026-11-23-abc/rules/core-title-present/pages",
                "GET",
            ),
            ("/api/audits/2026-11-23-abc/export", "GET"),
            ("/api/domains/example.com/trend", "GET"),
        ] {
            assert!(
                allowed_methods(path).iter().any(|m| m == method),
                "{method} {path}"
            );
        }
        assert!(!allowed_methods("/api/runs/current").contains(&"POST".into()));
        assert!(allowed_methods("/api/audits/2026-11-23-abc/export/extra").is_empty());
    }
    #[test]
    fn launch_token_has_reference_base64url_shape() {
        let token =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        assert_eq!(token.len(), 43);
        assert!(token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    }
}
