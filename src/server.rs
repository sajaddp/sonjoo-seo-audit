//! Loopback-only audit dashboard and HTTP API.
mod crux;
mod prompts;
mod providers;
use crate::{
    desktop::{self, DESKTOP_CONNECTION_FILE, DESKTOP_STOP_PATH},
    engine::{self, AuditOptions},
    explorer::architecture::{Architecture, Query as ArchitectureQuery},
    explorer::evidence::search_console,
    profiles, reports, schedule,
    storage::{self, Store},
    validation::{PrepareError, Prepared, Target},
};
use anyhow::Result;
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{FromRequest, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, Sse},
    },
    routing::any,
};
use base64::Engine as _;
use futures_util::{Stream, StreamExt};
use reports::professional::{self, ExportInventory, ExportReport, pdf::Branding};
use reports::url_detail::{self, Findings, Inventory, Section};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    convert::Infallible,
    fs::File,
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, mpsc, watch};
use tokio_util::io::ReaderStream;
struct StreamLease {
    count: Arc<std::sync::atomic::AtomicUsize>,
    released: AtomicBool,
}
impl StreamLease {
    fn release(&self) {
        if !self.released.swap(true, Ordering::SeqCst) {
            self.count.fetch_sub(1, Ordering::SeqCst);
        }
    }
}
struct EventStream {
    receiver: mpsc::Receiver<Result<Event, Infallible>>,
    producer: tokio::task::JoinHandle<()>,
    lease: Arc<StreamLease>,
}
impl Stream for EventStream {
    type Item = Result<Event, Infallible>;
    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.receiver.poll_recv(cx)
    }
}
impl Drop for EventStream {
    fn drop(&mut self) {
        self.producer.abort();
        self.lease.release();
    }
}
fn event_stream(app: &App, heartbeat: Duration) -> EventStream {
    let (sender, receiver) = mpsc::channel(8);
    let mut states = app.sender.subscribe();
    let mut shutdown = app.stream_shutdown.subscribe();
    let lease = Arc::new(StreamLease {
        count: app.streams.clone(),
        released: AtomicBool::new(false),
    });
    let producer_lease = lease.clone();
    let snapshot = Event::default()
        .event("snapshot")
        .json_data(&*states.borrow_and_update())
        .unwrap();
    let _ = sender.try_send(Ok(snapshot));
    let producer = tokio::spawn(async move {
        let mut interval =
            tokio::time::interval_at(tokio::time::Instant::now() + heartbeat, heartbeat);
        let mut missed = 0;
        loop {
            tokio::select! {
                _ = sender.closed() => break,
                _ = shutdown.changed() => break,
                changed = states.changed() => {
                    if changed.is_err() || sender.is_closed() {
                        break;
                    }
                    let event = Event::default().event("state")
                        .json_data(&*states.borrow_and_update()).unwrap();
                    let _ = sender.try_send(Ok(event));
                }
                _ = interval.tick() => {
                    let heartbeat = Event::default().event("heartbeat").data("{}");
                    match sender.try_send(Ok(heartbeat)) {
                        Ok(()) => missed = 0,
                        Err(mpsc::error::TrySendError::Closed(_)) => break,
                        Err(mpsc::error::TrySendError::Full(_)) => {
                            missed += 1;
                            if missed >= 3 {
                                break;
                            }
                        }
                    }
                }
            }
        }
        producer_lease.release();
    });
    EventStream {
        receiver,
        producer,
        lease,
    }
}
#[derive(Clone)]
struct App {
    store: Store,
    inner: Arc<Mutex<Session>>,
    sender: watch::Sender<Value>,
    token: String,
    port: u16,
    started: Instant,
    active: Arc<AtomicBool>,
    streams: Arc<std::sync::atomic::AtomicUsize>,
    export_slots: Arc<Semaphore>,
    html_slots: Arc<Semaphore>,
    json_slots: Arc<Semaphore>,
    pdf_slot: Arc<Semaphore>,
    extraction_preview_slots: Arc<Semaphore>,
    picker_samples: PickerSamples,
    architecture: Arc<Mutex<Option<CachedArchitecture>>>,
    ai: Arc<tokio::sync::Mutex<prompts::Session>>,
    analytics: Arc<tokio::sync::Mutex<search_console::Session>>,
    sheets: Arc<tokio::sync::Mutex<search_console::Session>>,
    sheet_preview: Arc<tokio::sync::Mutex<Option<crate::sheets::Preview>>>,
    search_console: Arc<tokio::sync::Mutex<search_console::Session>>,
    stream_shutdown: watch::Sender<bool>,
    verbose: bool,
    desktop: bool,
}
struct Session {
    state: Value,
    result: Option<RetainedReport>,
    finished: Option<Instant>,
    cancel: Arc<AtomicBool>,
}

#[derive(PartialEq, Eq)]
enum ArchitectureKey {
    Saved(String),
    Retained(String),
}

struct CachedArchitecture {
    key: ArchitectureKey,
    graph: Arc<Architecture>,
}
impl Session {
    fn temporary_id(&self) -> Option<&str> {
        match &self.result {
            None | Some(RetainedReport::Saved(_)) => None,
            Some(_) => self.state["runId"].as_str(),
        }
    }

    fn expire_result(&mut self) {
        if self
            .finished
            .is_some_and(|t| t.elapsed() > Duration::from_secs(900))
        {
            self.result = None;
        }
    }
}

#[derive(Clone)]
enum RetainedReport {
    Saved(String),
    Spooled(Arc<engine::SpooledAudit>),
    Temporary(Arc<Mutex<File>>),
    #[cfg(test)]
    InMemory(Arc<Value>),
}

fn report_file(write: impl FnOnce(&mut BufWriter<&mut File>) -> Result<()>) -> Result<File> {
    let mut file = tempfile::tempfile()?;
    let mut writer = BufWriter::new(&mut file);
    write(&mut writer)?;
    writer.flush()?;
    drop(writer);
    file.rewind()?;
    Ok(file)
}

// Readers have independent positions while the raw report stays in an anonymous file.
fn retained_reader(file: &Mutex<File>) -> impl Read + '_ {
    struct Reader<'a> {
        file: &'a Mutex<File>,
        offset: u64,
    }
    impl Read for Reader<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut file = self
                .file
                .lock()
                .map_err(|_| io::Error::other("Retained report is unavailable"))?;
            file.seek(SeekFrom::Start(self.offset))?;
            let bytes = file.read(buffer)?;
            self.offset += bytes as u64;
            Ok(bytes)
        }
    }
    BufReader::new(Reader { file, offset: 0 })
}

impl RetainedReport {
    fn architecture(&self, store: &Store) -> Result<Option<Architecture>> {
        match self {
            Self::Saved(id) => store.crawl_architecture(id),
            Self::Spooled(report) => Architecture::from_spooled(report),
            Self::Temporary(file) => Architecture::read(retained_reader(file)),
            #[cfg(test)]
            Self::InMemory(report) => Architecture::from_value(report),
        }
    }

    #[cfg(test)]
    fn unsaved(result: Value) -> Self {
        match report_file(|writer| Ok(serde_json::to_writer(writer, &result)?)) {
            Ok(file) => Self::Temporary(Arc::new(Mutex::new(file))),
            Err(_) => Self::InMemory(Arc::new(result)),
        }
    }

    fn write_text(&self, store: &Store, format: &str, out: &mut dyn Write) -> Result<()> {
        const LIMIT: usize = 150;
        match self {
            Self::Saved(id) => store.write_text_report(id, format, LIMIT, out),
            Self::Spooled(report) => reports::write_spooled_text_report(report, format, LIMIT, out),
            Self::Temporary(file) => {
                reports::write_archived_text_report(retained_reader(file), format, LIMIT, out)
            }
            #[cfg(test)]
            Self::InMemory(report) => Ok(out.write_all(
                reports::render_stored_text_report((**report).clone(), format, LIMIT)?.as_bytes(),
            )?),
        }
    }

    fn write_html(&self, store: &Store, writer: &mut impl Write) -> Result<()> {
        let render = |input: &mut dyn Read| reports::write_archived_html_report(input, writer);
        let done = match self {
            Self::Saved(id) => store.read_agent_report(id, render)?,
            Self::Temporary(file) => {
                reports::write_archived_html_report(retained_reader(file), writer)?
            }
            Self::Spooled(report) => {
                let mut header = report.header.clone();
                header["reportSummary"] = report.report_summary.clone();
                return reports::write_spooled_html(report, &header, writer, false);
            }
            #[cfg(test)]
            Self::InMemory(report) => {
                return reports::write_html_report(&mut (**report).clone(), writer);
            }
        };
        if !done {
            let normalized = match self {
                Self::Saved(id) => {
                    store.read_agent_report(id, |reader| reports::normalize::archive(reader))?
                }
                Self::Temporary(file) => reports::normalize::archive(retained_reader(file))?,
                _ => unreachable!(),
            };
            anyhow::ensure!(
                reports::write_archived_html_report(normalized, writer)?,
                "Missing HTML report categories"
            );
        }
        Ok(())
    }

    fn write_detail(
        &self,
        store: &Store,
        id: &str,
        state: &Value,
        out: &mut dyn Write,
    ) -> Result<()> {
        match self {
            Self::Saved(audit_id) => store.read_agent_report(audit_id, |reader| {
                storage::write_transient_archive(reader, id, state, out)
            }),
            Self::Spooled(report) => storage::write_transient_spool(report, id, state, out),
            Self::Temporary(file) => {
                storage::write_transient_archive(retained_reader(file), id, state, out)
            }
            #[cfg(test)]
            Self::InMemory(report) => Ok(serde_json::to_writer(
                out,
                &storage::transient_detail_with_state((**report).clone(), id, state),
            )?),
        }
    }

    fn write_json(&self, store: &Store, writer: &mut dyn Write) -> Result<()> {
        match self {
            Self::Saved(id) => {
                store.read_agent_report(id, |reader| reports::download::write_raw(reader, writer))
            }
            Self::Temporary(file) => reports::download::write_raw(retained_reader(file), writer),
            Self::Spooled(report) => reports::write_spooled_audit(report, writer),
            #[cfg(test)]
            Self::InMemory(result) => reports::write_audit_json(&mut (**result).clone(), writer),
        }
    }

    fn save(&self, store: &Store) -> Result<String> {
        let header = match self {
            Self::Spooled(report) => &report.header,
            #[cfg(test)]
            Self::InMemory(report) => report.as_ref(),
            _ => anyhow::bail!("This run has already been saved"),
        };
        let source = if header["extras"]["fixValidation"].is_object() {
            "validation"
        } else {
            "dashboard"
        };
        let config = header["run"]["effectiveConfig"]
            .as_object()
            .map(|_| &header["run"]["effectiveConfig"]);
        match self {
            Self::Spooled(report) => store.save_spooled_with(report, source, None, config),
            #[cfg(test)]
            Self::InMemory(_) => store.save_with(header, source, None, config),
            _ => unreachable!(),
        }
    }

    fn search_results(&self, store: &Store) -> Result<Value> {
        match self {
            Self::Saved(id) => search_console::saved_results(store, id),
            Self::Spooled(report) => Ok(report
                .search_console
                .as_ref()
                .map_or_else(|| json!({}), |snapshot| snapshot.results())),
            _ => Ok(json!({})),
        }
    }

    fn search_repairs(&self, store: &Store, cancelled: &dyn Fn() -> bool) -> Result<Value> {
        use std::collections::{BTreeMap, HashMap};
        let mut data = self.search_results(store)?;
        if let Some(queries) = data
            .get_mut("performance")
            .and_then(|p| p.get_mut("queries"))
            .and_then(Value::as_object_mut)
        {
            queries.retain(|key, _| matches!(key.as_str(), "byQuery" | "truncated"));
        }
        let Some(rows) = data["performance"]["rows"].as_array() else {
            return Ok(data);
        };
        let matched: HashMap<_, _> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row[0] == "matched")
            .filter_map(|(i, row)| Some((row[1].as_str()?, i)))
            .collect();
        // Keep only indices into this exact batch. Never estimate from sample pages.
        let mut rules = BTreeMap::<String, Vec<usize>>::new();
        let complete = self.visit_findings(store, &mut |row| {
            anyhow::ensure!(!cancelled(), "Search analysis cancelled.");
            if reports::summary::repair_roles(row).1
                && reports::summary::target_scope(row).is_none()
                && let Some(url) = row["details"]["pageUrl"].as_str()
                && let Some(&index) = matched.get(url)
                && let Some(rule) = row["ruleId"].as_str()
            {
                rules.entry(rule.into()).or_default().push(index);
            }
            Ok(())
        })?;
        if complete {
            data["performance"]["repairs"] = json!(rules);
        }
        Ok(data)
    }

    fn visit_findings(
        &self,
        store: &Store,
        visit: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<bool> {
        let mut read = |input: &mut dyn Read| -> Result<bool> {
            let header = reports::agent::read_finding_rows(input, &mut |_, row| visit(row))?;
            Ok(header["coverage"]["detail"] != "aggregated")
        };
        match self {
            Self::Saved(id) => store.read_agent_report(id, read),
            Self::Temporary(file) => read(&mut retained_reader(file)),
            Self::Spooled(report) => {
                if report.header["coverage"]["detail"] == "aggregated" {
                    return Ok(false);
                }
                for index in 0..report.header["categoryResults"]
                    .as_array()
                    .map_or(0, Vec::len)
                {
                    let mut rows = report.rows(index)?;
                    while let Some(row) = rows.next_compact()? {
                        visit(&row)?;
                    }
                }
                Ok(true)
            }
            #[cfg(test)]
            Self::InMemory(report) => read(&mut serde_json::to_vec(report)?.as_slice()),
        }
    }

    fn inventory_source(
        &self,
        store: &Store,
        links: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<crate::explorer::Source<'_>>> {
        use crate::explorer::{Source, SourceRows};
        match self {
            Self::Saved(id) => store.inventory_source_until(id, links, cancelled),
            Self::Temporary(file) => Source::archived(retained_reader(file), links, cancelled),
            #[cfg(test)]
            Self::InMemory(report) => Ok(Source::borrowed(&report["extras"]["crawlIndex"])),
            Self::Spooled(report) => Ok(match &report.inventory {
                Some(index) => Some(Source {
                    header: index.header.clone(),
                    run: Value::Null,
                    rows: SourceRows::Staged(index, &report.budget),
                }),
                None => Source::borrowed(&report.header["extras"]["crawlIndex"]),
            }),
        }
    }

    fn crawl_url_detail(
        &self,
        store: &Store,
        request: url_detail::Request<'_>,
    ) -> Result<(Inventory, Findings)> {
        match self {
            Self::Saved(id) => store.crawl_url_detail(id, request),
            Self::Spooled(report) => {
                let inventory = match &report.inventory {
                    Some(index) => index.url_detail(request)?,
                    None => Inventory::from_value(&report.header["extras"]["crawlIndex"], request),
                };
                let findings = if inventory.row.is_some() && request.wants(Section::Findings) {
                    Findings::from_spooled(report, request)?
                } else {
                    Findings::default()
                };
                Ok((inventory, findings))
            }
            Self::Temporary(file) => {
                let result = url_detail::read(retained_reader(file), request, true)?;
                let findings = match result.findings.next_page(request) {
                    Some(window) if result.inventory.row.is_some() => {
                        url_detail::read_page(retained_reader(file), request, window)?
                    }
                    _ => result.findings,
                };
                Ok((result.inventory, findings))
            }
            #[cfg(test)]
            Self::InMemory(report) => {
                let inventory = Inventory::from_value(&report["extras"]["crawlIndex"], request);
                let findings = if inventory.row.is_some() && request.wants(Section::Findings) {
                    Findings::from_value(report, request)
                } else {
                    Findings::default()
                };
                Ok((inventory, findings))
            }
        }
    }

    fn professional(
        &self,
        store: &Store,
        rule: Option<&str>,
        inventory: ExportInventory<'_>,
    ) -> Result<ExportReport> {
        match self {
            Self::Saved(id) => store.professional_report(id, rule, inventory),
            Self::Spooled(report) => {
                let source = self.inventory_source(store, false, &|| false)?;
                ExportReport::spooled(report, rule, inventory, source.as_ref())
            }
            Self::Temporary(file) => ExportReport::read(retained_reader(file), rule, inventory),
            #[cfg(test)]
            Self::InMemory(report) => ExportReport::from_value(report, rule, inventory),
        }
    }
}

fn routes() -> Value {
    let mut routes = json!([
     {"method":"GET","path":"/api","purpose":"This route index"},
     {"method":"GET","path":"/api/info","purpose":"Build facts: version, rule and category counts, capabilities, database path"},
     {"method":"GET","path":"/api/rules","purpose":"Rule identifiers and names for configuration"},
     {"method":"POST","path":"/api/database/clear","purpose":"Clear the local audit database with confirm=true"},
     {"method":"GET","path":"/api/audits","purpose":"List stored audits, newest first"},
     {"method":"GET","path":"/api/audits/:id","purpose":"One stored audit, aggregated to one row per rule, or its first three repairs with ?view=priorities"},
     {"method":"GET","path":"/api/audits/:id/validation","purpose":"List saved fix validations or preview a rule or URL recheck"},
     {"method":"POST","path":"/api/audits/:id/validation","purpose":"Start a scoped fix validation against a saved audit"},
     {"method":"DELETE","path":"/api/audits/:id","purpose":"Delete one stored audit and everything under it"},
     {"method":"GET","path":"/api/audits/:id/rules/:ruleId/pages","purpose":"Every page one rule ran on, for the per-rule drill-down"},
     {"method":"GET","path":"/api/audits/:id/export","purpose":"Download an audit or recorded issue as XLSX or PDF, or a full audit in client HTML and other formats"},
     {"method":"POST","path":"/api/audits/:id/export","purpose":"Download a branded HTML or PDF report or preview a saved audit for Google Sheets"},
     {"method":"GET","path":"/api/audits/:id/crawl","purpose":"Filter crawl URLs, inspect links, export CSV, or compare against another saved crawl"},
     {"method":"POST","path":"/api/audits/:id/crawl","purpose":"Review selected text with a local site dictionary and editorial exclusions"},
     {"method":"GET","path":"/api/audits/:id/captures","purpose":"Inspect or export private crawl captures"},
     {"method":"DELETE","path":"/api/audits/:id/captures","purpose":"Delete private captures for this audit"},
     {"method":"GET","path":"/api/audits/:id/evidence","purpose":"Filter, compare or export local URL evidence for a saved crawl"},
     {"method":"POST","path":"/api/search-console","purpose":"Manage the read-only Search Console connection"},
     {"method":"GET","path":"/api/runs/:runId/search-console","purpose":"Read Search Console results for the retained run"},
     {"method":"GET","path":"/api/audits/:id/search-console","purpose":"Read Search Console results for the saved audit"},
     {"method":"POST","path":"/api/audits/:id/search-console","purpose":"Connect read-only Google Search Console and save optional URL evidence"},
     {"method":"POST","path":"/api/audits/:id/evidence","purpose":"Join local CSV or URL list evidence to a saved crawl"},
     {"method":"GET","path":"/api/audits/:id/crawl-metrics","purpose":"Read up to ten same-site crawl summaries ending at this saved audit"},
     {"method":"GET","path":"/api/audits/:id/compare","purpose":"Compare an audit with the one before it, or with ?against=<id>"},
     {"method":"GET","path":"/api/domains","purpose":"One row per audited domain: latest score, movement, sparkline"},
     {"method":"GET","path":"/api/domains/:domain/trend","purpose":"A domain's score history, oldest first"},
     {"method":"POST","path":"/api/sheets","purpose":"Manage Google Sheets access or confirm creation from a local workbook preview"},
     {"method":"POST","path":"/api/project-notes","purpose":"Read or update a site checklist or URL target locally"},
     {"method":"POST","path":"/api/crux","purpose":"Request optional field observations from Google CrUX"},
     {"method":"POST","path":"/api/draft","purpose":"Analyze unsaved draft text locally"},
     {"method":"POST","path":"/api/measurements","purpose":"Request optional external or local measurements"},
     {"method":"POST","path":"/api/landing-pages/preview","purpose":"Normalize landing URLs with the saved crawl filters without fetching them"},
     {"method":"POST","path":"/api/markup","purpose":"Validate proposed JSON-LD"},
     {"method":"POST","path":"/api/logs","purpose":"Import access logs, manage log projects or inspect crawler activity"},
     {"method":"POST","path":"/api/robots/compare","purpose":"Compare local robots.txt policies without fetching a URL"},
     {"method":"POST","path":"/api/extraction/preview","purpose":"Test an extraction rule on sample HTML or a same-origin URL"},
     {"method":"GET","path":"/api/profiles","purpose":"List saved crawl profiles, optionally for an exact site URL"},
     {"method":"POST","path":"/api/profiles","purpose":"Save a named crawl profile for a website"},
     {"method":"GET","path":"/api/profiles/:id","purpose":"Read a saved crawl profile"},
     {"method":"PATCH","path":"/api/profiles/:id","purpose":"Replace the settings of a saved crawl profile"},
     {"method":"DELETE","path":"/api/profiles/:id","purpose":"Remove a saved crawl profile"},
     {"method":"GET","path":"/api/schedules","purpose":"List local crawl schedules and recent outcomes"},
     {"method":"POST","path":"/api/schedules","purpose":"Schedule a saved site's crawl, daily or weekly"},
     {"method":"PATCH","path":"/api/schedules/:scheduleId","purpose":"Pause, resume or change a saved crawl schedule's cadence"},
     {"method":"POST","path":"/api/runs","purpose":"Start an audit; 409 when one is already running"},
     {"method":"GET","path":"/api/runs/current","purpose":"The run in progress, or null"},
     {"method":"DELETE","path":"/api/runs/current","purpose":"Cancel the run in progress"},
     {"method":"GET","path":"/api/runs/:runId","purpose":"The state of a run, current or just finished"},
     {"method":"GET","path":"/api/runs/:runId/result","purpose":"A finished run's detail from memory, for a result that was not saved"},
     {"method":"GET","path":"/api/runs/:runId/rules/:ruleId/pages","purpose":"Every page one rule ran on in a retained report"},
     {"method":"GET","path":"/api/runs/:runId/export","purpose":"Download a retained audit or issue, including client HTML, XLSX and PDF"},
     {"method":"POST","path":"/api/runs/:runId/export","purpose":"Download a branded HTML or PDF report or preview a retained audit for Google Sheets"},
     {"method":"GET","path":"/api/runs/:runId/crawl","purpose":"Inspect or export the crawl from a retained run"},
     {"method":"POST","path":"/api/runs/:runId/crawl","purpose":"Review selected text with a local site dictionary and editorial exclusions"},
     {"method":"POST","path":"/api/runs/:runId/save","purpose":"Store a finished run that could not be saved the first time"},
     {"method":"GET","path":"/api/events","purpose":"Live run progress as Server-Sent Events"}
    ]);
    routes.as_array_mut().unwrap().sort_by(|a, b| {
        a["path"]
            .as_str()
            .cmp(&b["path"].as_str())
            .then_with(|| a["method"].as_str().cmp(&b["method"].as_str()))
    });
    routes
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
fn detail_body(file: File) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file))),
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
fn workbench_title(path: &str) -> Option<&'static str> {
    match path {
        "/" => Some("Home"),
        "/run" => Some("New audit"),
        "/sites" => Some("Sites"),
        "/history" => Some("Reports"),
        "/schedules" => Some("Schedules"),
        "/activity" => Some("Activity"),
        "/logs" => Some("Log analysis"),
        "/tools" => Some("SEO tools"),
        "/tools/utm" => Some("UTM link builder"),
        "/tools/draft" => Some("Draft content analysis"),
        "/tools/keyword-gaps" => Some("Competitor keyword gaps"),
        "/settings" => Some("Settings"),
        "/donate" => Some("Support Sonjoo"),
        _ => {
            let mut segments = path.trim_start_matches('/').split('/');
            match (segments.next(), segments.next(), segments.next()) {
                (Some("audits" | "runs"), Some(id), None) if valid_id(id) => Some("Audit report"),
                _ => None,
            }
        }
    }
}

fn guard(app: &App, req: &Request) -> Result<(), Box<Response>> {
    let h = req.headers();
    let hosts = ["127.0.0.1", "localhost", "[::1]", "::1"];
    let host = h.get("host").and_then(|v| v.to_str().ok()).unwrap_or("");
    let suffix = regex::Regex::new(r":\d+$").unwrap();
    let hostname = suffix.replace(host, "");
    let details = if !hosts.contains(&hostname.as_ref()) {
        Some(json!({"rejectedHost":host,"allowedHosts":hosts}))
    } else if suffix.is_match(host) && !host.ends_with(&format!(":{}", app.port)) {
        Some(json!({"rejectedHost":host,"expectedPort":app.port}))
    } else if let Some(origin) = h
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .filter(|v| *v != "null")
    {
        let allowed = hosts
            .iter()
            .map(|h| format!("http://{h}:{}", app.port))
            .collect::<Vec<_>>();
        (!allowed.iter().any(|v| v == origin))
            .then(|| json!({"rejectedOrigin":origin,"allowedOrigins":allowed}))
    } else {
        None
    };
    let details = details.or_else(|| {
        let site = h.get("sec-fetch-site")?.to_str().ok()?;
        // External links can open the dashboard shell in a top-level tab.
        // API calls, assets and embedded documents still require local requests.
        let navigation = matches!(site, "cross-site" | "same-site")
            && req.method() == "GET"
            && h.get("sec-fetch-mode").is_some_and(|v| v == "navigate")
            && h.get("sec-fetch-dest").is_some_and(|v| v == "document")
            && workbench_title(req.uri().path()).is_some();
        (!matches!(site, "same-origin" | "none") && !navigation)
            .then(|| json!({"rejectedSecFetchSite":site}))
    });
    if let Some(details) = details {
        return Err(Box::new(api_error(
            StatusCode::FORBIDDEN,
            "bad-origin",
            "This request did not come from the local dashboard.",
            Some("The dashboard only answers same-origin requests from 127.0.0.1."),
            Some(details),
        )));
    }
    if h.get("sec-fetch-dest")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| matches!(v, "iframe" | "embed" | "object" | "frame"))
    {
        return Err(Box::new(api_error(
            StatusCode::FORBIDDEN,
            "bad-origin",
            "This request did not come from the local dashboard.",
            Some("The dashboard only answers same-origin requests from 127.0.0.1."),
            None,
        )));
    }
    Ok(())
}
fn authenticated(app: &App, h: &HeaderMap) -> bool {
    let header = h
        .get("x-sonjoo-token")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty());
    let cookie = h.get("cookie").and_then(|v| v.to_str().ok()).and_then(|v| {
        v.split(';')
            .find_map(|cookie| cookie.trim().strip_prefix("sonjoo_token="))
    });
    header
        .or(cookie)
        .is_some_and(|s| constant_token(s, &app.token))
}
fn secured(mut r: Response) -> Response {
    let h = r.headers_mut();
    if h.get(header::CONTENT_TYPE)
        .is_some_and(|v| v == "application/json")
    {
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
    }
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
fn api_error(
    status: StatusCode,
    code: &str,
    message: impl Into<String>,
    hint: Option<&str>,
    details: Option<Value>,
) -> Response {
    let mut error = json!({"code":code,"message":message.into()});
    if let Some(h) = hint {
        error["hint"] = json!(h)
    }
    if let Some(d) = details {
        error["details"] = d
    }
    (status, axum::Json(json!({"error":error}))).into_response()
}
mod request;
use request::*;

struct DashboardRun {
    review: Option<prompts::automatic::Automatic>,
    search_console: Option<search_console::Snapshot>,
    options: AuditOptions,
    config: Value,
    site_profile: Option<Value>,
    replayed_from: Option<String>,
    scheduled: Option<i64>,
    validation: Option<Prepared>,
}

impl DashboardRun {
    fn new(options: AuditOptions, config: Value) -> Self {
        Self {
            options,
            config,
            review: None,
            search_console: None,
            site_profile: None,
            replayed_from: None,
            scheduled: None,
            validation: None,
        }
    }
}

fn valid_id(id: &str) -> bool {
    regex::Regex::new(r"^\d{4}-\d{2}-\d{2}-[a-z0-9]{1,12}$")
        .unwrap()
        .is_match(id)
}
fn json_file_body(file: File, length: u64) -> (Body, Option<u64>) {
    let chunks = ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024);
    (Body::from_stream(chunks), Some(length))
}

fn retained_gzip_file(source: RetainedReport, store: &Store) -> Result<(File, u64)> {
    let file = report_file(|writer| {
        reports::write_gzip_json(writer, |output| source.write_json(store, output))
    })?;
    let length = file.metadata()?.len();
    Ok((file, length))
}

async fn retained_json_download(app: &App, id: &str, source: RetainedReport) -> Response {
    let Ok(preparation) = app.json_slots.clone().acquire_owned().await else {
        return option_error("The JSON export could not be prepared.");
    };
    let store = app.store.clone();
    let attempt = tokio::task::spawn_blocking(move || {
        let _preparation = preparation;
        let file = report_file(|out| source.write_json(&store, out))?;
        let length = file.metadata()?.len();
        Ok::<_, anyhow::Error>(json_file_body(file, length))
    })
    .await;
    match attempt {
        Ok(Ok(download)) => export_attachment(download, "application/octet-stream", "json", id),
        Ok(Err(error))
            if error.is::<serde_json::Error>()
                || matches!(
                    error.downcast_ref::<rusqlite::Error>(),
                    Some(rusqlite::Error::QueryReturnedNoRows)
                ) =>
        {
            fail(
                StatusCode::NOT_FOUND,
                "not-found",
                format!("The result of run {id} was not found."),
            )
        }
        Ok(Err(error)) => option_error(error),
        Err(_) => option_error("The JSON export could not be prepared."),
    }
}

async fn html_download(app: &App, id: &str, source: RetainedReport, retained: bool) -> Response {
    // Queue instead of changing the legacy HTML route's status under load.
    let Ok(permit) = app.html_slots.clone().acquire_owned().await else {
        return option_error("The HTML export could not be prepared.");
    };
    let store = app.store.clone();
    match tokio::task::spawn_blocking(move || {
        if !retained && let RetainedReport::Saved(id) = &source {
            store
                .check_report_history(id)
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
        }
        let mut file = tempfile::tempfile()?;
        {
            let mut writer = BufWriter::with_capacity(64 * 1024, &mut file);
            source.write_html(&store, &mut writer)?;
            writer.flush()?;
        }
        let length = file.stream_position()?;
        file.rewind()?;
        Ok::<_, anyhow::Error>((file, length, permit))
    })
    .await
    {
        Ok(Ok((file, length, permit))) => {
            let stream = ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024)
                .map(move |chunk| {
                    let _lease = &permit;
                    chunk
                });
            export_attachment(
                (Body::from_stream(stream), Some(length)),
                if retained {
                    "application/octet-stream"
                } else {
                    "text/html; charset=utf-8"
                },
                "html",
                id,
            )
        }
        Ok(Err(error))
            if error.is::<reports::ArchiveReadError>()
                || error.is::<rusqlite::types::FromSqlError>()
                || matches!(
                    error.downcast_ref::<rusqlite::Error>(),
                    Some(
                        rusqlite::Error::QueryReturnedNoRows
                            | rusqlite::Error::FromSqlConversionFailure(..)
                            | rusqlite::Error::InvalidColumnType(..)
                    )
                ) =>
        {
            fail(
                StatusCode::NOT_FOUND,
                "not-found",
                if retained {
                    format!("The result of run {id} was not found.")
                } else {
                    format!("Audit {id} was not found.")
                },
            )
        }
        Ok(Err(error)) if error.is::<reports::MissingHtmlCategories>() => option_error(error),
        _ => option_error("The HTML export could not be prepared."),
    }
}

fn missing_export_source(error: &anyhow::Error) -> bool {
    error.to_string() == "not-found"
        || matches!(
            error.downcast_ref::<rusqlite::Error>(),
            Some(rusqlite::Error::QueryReturnedNoRows)
        )
}

async fn text_download(
    app: &App,
    id: &str,
    source: RetainedReport,
    format: &str,
    retained: bool,
) -> Response {
    let Ok(permit) = app.html_slots.clone().acquire_owned().await else {
        return option_error("The report export could not be prepared.");
    };
    let store = app.store.clone();
    let markdown = format == "markdown";
    let attempt = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let file = report_file(|out| {
            source.write_text(&store, if markdown { "markdown" } else { "llm" }, out)
        })?;
        let length = file.metadata()?.len();
        Ok::<_, anyhow::Error>(json_file_body(file, length))
    })
    .await;
    match attempt {
        Ok(Ok(download)) => export_attachment(
            download,
            if retained {
                "application/octet-stream"
            } else if markdown {
                "text/markdown; charset=utf-8"
            } else {
                "text/plain; charset=utf-8"
            },
            if markdown { "md" } else { "txt" },
            id,
        ),
        Ok(Err(error)) if missing_export_source(&error) => fail(
            StatusCode::NOT_FOUND,
            "not-found",
            if retained {
                format!("The result of run {id} was not found.")
            } else {
                format!("Audit {id} was not found.")
            },
        ),
        Ok(Err(error)) => option_error(error),
        Err(_) => option_error("The report export could not be prepared."),
    }
}

async fn gzip_download(
    app: &App,
    id: &str,
    prepare: impl FnOnce() -> Result<(File, u64)> + Send + 'static,
) -> Response {
    archive_download(app, id, "application/gzip", "json.gz", prepare).await
}

async fn archive_download(
    app: &App,
    id: &str,
    mime: &'static str,
    extension: &str,
    prepare: impl FnOnce() -> Result<(File, u64)> + Send + 'static,
) -> Response {
    let Ok(permit) = app.export_slots.clone().try_acquire_owned() else {
        return fail(
            StatusCode::TOO_MANY_REQUESTS,
            "export-busy",
            "Two exports are running. Retry after a download finishes.",
        );
    };
    match tokio::task::spawn_blocking(move || {
        let (file, length) = prepare()?;
        Ok::<_, anyhow::Error>((file, length, permit))
    })
    .await
    {
        Ok(Ok((file, length, permit))) => {
            let stream = ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024)
                .map(move |chunk| {
                    let _lease = &permit;
                    chunk
                });
            export_attachment(
                (Body::from_stream(stream), Some(length)),
                mime,
                extension,
                id,
            )
        }
        Ok(Err(error)) if missing_export_source(&error) => fail(
            StatusCode::NOT_FOUND,
            "not-found",
            format!("Audit {id} was not found."),
        ),
        _ => fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "export-error",
            "The archive could not be prepared. Check that the selected evidence is available.",
        ),
    }
}

fn invalid_export(format: &str) -> Response {
    api_error(
        StatusCode::BAD_REQUEST,
        "invalid-option",
        format!("\"{format}\" is not an export format."),
        None,
        Some(
            json!({"option":"format","allowed":["html","client-html","markdown","json","json.gz","llm","xlsx","pdf"]}),
        ),
    )
}

fn export_attachment(
    (body, length): (Body, Option<u64>),
    mime: &'static str,
    ext: &str,
    id: &str,
) -> Response {
    let mut response = ([(header::CONTENT_TYPE, mime)], body).into_response();
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"seo-report-{id}.{ext}\"")).unwrap(),
    );
    if let Some(length) = length {
        response
            .headers_mut()
            .insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    }
    response
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfessionalFormat {
    Repairs,
    Xlsx,
    Sheets,
    ClientHtml,
    Pdf,
}

impl ProfessionalFormat {
    fn parse(value: Option<&str>) -> Option<Self> {
        match value? {
            "xlsx" => Some(Self::Xlsx),
            "repairs" => Some(Self::Repairs),
            "client-html" => Some(Self::ClientHtml),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    fn download_type(self) -> (&'static str, &'static str) {
        match self {
            Self::Repairs | Self::Xlsx | Self::Sheets => ("xlsx", crate::sheets::XLSX),
            Self::ClientHtml => ("html", "text/html; charset=utf-8"),
            Self::Pdf => ("pdf", "application/pdf"),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ExportBranding {
    narrative: Option<String>,
    #[serde(default)]
    white_label: bool,
    sections: Option<Vec<professional::pdf::Section>>,
    agency: Option<String>,
    client: Option<String>,
    logo: Option<String>,
}

async fn professional_branding(req: Request) -> Result<Branding, Box<Response>> {
    let json_content_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .eq_ignore_ascii_case("application/json")
        });
    if !json_content_type {
        return Err(Box::new(fail(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-media-type",
            "Send report branding as application/json.",
        )));
    }
    let bytes = to_bytes(req.into_body(), 360 * 1024).await.map_err(|_| {
        Box::new(fail(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload-too-large",
            "Report branding exceeds the upload limit.",
        ))
    })?;
    let input: ExportBranding = serde_json::from_slice(&bytes).map_err(|_| {
        Box::new(option_error(
            "Send narrative, agency, client and logo strings, a whiteLabel boolean and sections from findings, categories or advisory. All fields are optional.",
        ))
    })?;
    Branding::new(input.agency, input.client, input.logo)
        .and_then(|branding| branding.customize(input.white_label, input.sections))
        .and_then(|branding| branding.with_narrative(input.narrative))
        .map_err(|error| Box::new(option_error(error)))
}

async fn professional_download(
    app: App,
    req: Request,
    id: &str,
    retained: bool,
    is_inventory: bool,
    format: ProfessionalFormat,
    query: Vec<(String, String)>,
) -> Response {
    if !valid_id(id) {
        return fail(
            StatusCode::BAD_REQUEST,
            "invalid-id",
            "Choose a valid audit or run ID.",
        );
    }
    let rule = field(&query, "ruleId").map(str::to_owned);
    if rule.as_deref().is_some_and(|id| {
        id.is_empty()
            || id.len() > 120
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    }) {
        return option_error("Choose a valid rule ID to export an issue.");
    }
    if is_inventory
        && (field(&query, "export") != Some("inventory")
            || rule.is_some()
            || ["against", "url", "view"]
                .iter()
                .any(|key| field(&query, key).is_some()))
    {
        return option_error("Choose the page inventory and pass its search, sort or filters.");
    }
    if format == ProfessionalFormat::ClientHtml && (is_inventory || rule.is_some()) {
        return option_error("Choose a full audit for the client HTML report.");
    }
    if format == ProfessionalFormat::Repairs && (is_inventory || rule.is_some()) {
        return option_error("Select a full audit for the repair workbook.");
    }
    let mut sheet_title = None;
    let branding = if format == ProfessionalFormat::Sheets {
        if rule.is_some() || is_inventory {
            return option_error("Choose a full audit report for Google Sheets.");
        }
        let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
            return option_error("Send a spreadsheet title as JSON.");
        };
        match crate::sheets::title(&input) {
            Ok(title) => sheet_title = Some(title.to_owned()),
            Err(error) => return option_error(error),
        }
        Branding::default()
    } else if req.method() == "POST" {
        if !matches!(
            format,
            ProfessionalFormat::Pdf | ProfessionalFormat::ClientHtml
        ) || rule.is_some()
        {
            return option_error("Branding is available for full client HTML and PDF reports.");
        }
        match professional_branding(req).await {
            Ok(value) => value,
            Err(error) => return *error,
        }
    } else {
        Branding::default()
    };
    if format == ProfessionalFormat::Pdf && !crate::browser::available() {
        return fail(
            StatusCode::SERVICE_UNAVAILABLE,
            "browser-unavailable",
            if is_inventory || rule.is_some() {
                "PDF export requires a supported local Chromium browser. Install it or choose Excel XLSX."
            } else {
                "Direct PDF export requires local Chromium. Download the client HTML and print it to PDF in your browser."
            },
        );
    }
    let Ok(permit) = app.export_slots.clone().try_acquire_owned() else {
        return fail(
            StatusCode::TOO_MANY_REQUESTS,
            "export-busy",
            "Two exports are running. Retry after a download finishes.",
        );
    };
    let pdf_permit = if format == ProfessionalFormat::Pdf {
        match app.pdf_slot.clone().try_acquire_owned() {
            Ok(permit) => Some(permit),
            Err(_) => {
                return fail(
                    StatusCode::TOO_MANY_REQUESTS,
                    "export-busy",
                    "A PDF is being prepared. Retry after it finishes or choose Excel XLSX.",
                );
            }
        }
    } else {
        None
    };
    let source = if retained {
        let mut session = app.inner.lock().unwrap();
        session.expire_result();
        (session.state["runId"] == id)
            .then(|| session.result.clone())
            .flatten()
    } else {
        Some(RetainedReport::Saved(id.to_owned()))
    };
    let Some(source) = source else {
        return fail(
            StatusCode::NOT_FOUND,
            "not-found",
            "This audit result is no longer available.",
        );
    };
    let (ext, mime) = format.download_type();
    let filename = if let Some(rule) = &rule {
        format!("seo-issue-{id}-{rule}.{ext}")
    } else if format == ProfessionalFormat::Repairs {
        format!("seo-repairs-{id}.{ext}")
    } else if format == ProfessionalFormat::ClientHtml {
        format!("seo-report-{id}-client.{ext}")
    } else if is_inventory {
        format!("crawl-{id}-inventory.{ext}")
    } else {
        format!("seo-report-{id}.{ext}")
    };
    // Dropping the request future must also stop the blocking renderer.
    let guard = CancelOnDrop(Arc::new(AtomicBool::new(false)));
    let cancel = guard.0.clone();
    let store = app.store.clone();
    let output = tokio::task::spawn_blocking(move || {
        let _pdf_permit = pdf_permit;
        let inventory = if is_inventory {
            crate::explorer::InventoryQuery::parse(|key| field(&query, key))
                .map(Some)
                .map_err(|error| Box::new(option_error(error)))?
        } else {
            None
        };
        let scope = match &inventory {
            Some(selection) => ExportInventory::Filtered {
                selection,
                filters: &query,
            },
            None if rule.is_some() || matches!(
                format,
                ProfessionalFormat::Pdf | ProfessionalFormat::ClientHtml | ProfessionalFormat::Repairs
            ) => ExportInventory::Omit,
            None => ExportInventory::All,
        };
        // Read optional counts first. If a saved audit disappears, professional()
        // below must report it as missing rather than printing an empty inventory.
        let mut branding = branding;
        if branding.needs_pages() && !is_inventory {
            let filters = crate::explorer::InventoryQuery::parse(|key| field(&query, key))
                .map_err(|error| Box::new(option_error(error)))?;
            let failure = |_| Box::new(fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export-error",
                "The recorded page evidence could not be read.",
            ));
            if let Some(pages) = source
                .inventory_source(&store, false, &|| cancel.load(Ordering::Relaxed))
                .map_err(failure)?
            {
                branding.collect_pages(&pages, &filters, &cancel).map_err(failure)?;
            }
        }
        let report = source
            .professional(&store, rule.as_deref(), scope)
            .map_err(|error| {
                if matches!(
                    error.downcast_ref::<rusqlite::Error>(),
                    Some(rusqlite::Error::QueryReturnedNoRows)
                ) {
                    return Box::new(fail(
                        StatusCode::NOT_FOUND,
                        "not-found",
                        "This audit result is no longer available.",
                    ));
                }
                if app.verbose {
                    eprintln!("Could not read report export: {error:#}");
                }
                Box::new(fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "export-error",
                    "The recorded audit data could not be read.",
                ))
            })?;
        if is_inventory && report.inventory.is_none() {
            return Err(Box::new(crawl_unavailable()));
        }
        if rule.is_some() && report.issue.is_none() {
            return Err(Box::new(fail(
                StatusCode::NOT_FOUND,
                "not-found",
                "This issue was not recorded in the audit.",
            )));
        }
        let write_file = || -> Result<(File, u64, Option<Value>)> {
            let mut file = tempfile::tempfile()?;
            let mut preview = None;
            {
                let mut writer = BufWriter::new(&mut file);
                match format {
                    ProfessionalFormat::Repairs => professional::xlsx::repairs(&report,&mut writer)?,
                    ProfessionalFormat::Xlsx => professional::xlsx::write(&report, &mut writer)?,
                    ProfessionalFormat::Sheets => {
                        let book = professional::xlsx::build(&report)?;
                        let tabs = book.save(&mut writer, true)?;
                        preview = Some(json!({
                            "title":sheet_title, "tabs":tabs, "target":report.header["url"],
                            "auditedAt":report.header["timestamp"], "pages":report.header["crawledPages"]
                        }));
                    }
                    ProfessionalFormat::ClientHtml => {
                        professional::pdf::write_document(&report, &branding, &mut writer)?
                    }
                    ProfessionalFormat::Pdf => {
                        professional::pdf::write(report, branding, &mut writer, cancel)?
                    }
                }
                writer.flush()?;
            }
            let length = file.stream_position()?;
            file.rewind()?;
            Ok((file, length, preview))
        };
        write_file()
            .map(|(file, length, preview)| (file, length, permit, preview))
            .map_err(|error| {
                if error.is::<crate::sheets::CellLimit>() {
                    return Box::new(option_error(error));
                }
                if app.verbose {
                    eprintln!("Could not render report export: {error:#}");
                }
                Box::new(fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "export-error",
                    "The export could not be generated. Try again or choose another format.",
                ))
            })
    })
    .await;
    let (file, length, permit, preview) = match output {
        Ok(Ok(value)) => value,
        Ok(Err(response)) => return *response,
        Err(_) => {
            return fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export-error",
                "The export stopped before a file could be generated.",
            );
        }
    };
    if let Some(description) = preview {
        return hold_sheet_preview(&app, file, description).await;
    }
    let stream =
        ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024).map(move |chunk| {
            let _lease = &permit;
            chunk
        });
    (
        [
            (header::CONTENT_TYPE, mime.into()),
            (header::CONTENT_LENGTH, length.to_string()),
            (header::CACHE_CONTROL, "private, no-store".into()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response()
}

fn notify(app: &App, state: Value) {
    app.sender.send_replace(state);
}

fn clear_local_database(app: &App) -> Response {
    let Ok(mut session) = app.inner.lock() else {
        return database_clear_failed();
    };
    let busy = || {
        fail(
            StatusCode::CONFLICT,
            "run-in-progress",
            "Wait for the current audit to finish before clearing the database.",
        )
    };
    if app.active.load(Ordering::SeqCst) {
        return busy();
    }
    let _lock = match schedule::audit_lock(&app.store) {
        Ok(Some(lock)) => lock,
        Ok(None) => return busy(),
        Err(error) => {
            eprintln!("Cannot lock the local audit database: {error}");
            return database_clear_failed();
        }
    };
    if let Err(error) = app.store.clear() {
        eprintln!("Cannot clear the local audit database: {error}");
        return database_clear_failed();
    }
    session.state = idle();
    session.result = None;
    session.finished = None;
    if let Ok(mut cache) = app.architecture.lock() {
        *cache = None;
    }
    notify(app, session.state.clone());
    StatusCode::NO_CONTENT.into_response()
}

fn database_clear_failed() -> Response {
    fail(
        StatusCode::INTERNAL_SERVER_ERROR,
        "database-clear-failed",
        "Could not clear the local database. Try again.",
    )
}
struct RulePageQuery {
    limit: usize,
    offset: usize,
    issues_only: bool,
}

impl RulePageQuery {
    fn parse(query: &[(String, String)]) -> Result<Self, Box<Response>> {
        Ok(Self {
            limit: bounded(query, "limit", 100, 1, 200)?,
            offset: bounded(query, "offset", 0, 0, 1000000)?,
            issues_only: field(query, "status") == Some("issues"),
        })
    }
}

fn rule_pages(
    report: &RetainedReport,
    store: &Store,
    rule: &str,
    query: &[(String, String)],
) -> Response {
    use reports::RuleSource;
    let paging = match RulePageQuery::parse(query) {
        Ok(paging) => paging,
        Err(error) => return *error,
    };
    let filter = reports::agent::EvidenceFilter {
        rule,
        url: None,
        status: paging.issues_only.then_some("issues"),
        limit: paging.limit,
    };
    let file = report_file(|out| {
        out.write_all(br#"{"pages":["#)?;
        let mut first = true;
        let mut emit = |page: crate::peers::Finding<'_>| -> Result<()> {
            if !first {
                out.write_all(b",")?;
            }
            first = false;
            serde_json::to_writer(&mut *out, &page)?;
            Ok(())
        };
        let total = match report {
            RetainedReport::Saved(id) => {
                store.visit_rule_pages(id, &filter, paging.offset, &mut emit)?
            }
            RetainedReport::Spooled(r) => {
                reports::visit_rule_pages(RuleSource::Spool(r), filter, paging.offset, &mut emit)?
            }
            #[cfg(test)]
            RetainedReport::InMemory(r) => {
                reports::visit_rule_pages(RuleSource::Memory(r), filter, paging.offset, &mut emit)?
            }
            RetainedReport::Temporary(file) => reports::visit_rule_pages(
                RuleSource::Archive(&mut retained_reader(file)),
                filter,
                paging.offset,
                &mut emit,
            )?,
        };
        write!(out, "],\"total\":{total}}}")?;
        Ok(())
    });
    match file {
        Ok(file) => (
            [(header::CONTENT_TYPE, "application/json")],
            Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file))),
        )
            .into_response(),
        Err(error)
            if matches!(
                error.downcast_ref::<rusqlite::Error>(),
                Some(rusqlite::Error::QueryReturnedNoRows)
            ) =>
        {
            fail(StatusCode::NOT_FOUND, "not-found", "Audit not found.")
        }
        Err(error) => fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "evidence-error",
            error.to_string(),
        ),
    }
}
async fn evidence_request(
    store: Store,
    id: String,
    query: Vec<(String, String)>,
    req: Request,
) -> Response {
    use crate::explorer::evidence::{Import, View};
    let input = if req.method() == "POST" {
        match Json::<Import>::from_request(req, &()).await {
            Ok(Json(input)) => Some(input),
            Err(error) => return fail(error.status(), "invalid-option", error.body_text()),
        }
    } else {
        None
    };
    tokio::task::spawn_blocking(move || -> Result<Response> {
        if let Some(input) = input {
            let batch = match input.parse() {
                Ok(batch) => batch,
                Err(error) => return Ok(option_error(error)),
            };
            return Ok(match input.save(&store, &id, batch)? {
                Some(batch) => good(json!({"batch":batch})),
                None => crawl_unavailable(),
            });
        }
        let number = |name| field(&query, name).map(str::parse::<i64>).transpose();
        let (Ok(batch), Ok(against)) = (number("batch"), number("against")) else {
            return Ok(option_error("Choose valid import IDs."));
        };
        let outcome = field(&query, "outcome").unwrap_or_default();
        if !matches!(
            outcome,
            "" | "matched"
                | "missing"
                | "unmatched"
                | "duplicate"
                | "ambiguous"
                | "invalid"
                | "previous-only"
        ) || against.is_some() && (batch.is_none() || batch == against)
        {
            return Ok(option_error("Choose a valid outcome and distinct imports."));
        }
        let Some(view) = View::load(
            &store,
            &id,
            batch,
            against,
            outcome,
            field(&query, "q").unwrap_or_default(),
        )?
        else {
            return Ok(fail(
                StatusCode::NOT_FOUND,
                "evidence-not-found",
                "Saved audit or evidence import not found.",
            ));
        };
        Ok(match field(&query, "export") {
            Some("csv") => export_attachment(
                (Body::from(view.csv()?), None),
                "text/csv; charset=utf-8",
                "evidence.csv",
                &id,
            ),
            None => Json(view).into_response(),
            _ => option_error("Use export=csv."),
        })
    })
    .await
    .unwrap_or_else(|error| Err(error.into()))
    .unwrap_or_else(|error| {
        fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            error.to_string(),
        )
    })
}

fn crawl_unavailable() -> Response {
    fail(
        StatusCode::NOT_FOUND,
        "crawl-unavailable",
        "No Crawl Explorer data is available for this report.",
    )
}

fn crawl_url_detail_request(
    query: &[(String, String)],
) -> Result<url_detail::Request<'_>, Box<Response>> {
    let url = field(query, "url")
        .filter(|url| !url.is_empty())
        .ok_or_else(|| Box::new(option_error("Choose a URL in this crawl.")))?;
    let section = match field(query, "section") {
        None => Section::Overview,
        Some("findings") => Section::Findings,
        Some("inlinks") => Section::Inlinks,
        Some("outlinks") => Section::Outlinks,
        Some(_) => {
            return Err(Box::new(option_error(
                "Choose findings, inlinks or outlinks.",
            )));
        }
    };
    Ok(url_detail::Request {
        url,
        section,
        offset: bounded(query, "offset", 0, 0, 1_000_000)?,
        limit: bounded(query, "limit", 25, 1, 100)?,
    })
}

fn crawl_url_detail_response(result: Result<(Inventory, Findings)>, section: Section) -> Response {
    match result {
        Ok((inventory, _)) if !inventory.available => crawl_unavailable(),
        Ok((inventory, findings)) => inventory
            .response(findings, section)
            .map(good)
            .unwrap_or_else(|| {
                fail(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    "That URL is not in this crawl.",
                )
            }),
        Err(_) => fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "This URL's recorded crawl evidence could not be read.",
        ),
    }
}

async fn crawl_projection(
    app: App,
    id: &str,
    retained: bool,
    query: Vec<(String, String)>,
) -> Response {
    if !valid_id(id) {
        return option_error("Choose a valid audit or run ID.");
    }
    let source = if retained {
        let mut session = app.inner.lock().unwrap();
        session.expire_result();
        if session.state["runId"] != id {
            return crawl_unavailable();
        }
        let Some(report) = session.result.clone() else {
            return crawl_unavailable();
        };
        report
    } else {
        RetainedReport::Saved(id.to_owned())
    };
    if field(&query, "view") != Some("architecture") {
        static ANALYSIS: Semaphore = Semaphore::const_new(1);
        // Only one text projection can own the slot. Never expose text or URLs in progress.
        static PROGRESS: Mutex<Option<(String, bool, &'static str, usize)>> = Mutex::new(None);
        let semantic = field(&query, "view") == Some("semantic");
        if semantic && field(&query, "progress") == Some("1") {
            return good(
                PROGRESS
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|(owner, temp, _, _)| owner == id && *temp == retained)
                    .map_or(
                        Value::Null,
                        |(_, _, phase, count)| json!({"phase":phase,"pages":count}),
                    ),
            );
        }
        let Ok(permit) = ANALYSIS.try_acquire() else {
            return fail(
                StatusCode::CONFLICT,
                "busy",
                "A text analysis is running. Try again when it finishes.",
            );
        };
        let (active, _receiver) = tokio::sync::oneshot::channel::<()>();
        let id = id.to_owned();
        return tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let start = std::time::Instant::now();
            let expired =
                || start.elapsed() >= Duration::from_secs(if semantic { 900 } else { 180 });
            let progress = |phase, count| {
                if count == 1 || count % 8 == 0 {
                    *PROGRESS.lock().unwrap() = Some((id.clone(), retained, phase, count));
                }
            };
            if field(&query, "view") == Some("search-repairs") {
                return source
                    .search_repairs(&app.store, &|| active.is_closed() || expired())
                    .map(good)
                    .unwrap_or_else(option_error);
            }
            let result = crawl_inventory(
                &source,
                &app.store,
                &id,
                &query,
                Some(&|| active.is_closed() || expired() || *app.stream_shutdown.borrow()),
                &progress,
            );
            if semantic {
                *PROGRESS.lock().unwrap() = None;
            }
            if semantic && expired() {
                option_error("Semantic analysis exceeded 15 minutes. Narrow the selection.")
            } else if expired() {
                option_error("Text analysis exceeded three minutes. Narrow the selection.")
            } else {
                result
            }
        })
        .await
        .unwrap_or_else(|_| {
            fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "analysis-error",
                "Text analysis was interrupted.",
            )
        });
    }
    let key = match &source {
        RetainedReport::Saved(id) => ArchitectureKey::Saved(id.clone()),
        _ => ArchitectureKey::Retained(id.to_owned()),
    };

    tokio::task::spawn_blocking(move || {
        let query = match ArchitectureQuery::parse(|name| field(&query, name)) {
            Ok(query) => query,
            Err(error) => return option_error(error),
        };
        let load = || -> Result<Option<Arc<Architecture>>> {
            // Only keep the last viewed immutable graph. Concurrent first
            // requests share the same projection, outside the session lock.
            let mut cached = app
                .architecture
                .lock()
                .map_err(|_| anyhow::anyhow!("Architecture cache unavailable"))?;
            if let Some(view) = cached.as_ref().filter(|view| view.key == key) {
                if let ArchitectureKey::Saved(id) = &key
                    && !app.store.has_native_audit(id)?
                {
                    *cached = None;
                    return Ok(None);
                }
                return Ok(Some(view.graph.clone()));
            }
            *cached = None;
            let graph = source.architecture(&app.store)?.map(Arc::new);
            if let Some(graph) = &graph {
                *cached = Some(CachedArchitecture {
                    key,
                    graph: graph.clone(),
                });
            }
            Ok(graph)
        };
        match load() {
            Ok(Some(graph)) => match graph.response(&query) {
                Ok(Some(response)) => good(response),
                Err(_) => architecture_read_failed(),
                Ok(None) => fail(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    "That URL is not in this crawl.",
                ),
            },
            Ok(None) => crawl_unavailable(),
            Err(_) => architecture_read_failed(),
        }
    })
    .await
    .unwrap_or_else(|_| architecture_read_failed())
}

fn architecture_read_failed() -> Response {
    fail(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Recorded site architecture could not be read.",
    )
}

fn inventory_window(
    query: &[(String, String)],
    budget: crate::resource::MemoryBudget,
    source: crate::explorer::Source<'_>,
) -> Response {
    let selection = match crate::explorer::InventoryQuery::parse(|key| field(query, key)) {
        Ok(selection) => selection,
        Err(error) => return option_error(error),
    };
    let limit = match bounded(query, "limit", 25, 1, 200) {
        Ok(n) => n,
        Err(error) => return *error,
    };
    let offset = match bounded(query, "offset", 0, 0, 1_000_000) {
        Ok(n) => n,
        Err(error) => return *error,
    };
    let mut retained = crate::resource::OwnedDocument::new(budget);
    let preview = field(query, "promptSource");
    if preview.is_some_and(|s| limit > 10 || (s != "body" && !s.starts_with("extract:"))) {
        return option_error("Preview up to ten pages from body text or a named extraction.");
    }
    let project = |row: &Value| match preview {
        Some(source) => prompts::preview(row, source),
        None => crate::explorer::inventory_listing_row(row),
    };
    match selection.window(&source, offset, limit, &mut retained, project) {
        Ok(Some(value)) => good(value),
        Ok(None) => crawl_unavailable(),
        Err(error) => fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            error.to_string(),
        ),
    }
}

fn private_evidence(
    store: &Store,
    id: &str,
    query: &[(String, String)],
    delete: bool,
) -> Result<Response> {
    let db = store.connection()?;
    if delete {
        db.execute("DELETE FROM capture_sets WHERE audit=?", [id])?;
        return Ok(good(json!({"deleted":true})));
    }
    if field(query, "replay") == Some("1") {
        let offset = field(query, "offset").unwrap_or("0").parse()?;
        let mut response = good(crate::captures::replay::inventory(
            &db,
            id,
            field(query, "url"),
            offset,
        )?);
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, "private, no-store".parse()?);
        return Ok(response);
    }
    let resource = field(query, "resource");
    if let Some(item) = resource.or_else(|| field(query, "item")) {
        let (kind, body) = if resource.is_some() {
            crate::captures::replay::resource(&db, id, item.parse()?)?
        } else {
            crate::captures::read(&db, id, item.parse()?)?
        };
        let image = kind.ends_with("-png") || kind.starts_with("image/");
        let mut response = Body::from(body).into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            if resource.is_some() {
                kind.as_str()
            } else if image {
                "image/png"
            } else {
                "text/plain; charset=utf-8"
            }
            .parse()?,
        );
        headers.insert(header::CACHE_CONTROL, "no-store".parse()?);
        headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse()?);
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox".parse()?,
        );
        if field(query, "download") == Some("1") {
            let ext = if resource.is_some() {
                "bin"
            } else if image {
                "png"
            } else {
                "txt"
            };
            headers.insert(
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"capture.{ext}\"").parse()?,
            );
        }
        return Ok(response);
    }
    Ok(good(crate::captures::list(
        &db,
        id,
        field(query, "url").unwrap_or(""),
    )?))
}

fn crawl_inventory(
    report: &RetainedReport,
    store: &Store,
    id: &str,
    query: &[(String, String)],
    cancelled: Option<&(dyn Fn() -> bool + Sync)>,
    progress: &(dyn Fn(&'static str, usize) + Sync),
) -> Response {
    use crate::explorer::{InventoryExport, InventoryQuery};
    let budget = match report {
        RetainedReport::Spooled(r) => r.budget.clone(),
        _ => crate::resource::MemoryBudget::new(false, crate::resource::AUTOMATIC)
            .expect("valid maximum"),
    };
    let error = |e: anyhow::Error| {
        fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "export-error",
            e.to_string(),
        )
    };
    let _lease = match budget.acquire("inventory projection", 4 * 1024 * 1024) {
        Ok(lease) => lease,
        Err(e) => return error(e),
    };
    let kind = field(query, "export");
    let url = field(query, "url");
    let view = field(query, "view").filter(|v| {
        matches!(
            *v,
            "search-content"
                | "search-links"
                | "link-ideas"
                | "anchors"
                | "links"
                | "redirects"
                | "findings"
                | "reach"
                | "phrases"
                | "semantic"
                | "social"
                | "editorial"
        )
    });
    let source = match report.inventory_source(
        store,
        (url.is_some() && view != Some("search-content"))
            || kind == Some("broken-inlinks")
            || matches!(view, Some("anchors" | "links" | "redirects" | "link-ideas"))
            || (view == Some("phrases") && field(query, "textSource") == Some("anchors")),
        cancelled.unwrap_or(&|| false),
    ) {
        Ok(Some(source)) => source,
        Ok(None) => return crawl_unavailable(),
        Err(e) => return error(e),
    };
    if matches!(view, Some("search-content" | "search-links")) {
        let Some(url) = url else {
            return option_error("Select a landing page.");
        };
        if view == Some("search-links") {
            return search_console::link_passages(
                &source,
                url,
                field(query, "phrase").unwrap_or(""),
                cancelled.unwrap_or(&|| false),
            )
            .map(good)
            .unwrap_or_else(option_error);
        }
        let mut sample = json!({});
        if let Err(e) = source.related("url", url, |row| {
            let text = &row["analysisText"];
            if text["bodyMethod"] == "visible-blocks" {
                for key in [
                    "body",
                    "headings",
                    "bodyMethod",
                    "bodyLimited",
                    "headingsLimited",
                ] {
                    sample[key] = text[key].clone();
                }
            }
            Ok(())
        }) {
            return error(e);
        }
        return good(sample);
    }
    if let Some(view) = view {
        use crate::explorer::insights::{Filters, Insights};
        if url.is_some() || kind.is_some_and(|k| k != "csv") {
            return option_error("Select a table or its CSV export.");
        }
        let selection = match InventoryQuery::parse(|key| field(query, key)) {
            Ok(v) => v,
            Err(e) => return option_error(e),
        };
        let mut filters = match Filters::parse(view, |key| field(query, key)) {
            Ok(v) => v,
            Err(e) => return option_error(e),
        };
        let limit = match bounded(query, "limit", 25, 1, 100) {
            Ok(v) => v,
            Err(e) => return *e,
        };
        let offset = match bounded(query, "offset", 0, 0, 1_000_000) {
            Ok(v) => v,
            Err(e) => return *e,
        };
        if let Some(cancelled) = cancelled {
            filters.cancelled = cancelled;
            filters.progress = progress;
        } else if matches!(view, "semantic" | "editorial" | "link-ideas") {
            return option_error("Use GET on the crawl endpoint for text analysis.");
        }
        if view == "link-ideas" && field(query, "queries") == Some("1") {
            match report.search_results(store) {
                Ok(mut saved) => filters.queries = saved["performance"]["queries"].take(),
                Err(e) => return error(e),
            }
        }
        let projection = if view == "reach" {
            let Some(rule) = field(query, "ruleId").filter(|s| !s.is_empty()) else {
                return option_error("Select a rule.");
            };
            if reports::summary::site_targets(rule, &Value::Null).is_some() {
                return option_error("Site targets do not describe source pages.");
            }
            let group = field(query, "reachGroup").unwrap_or("all");
            if !matches!(group, "all" | "indexable" | "non-indexable" | "unknown") {
                return option_error("Choose a supported indexability group.");
            }
            Insights::reach(&source, &selection, group, filters.cancelled, |visit| {
                if let RetainedReport::Saved(id) = report
                    && store.visit_reach(id, rule, visit)?
                {
                    return Ok(true);
                }
                let mut exact = true;
                let complete = report.visit_findings(store, &mut |row| {
                    anyhow::ensure!(!(filters.cancelled)(), "Analysis cancelled.");
                    if row["ruleId"] == rule {
                        if row.get("samplePages").is_some() || row.get("affectedPages").is_some() {
                            exact = false;
                        } else if !matches!(
                            row["scoringRole"].as_str(),
                            Some("unmeasured" | "unknown-applicability" | "not-applicable")
                        ) && matches!(reports::status(row), "fail" | "warn" | "pass")
                        {
                            visit(
                                row["details"]["pageUrl"].as_str().unwrap_or_default(),
                                reports::status(row) != "pass",
                            )?;
                        }
                    }
                    Ok(())
                })?;
                Ok(complete && exact)
            })
        } else {
            Insights::build(source, &selection, &filters, |visit| {
                report.visit_findings(store, visit)
            })
        };
        let data = match projection {
            Ok(data) => data,
            Err(e) => {
                return if cancelled.is_some() {
                    option_error(e)
                } else {
                    error(e)
                };
            }
        };
        if kind.is_none() {
            return data
                .page_until(offset, limit, filters.cancelled)
                .map(good)
                .unwrap_or_else(error);
        }
        return match report_file(|out| data.csv_until(out, filters.cancelled)) {
            Ok(file) => (
                [
                    (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"{view}.csv\""),
                    ),
                ],
                Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file))),
            )
                .into_response(),
            Err(e) => error(e),
        };
    }
    if let Some(url) = url {
        let mut page = None;
        let mut retained = crate::resource::OwnedDocument::new(budget);
        if let Err(e) = source.related("url", url, |row| {
            if page.is_none() {
                serde_json::to_writer(&mut retained, row)?;
                page = Some(crate::explorer::detail_row(row));
            }
            Ok(())
        }) {
            return error(e);
        }
        let Some(page) = page else {
            return fail(
                StatusCode::NOT_FOUND,
                "not-found",
                "That URL is not in this crawl.",
            );
        };
        return match report_file(|out| {
            out.write_all(br#"{"row":"#)?;
            serde_json::to_writer(&mut *out, &page)?;
            for (name, key) in [("inlinks", "targetUrl"), ("outlinks", "sourceUrl")] {
                write!(out, ",\"{name}\":[")?;
                let mut first = true;
                source.related(key, url, |link| {
                    if link["external"] == true {
                        return Ok(());
                    }
                    if !first {
                        out.write_all(b",")?;
                    }
                    first = false;
                    serde_json::to_writer(&mut *out, link)?;
                    Ok(())
                })?;
                out.write_all(b"]")?;
            }
            out.write_all(b"}")?;
            Ok(())
        }) {
            Ok(file) => (
                [(header::CONTENT_TYPE, "application/json")],
                Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file))),
            )
                .into_response(),
            Err(e) => error(e),
        };
    }
    if let Some(kind) = kind {
        let selection = match InventoryQuery::parse(|key| field(query, key)) {
            Ok(selection) => selection,
            Err(e) => return option_error(e),
        };
        if matches!(kind, "sitemap" | "image-sitemap") {
            let exclude = query
                .iter()
                .filter(|(key, _)| key == "exclude")
                .map(|(_, value)| value.clone())
                .collect();
            let filter = match crate::sitemap::export::filter(exclude) {
                Ok(value) => value,
                Err(e) => return option_error(e),
            };
            return match report_file(|out| {
                crate::sitemap::export::write(
                    &source,
                    &selection,
                    &filter,
                    kind == "image-sitemap",
                    out,
                )
                .map(|_| ())
            }) {
                Ok(file) => (
                    [
                        (header::CONTENT_TYPE, "application/zip".to_owned()),
                        (
                            header::CONTENT_DISPOSITION,
                            format!("attachment; filename=\"{kind}.zip\""),
                        ),
                    ],
                    Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file))),
                )
                    .into_response(),
                Err(e) => error(e),
            };
        }
        let export = match kind {
            "urls" => InventoryExport::Urls,
            "inventory" => InventoryExport::Inventory,
            "broken-inlinks" => InventoryExport::BrokenInlinks,
            _ => return option_error("Choose inventory, urls or broken-inlinks for CSV export."),
        };
        return match report_file(|out| crate::explorer::write_csv(&source, &selection, export, out))
        {
            Ok(file) => (
                [
                    (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"crawl-{id}-{kind}.csv\""),
                    ),
                ],
                Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file))),
            )
                .into_response(),
            Err(e) => error(e),
        };
    }
    inventory_window(query, budget, source)
}

async fn streamed_crawl_comparison(
    store: Store,
    id: String,
    against: String,
    filters: Vec<(String, String)>,
    mapping: crate::explorer::history::Mapping,
) -> Result<Option<Response>> {
    static COMPARISONS: Semaphore = Semaphore::const_new(1);
    let permit = COMPARISONS.acquire().await?;
    let (result, permit) = tokio::task::spawn_blocking(move || {
        let selection = crate::explorer::InventoryQuery::parse(|key| field(&filters, key))?;
        crate::explorer::history::spool(&store, &id, &against, mapping, &selection)
            .map(|result| (result, permit))
    })
    .await??;
    let Some((file, length)) = result else {
        return Ok(None);
    };
    let stream =
        ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024).map(move |chunk| {
            let _lease = &permit;
            chunk
        });
    Ok(Some(
        (
            [
                (header::CONTENT_TYPE, "application/json".into()),
                (header::CONTENT_LENGTH, length.to_string()),
            ],
            Body::from_stream(stream),
        )
            .into_response(),
    ))
}

fn accepted_run(value: Value) -> Response {
    let mut response = (StatusCode::ACCEPTED, axum::Json(value)).into_response();
    response.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_static("/api/runs/current"),
    );
    response
}

fn profile_error(error: anyhow::Error) -> Response {
    if let Some(error) = error.downcast_ref::<rusqlite::Error>() {
        if matches!(error, rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::ConstraintViolation)
        {
            return fail(
                StatusCode::CONFLICT,
                "profile-conflict",
                "A profile with this name already exists for the website.",
            );
        }
        eprintln!("Could not access a crawl profile: {error}");
        return fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Saved crawl profiles could not be updated.",
        );
    }
    option_error(error)
}

async fn dispatch_profiles(
    app: &App,
    id: Option<&str>,
    query: &[(String, String)],
    req: Request,
) -> Response {
    let id = match id.map(str::parse::<i64>).transpose() {
        Ok(id) if id.is_none_or(|id| id > 0) => id,
        _ => return option_error("Use a valid crawl profile ID."),
    };
    let missing = || {
        fail(
            StatusCode::NOT_FOUND,
            "profile-not-found",
            "This crawl profile was not found.",
        )
    };
    let store = &app.store;
    match (req.method().as_str(), id) {
        ("GET", None) => match profiles::list(store, field(query, "url")) {
            Ok(rows) => good(json!(rows)),
            Err(error) => profile_error(error),
        },
        ("GET", Some(id)) => match profiles::get(store, id) {
            Ok(Some(profile)) => good(json!(profile)),
            Ok(None) => missing(),
            Err(error) => profile_error(error),
        },
        ("DELETE", Some(id)) => match profiles::delete(store, id) {
            Ok(true) => StatusCode::NO_CONTENT.into_response(),
            Ok(false) => missing(),
            Err(error) => profile_error(error),
        },
        ("POST", None) | ("PATCH", Some(_)) => {
            let Json(input) = match Json::<profiles::ProfileInput>::from_request(req, &()).await {
                Ok(input) => input,
                Err(error) => return fail(error.status(), "invalid-option", error.body_text()),
            };
            if let Some(id) = id {
                match profiles::update(store, id, input) {
                    Ok(Some(profile)) => good(json!(profile)),
                    Ok(None) => missing(),
                    Err(error) => profile_error(error),
                }
            } else {
                match profiles::create(store, input) {
                    Ok(profile) => (StatusCode::CREATED, Json(profile)).into_response(),
                    Err(error) => profile_error(error),
                }
            }
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

// Keep at most four bounded HTML inputs in this dashboard session. Clicking
// a remote picker item consumes its snapshot, without another site request.
#[derive(Clone, Default)]
struct PickerSamples(Arc<Mutex<std::collections::VecDeque<PickerSample>>>);

struct PickerSample {
    token: String,
    html: String,
    deadline: tokio::time::Instant,
    expiry: tokio::task::JoinHandle<()>,
}

impl PickerSamples {
    fn insert(&self, html: String) -> String {
        let token = hex::encode(rand::random::<[u8; 16]>());
        let expiring = token.clone();
        let cache = Arc::downgrade(&self.0);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        let mut samples = self.0.lock().unwrap();
        if samples.len() == 4
            && let Some(oldest) = samples.pop_front()
        {
            oldest.expiry.abort();
        }
        let expiry = tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            if let Some(cache) = cache.upgrade() {
                cache
                    .lock()
                    .unwrap()
                    .retain(|sample| sample.token != expiring);
            }
        });
        samples.push_back(PickerSample {
            token: token.clone(),
            html,
            deadline,
            expiry,
        });
        token
    }

    fn take(&self, token: &str) -> Option<String> {
        let mut samples = self.0.lock().unwrap();
        let index = samples.iter().position(|sample| sample.token == token)?;
        let sample = samples.remove(index)?;
        sample.expiry.abort();
        (tokio::time::Instant::now() < sample.deadline).then_some(sample.html)
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ExtractionPreview {
    Selection {
        rule: Value,
        snapshot: String,
    },
    Sample {
        #[serde(default)]
        picker: bool,
        rule: Value,
        html: String,
    },
    Url {
        #[serde(default)]
        picker: bool,
        rule: Value,
        url: String,
        site: String,
        #[serde(rename = "networkProfile")]
        network_profile: Option<String>,
    },
}

struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

async fn extraction_preview(app: &App, req: Request) -> Response {
    use crate::custom::{MAX_EXTRACTION_INPUT_BYTES, preview_extraction};

    if !req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    {
        return fail(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-media-type",
            "Send your extraction rule and sample as application/json.",
        );
    }
    let Ok(slot) = app.extraction_preview_slots.clone().try_acquire_owned() else {
        return fail(
            StatusCode::TOO_MANY_REQUESTS,
            "preview-busy",
            "Extraction previews are busy. Try again when a preview finishes.",
        );
    };
    // Escaped JSON can take more space than the decoded HTML sample.
    let max_request_bytes = MAX_EXTRACTION_INPUT_BYTES * 2 + 64 * 1024;
    let body = tokio::time::timeout(
        Duration::from_secs(10),
        to_bytes(req.into_body(), max_request_bytes),
    )
    .await;
    let bytes = match body {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => {
            return fail(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload-too-large",
                "The extraction preview request exceeds the upload limit.",
            );
        }
        Err(_) => {
            return fail(
                StatusCode::REQUEST_TIMEOUT,
                "request-timeout",
                "The extraction preview upload did not finish in time.",
            );
        }
    };
    let Ok(input) = serde_json::from_slice::<ExtractionPreview>(&bytes) else {
        return option_error("Send a rule with either sample HTML or a URL and its site.");
    };
    let guard = CancelOnDrop(Arc::new(AtomicBool::new(false)));
    let cancel = guard.0.clone();
    let samples = app.picker_samples.clone();
    match tokio::task::spawn_blocking(move || {
        let _slot = slot;
        match input {
            ExtractionPreview::Selection { rule, snapshot } => {
                let Some(html) = samples.take(&snapshot) else {
                    return Err(option_error("This preview expired. Pick from URL again."));
                };
                Ok(preview_extraction(&rule, &html))
            }
            ExtractionPreview::Sample { rule, html, picker } => {
                if html.len() > MAX_EXTRACTION_INPUT_BYTES {
                    return Err(fail(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "payload-too-large",
                        "The HTML sample must be at most 2 MiB.",
                    ));
                }
                Ok(if picker {
                    crate::custom::picker_preview(&html)
                } else {
                    preview_extraction(&rule, &html)
                })
            }
            ExtractionPreview::Url {
                picker,
                rule,
                url,
                site,
                network_profile,
            } => {
                let Ok(mut target) = crate::context::validate_url(&url) else {
                    return Err(option_error(
                        "Enter an absolute HTTP(S) URL without credentials.",
                    ));
                };
                if url.contains(char::is_control)
                    || profiles::origin(&site).ok() != Some(target.origin().ascii_serialization())
                {
                    return Err(option_error(
                        "Use the profile site's scheme, host and port.",
                    ));
                }
                target.set_fragment(None);
                let mut html = String::new();
                let mut result = crate::custom::preview_url(
                    &rule,
                    &target,
                    cancel,
                    network_profile.as_deref(),
                    picker.then_some(&mut html),
                );
                if !html.is_empty() {
                    result["snapshot"] = json!(samples.insert(html));
                }
                Ok(result)
            }
        }
    })
    .await
    {
        Ok(Err(response)) => response,
        Ok(Ok(values)) => {
            let mut response = good(values);
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(_) => fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "preview-failed",
            "The extraction preview could not finish.",
        ),
    }
}

async fn dispatch_validation(
    app: App,
    id: &str,
    query: &[(String, String)],
    req: Request,
) -> Response {
    let confirmed = temporary_confirmation(&req);
    let preview = req.method() == axum::http::Method::GET;
    let target = if preview {
        Target {
            rule_id: field(query, "ruleId").map(str::to_owned),
            url: field(query, "url").map(str::to_owned),
        }
    } else {
        let Json(target) = match Json::<Target>::from_request(req, &()).await {
            Ok(value) => value,
            Err(error) => return fail(error.status(), "invalid-option", error.body_text()),
        };
        target
    };
    if target
        .rule_id
        .as_deref()
        .is_some_and(|rule| rule.is_empty() || rule.len() > 128)
        || target
            .url
            .as_deref()
            .is_some_and(|url| url.is_empty() || url.len() > 8_192)
    {
        return option_error("Choose a rule and URL recorded in this audit.");
    }
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        let missing = || {
            fail(
                StatusCode::NOT_FOUND,
                "not-found",
                "The original audit was not found.",
            )
        };
        if preview && target.rule_id.is_none() && target.url.is_none() {
            return match app.store.validations_for(&id) {
                Ok(Some(validations)) => good(json!({"validations":validations})),
                Ok(None) => missing(),
                Err(_) => fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "Validation history could not be read.",
                ),
            };
        }
        let prepared = match Prepared::prepare(&app.store, &id, &target, !preview) {
            Ok(prepared) => prepared,
            Err(PrepareError::Missing) => return missing(),
            Err(PrepareError::Unavailable(message)) => {
                return fail(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation-unavailable",
                    message,
                );
            }
            Err(PrepareError::Internal(error)) => {
                eprintln!("Could not prepare fix validation: {error}");
                return fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "The audit evidence could not be prepared for validation.",
                );
            }
        };
        if preview {
            return good(prepared.preview());
        }
        let mut job =
            DashboardRun::new(prepared.plan.options.clone(), prepared.plan.config.clone());
        job.validation = Some(prepared);
        match start_manual_run(app, job, confirmed) {
            Ok(value) => accepted_run(value),
            Err(response) => *response,
        }
    })
    .await
    .unwrap_or_else(|_| {
        fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "The validation request could not be completed.",
        )
    })
}

fn temporary_confirmation(req: &Request) -> Option<String> {
    req.headers()
        .get("x-sonjoo-temporary")
        .map(|v| v.to_str().unwrap_or_default().to_owned())
}

fn start_manual_run(
    app: App,
    job: DashboardRun,
    confirmed: Option<String>,
) -> Result<Value, Box<Response>> {
    let opts = &job.options;
    if job.config["_runtime"]["captureMiB"].is_number() {
        let crawler = &job.config["crawler"];
        let origin = profiles::origin(&opts.url).map_err(option_error)?;
        if !opts.save
            || !opts.crawl
            || opts.staging
            || crawler["respect_robots"] == false
            || !crawler["network_profile"].is_null()
            || !crawler["robots_simulation"].is_null()
            || opts
                .seed_urls
                .iter()
                .any(|url| !profiles::origin(url).is_ok_and(|value| value == origin))
        {
            return Err(Box::new(option_error(
                "Capture requires a saved, single-origin crawl with live robots policy and no staging or network profile.",
            )));
        }
    }
    if !opts.categories.is_empty() {
        let valid = engine::categories();
        let ids = valid
            .iter()
            .filter_map(|category| category["id"].as_str())
            .collect::<Vec<_>>();
        if let Some(invalid) = opts
            .categories
            .iter()
            .find(|id| !ids.contains(&id.as_str()))
        {
            return Err(Box::new(api_error(
                StatusCode::BAD_REQUEST,
                "invalid-option",
                format!("Unknown audit category \"{invalid}\"."),
                None,
                Some(json!({"option":"categories","allowed":ids,"received":opts.categories})),
            )));
        }
    }
    opts.validate().map_err(option_error)?;
    crate::config::assert_runnable_config(&job.config, None, &opts.categories)
        .map_err(option_error)?;
    let mut session = app.inner.lock().unwrap();
    session.expire_result();
    if let Some(id) = session.temporary_id()
        && confirmed.as_deref().is_some_and(|expected| expected != id)
    {
        return Err(Box::new(fail(
            StatusCode::CONFLICT,
            "temporary-report-changed",
            "A new temporary report is available. Review it before starting another audit.",
        )));
    }
    if app.active.load(Ordering::SeqCst) {
        let state = &session.state;
        let mut r = api_error(
            StatusCode::CONFLICT,
            "run-in-progress",
            "An audit is already running.",
            Some("Cancel it with DELETE /api/runs/current, or wait for it to finish."),
            Some(
                json!({"currentRun":{"runId":state["runId"],"url":state["url"],"phase":state["phase"]}}),
            ),
        );
        r.headers_mut().insert(
            header::LOCATION,
            HeaderValue::from_static("/api/runs/current"),
        );
        return Err(Box::new(r));
    }
    if *app.stream_shutdown.borrow() {
        return Err(Box::new(fail(
            StatusCode::SERVICE_UNAVAILABLE,
            "shutting-down",
            "Sonjoo is shutting down.",
        )));
    }
    let lock = schedule::audit_lock(&app.store)
        .map_err(|e| {
            Box::new(fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                e.to_string(),
            ))
        })?
        .ok_or_else(|| {
            Box::new(fail(
                StatusCode::CONFLICT,
                "run-in-progress",
                "An audit is running in another Sonjoo process.",
            ))
        })?;
    Ok(launch_run(&app, session, job, lock))
}

fn start_due_schedule(app: &App) -> Result<()> {
    let mut session = app.inner.lock().unwrap();
    session.expire_result();
    if app.active.load(Ordering::SeqCst) || *app.stream_shutdown.borrow() {
        return Ok(());
    }
    let Some(lock) = schedule::audit_lock(&app.store)? else {
        return Ok(());
    };
    if let Some(claim) = schedule::claim_due(&app.store, schedule::now())? {
        if claim.monitor {
            drop(session);
            return schedule::run_monitor(&app.store, &claim);
        }
        let mut job = DashboardRun::new(claim.options, claim.config);
        job.scheduled = Some(claim.id);
        job.site_profile = claim.profile;
        launch_run(app, session, job, lock);
    }
    Ok(())
}

fn launch_run(
    app: &App,
    mut session: MutexGuard<'_, Session>,
    job: DashboardRun,
    lock: std::fs::File,
) -> Value {
    let DashboardRun {
        review,
        search_console,
        options: opts,
        mut config,
        site_profile,
        replayed_from,
        scheduled,
        validation,
    } = job;
    app.active.store(true, Ordering::SeqCst);
    let run_id = storage::id();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut s = idle();
    s["status"] = json!("running");
    s["runId"] = json!(run_id);
    s["diagnostics"] = json!({"maxPages":if opts.crawl {opts.max_pages}else{1},"renderRequested":opts.measure_cwv});
    s["url"] = json!(opts.url);
    s["args"] = serde_json::to_value(&opts).unwrap();
    if let Some(bytes) = config["crawler"]["memory_budget_bytes"].as_u64() {
        s["args"]["memoryGiB"] = json!(bytes as f64 / 1073741824.0);
    }
    if let Some(depth) = opts.crawl_depth_limit(&config) {
        s["args"]["maxDepth"] = json!(depth);
    }
    if let Some(profile) = &site_profile {
        s["siteProfile"] = profile.clone();
    }
    if let Some(id) = &replayed_from {
        s["sourceAuditId"] = json!(id);
    }
    if scheduled.is_some() {
        s["source"] = json!("schedule");
    }
    if let Some(prepared) = &validation {
        s["source"] = json!("validation");
        s["baselineAuditId"] = json!(prepared.baseline_id);
    }
    s["phase"] = json!(if opts.crawl { "crawling" } else { "auditing" });
    s["activity"] = json!(if opts.seed_urls.is_empty() {
        "Connecting to the website…"
    } else {
        "Preparing the URL list…"
    });
    s["pages"] = json!({"completed":0,"total":if opts.crawl{0}else{1},"currentUrl":null});
    if opts.crawl {
        s["crawl"] = json!({"crawled":0,"total":0,"discovered":0,"maxPages":opts.max_pages,"currentUrl":"","done":false});
    }
    s["startedAt"] = json!(engine::now());
    let initial = s.clone();
    session.state = s;
    session.result = None;
    session.finished = None;
    session.cancel = cancel.clone();
    notify(app, initial.clone());
    drop(session);
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let progress = |update: Value| {
            let mut session = app.inner.lock().unwrap();
            if cancel.load(Ordering::Relaxed) {
                return;
            }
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
        };
        let checkpoint_scope = format!(
            "dashboard:{scheduled:?}:{replayed_from:?}:{:?}",
            validation.as_ref().map(|p| &p.baseline_id)
        );
        let destination = (opts.save || scheduled.is_some() || validation.is_some())
            .then_some((app.store.path.as_path(), checkpoint_scope.as_str()));
        let observer = review.and_then(|r| r.start(&app, &run_id, cancel.clone(), opts.save));
        let reviewing = observer.is_some();
        if reviewing {
            progress(json!({"reviewRequested":true}));
        }
        let outcome = crate::resource::telemetry::monitor(&progress, || {
            engine::audit_observed(
                &opts,
                &config,
                cancel.clone(),
                progress,
                destination,
                observer,
            )
        })
        .and_then(|mut report| {
            if validation.is_none() {
                report.apply_gate(&config, None, None);
            }
            if let Some(prepared) = validation
                .as_ref()
                .filter(|_| !cancel.load(Ordering::Relaxed))
            {
                prepared.finish(&mut report)?;
            }
            if let Some(snapshot) = search_console.filter(|_| !cancel.load(Ordering::Relaxed)) {
                snapshot.attach(&mut report);
            }
            Ok(report)
        });
        let mut session = app.inner.lock().unwrap();
        session.finished = Some(Instant::now());
        session.state["finishedAt"] = json!(engine::now());
        session.state["phase"] = json!("done");
        let record_failure = |status, message| {
            if let Some(id) = scheduled
                && let Err(error) = schedule::fail_run(&app.store, id, status, message)
            {
                eprintln!("Could not record scheduled crawl {id}: {error}");
            }
        };
        if cancel.load(Ordering::Relaxed) {
            session.state["status"] = json!("cancelled");
            session.state["activity"] = Value::Null;
            if *app.stream_shutdown.borrow() {
                record_failure("interrupted", "Sonjoo closed before this run finished.");
            } else {
                record_failure("cancelled", "The run was cancelled.");
            }
        } else {
            match outcome {
                Ok(mut report) => {
                    let result = &mut report.header;
                    if reviewing {
                        result["run"]["reviewRunId"] = json!(run_id);
                    }
                    result["run"]["save"] = json!(opts.save);
                    result["run"]["effectiveOptions"] = serde_json::to_value(&opts).unwrap();
                    if let Some(runtime) = config["_runtime"].as_object_mut() {
                        runtime.remove("signIn");
                    }
                    result["run"]["effectiveConfig"] = config.clone();
                    if let Some(profile) = site_profile {
                        result["run"]["siteProfile"] = profile;
                    }
                    if let Some(id) = replayed_from {
                        result["run"]["sourceAuditId"] = json!(id);
                    }
                    let source = if validation.is_some() {
                        "validation"
                    } else {
                        "dashboard"
                    };
                    let saved = match scheduled {
                        Some(id) => schedule::save_spooled_result(&app.store, id, &report, &config)
                            .map(Some),
                        None if opts.save || validation.is_some() => app
                            .store
                            .save_spooled_with(&report, source, None, Some(&config))
                            .map(Some),
                        _ => Ok(None),
                    };
                    session.result = Some(match saved {
                        Ok(id) => {
                            if let (Some(run), Some(audit)) = (scheduled, id.as_ref())
                                && let Err(e) = providers::deliver(
                                    app.store.clone(),
                                    run,
                                    audit.clone(),
                                    &report.header,
                                )
                            {
                                eprintln!("Could not start scheduled delivery: {e}");
                            }
                            session.state["status"] = json!("complete");
                            session.state["auditId"] = json!(id);
                            match id {
                                Some(id) => RetainedReport::Saved(id),
                                None => RetainedReport::Spooled(Arc::new(report)),
                            }
                        }
                        Err(e) => {
                            session.state["status"] = json!("error");
                            session.state["error"] = json!({"code":"save-failed","message":format!("Could not save the audit report: {e}")});
                            record_failure(
                                "failed",
                                "The scheduled audit ran, but its report could not be saved.",
                            );
                            RetainedReport::Spooled(Arc::new(report))
                        }
                    });
                    if reviewing && session.state["status"] == "error" {
                        cancel.store(true, Ordering::Release);
                    }
                }
                Err(e) => {
                    if reviewing {
                        cancel.store(true, Ordering::Release);
                    }
                    session.state["status"] = json!("error");
                    session.state["error"] = crate::errors::classify_message(&e.to_string());
                    if validation.is_some() {
                        session.state["validationOutcome"] = json!({"status":"inconclusive",
                            "reason":session.state["error"]["message"]});
                    }
                    record_failure(
                        "failed",
                        session.state["error"]["message"]
                            .as_str()
                            .unwrap_or("The audit failed."),
                    );
                }
            }
        }
        if session.state["status"] == "cancelled" {
            crate::run_diagnostics::terminal(&mut session.state, "cancelled");
        } else if let Some(error) = session.state["error"]["code"].as_str().map(str::to_owned) {
            crate::run_diagnostics::terminal(&mut session.state, &error);
        }
        notify(&app, session.state.clone());
        drop(lock);
        app.active.store(false, Ordering::SeqCst);
    });
    json!({"runId":initial["runId"],"run":initial})
}
async fn dispatch(State(app): State<App>, req: Request) -> Response {
    let verbose = app.verbose;
    let method = req.method().to_string();
    let path = req.uri().path().to_string();
    let started = Instant::now();
    let response = dispatch_inner(app, req).await;
    if verbose {
        eprintln!(
            "{method} {path} {} {}ms",
            response.status().as_u16(),
            started.elapsed().as_millis()
        );
    }
    secured(response)
}
fn workbench_page(title: &str, content: &str) -> String {
    include_str!("../ui/workbench/index.html")
        .replace("{{title}}", &crate::reports::xml(title))
        .replace("{{content}}", content)
}

fn license_content(source: &str) -> String {
    use std::fmt::Write as _;
    let mut blocks = source.trim().split("\n\n");
    let title = crate::reports::xml(blocks.next().unwrap_or("License"));
    let mut body =
        format!("<article class=\"legal-copy\" lang=\"en\" dir=\"ltr\"><h1>{title}</h1>");
    for block in blocks {
        let _ = write!(body, "<p>{}</p>", crate::reports::xml(block));
    }
    body.push_str("</article>");
    body
}

fn workbench_asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    const CSS: &str = "text/css; charset=utf-8";
    const JS: &str = "text/javascript; charset=utf-8";
    Some(match path {
        "/workbench/ethereum.svg" => (
            include_bytes!("../docs/site/public/donations/ethereum.svg"),
            "image/svg+xml",
        ),
        "/workbench/bitcoin.svg" => (
            include_bytes!("../docs/site/public/donations/bitcoin.svg"),
            "image/svg+xml",
        ),
        "/workbench/solana.svg" => (
            include_bytes!("../docs/site/public/donations/solana.svg"),
            "image/svg+xml",
        ),
        "/workbench/locale.js" => (include_bytes!("../ui/workbench/locale.js"), JS),
        "/workbench/stopwords.json" => (
            include_bytes!("rules/group2/stopwords.json"),
            "application/json",
        ),
        "/workbench/locales.json" => (
            include_bytes!("../ui/workbench/locales.json"),
            "application/json; charset=utf-8",
        ),
        "/workbench/appearance.js" => (include_bytes!("../ui/workbench/appearance.js"), JS),
        "/workbench/export-font.css" => (crate::reports::EXPORT_FONT_CSS.as_bytes(), CSS),
        "/vazirmatn.woff2" => (include_bytes!("../ui/fonts/vazirmatn.woff2"), "font/woff2"),
        "/workbench/sonjoo-whiteboard.png" => (
            include_bytes!("../ui/workbench/sonjoo-whiteboard.png"),
            "image/png",
        ),
        "/images/sonjoo-mark.png" => (include_bytes!("../ui/images/sonjoo-mark.png"), "image/png"),
        _ => include!("../ui/studio/dist/assets.rs"),
    })
}

async fn search_console_request<T: Send + 'static>(
    app: &App,
    request: impl FnOnce(&mut search_console::Session, &dyn Fn() -> bool) -> Result<T> + Send + 'static,
) -> Result<T, Response> {
    let Ok(mut session) = app.search_console.clone().try_lock_owned() else {
        return Err(fail(
            StatusCode::CONFLICT,
            "busy",
            "A Search Console request is in progress.",
        ));
    };
    // Dropping the handler closes the receiver while a blocking HTTP request finishes.
    let (active, _receiver) = tokio::sync::oneshot::channel::<()>();
    match tokio::task::spawn_blocking(move || request(&mut session, &|| active.is_closed())).await {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(error)) => {
            let status = error
                .downcast_ref::<StatusCode>()
                .copied()
                .unwrap_or(StatusCode::BAD_REQUEST);
            Err(fail(status, "search-console", error.to_string()))
        }
        Err(_) => Err(fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Search Console request interrupted.",
        )),
    }
}

async fn hold_sheet_preview(app: &App, file: File, description: Value) -> Response {
    let (preview, description) = match crate::sheets::Preview::new(file, description) {
        Ok(preview) => preview,
        Err(error) => return option_error(error),
    };
    *app.sheet_preview.lock().await = Some(preview);
    let pending = app.sheet_preview.clone();
    let id = description["id"].clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(300)).await;
        let mut slot = pending.lock().await;
        if slot.as_ref().is_some_and(|p| p.expired(&id)) {
            slot.take();
        }
    });
    good(description)
}

async fn sheet_action(app: &App, input: Value) -> Response {
    let cancel = Arc::new(AtomicBool::new(false));
    let _stop = CancelOnDrop(cancel.clone());
    let action = input["action"].as_str().unwrap_or_default();
    if action == "status" {
        let mut session = app.sheets.lock().await;
        session.expire();
        return good(json!({
            "connected": matches!(*session, search_console::Session::Connected { .. }),
            "pending": matches!(*session, search_console::Session::Pending { .. }),
        }));
    }
    if matches!(action, "connect" | "disconnect" | "upload") {
        let Ok(mut session) = app.sheets.clone().try_lock_owned() else {
            return option_error("Google Sheets is busy.");
        };
        session.expire();
        let mut preview = app.sheet_preview.lock().await;
        let port = app.port;
        let store = app.store.clone();
        let pending = if action == "upload" {
            if !preview.as_ref().is_some_and(|p| p.matches(&input)) {
                return option_error("Preview the report again before sending.");
            }
            if !matches!(*session, search_console::Session::Connected { .. }) {
                return option_error("Connect Google Sheets before creating a spreadsheet.");
            }
            preview.take()
        } else {
            preview.take();
            None
        };
        drop(preview);
        return match tokio::task::spawn_blocking(move || {
            if let Some(preview) = pending {
                return preview.upload(&mut session, &cancel);
            }
            if input["action"] == "disconnect" {
                return session.run(
                    search_console::Action::Disconnect,
                    port,
                    &store,
                    "",
                    &|| false,
                );
            }
            let installed = serde_json::from_value(input["installed"].clone())
                .map_err(|_| anyhow::anyhow!("Select a Desktop app OAuth client JSON."))?;
            session.connect(installed, port, search_console::DRIVE_SCOPE)
        })
        .await
        {
            Ok(Ok(value)) => good(value),
            Ok(Err(e)) => option_error(e),
            Err(_) => option_error("Google Sheets request interrupted."),
        };
    }
    option_error("Choose a Google Sheets action.")
}

async fn log_export(app: &App, input: Value) -> Response {
    use crate::logs::export;
    let cancel = Arc::new(AtomicBool::new(false));
    let _stop = CancelOnDrop(cancel.clone());
    let format = input["format"].as_str().unwrap_or_default();
    let (mime, extension) = match format {
        "csv" => ("text/csv; charset=utf-8", "csv"),
        "xlsx" | "preview" => (crate::sheets::XLSX, "xlsx"),
        _ => return option_error("Choose CSV, Excel or Google Sheets."),
    };
    let sheets = format == "preview";
    let Ok(permit) = app.export_slots.clone().try_acquire_owned() else {
        return option_error("Two exports are running. Retry after a download finishes.");
    };
    let result = tokio::task::spawn_blocking(move || {
        let download = export::prepare(input, extension == "xlsx", sheets, &cancel)?;
        let len = download.file.metadata()?.len();
        Ok::<_, anyhow::Error>((download, len, permit))
    })
    .await;
    let (download, len, permit) = match result {
        Ok(Ok(result)) => result,
        Ok(Err(err)) => return option_error(err),
        Err(_) => return option_error("Log export interrupted."),
    };
    if sheets {
        return hold_sheet_preview(app, download.file, download.preview).await;
    }
    let stream = ReaderStream::with_capacity(tokio::fs::File::from_std(download.file), 64 * 1024)
        .map(move |chunk| {
            let _lease = &permit;
            chunk
        });
    export_attachment(
        (Body::from_stream(stream), Some(len)),
        mime,
        extension,
        "logs",
    )
}

async fn dispatch_inner(app: App, req: Request) -> Response {
    // OAuth returns by cross-site navigation. Only one-use, state-bound
    // loopback callbacks may run without the dashboard cookie and origin guard.
    if req.method() == "GET"
        && matches!(
            req.uri().path(),
            search_console::CALLBACK | prompts::chatgpt::CALLBACK
        )
        && req
            .headers()
            .get(header::HOST)
            .is_some_and(|h| *h == format!("127.0.0.1:{}", app.port))
    {
        if req.uri().path() == prompts::chatgpt::CALLBACK {
            return prompts::chatgpt::callback(
                app,
                req.uri().query().unwrap_or_default().to_owned(),
            )
            .await;
        }
        let drive = url::form_urlencoded::parse(req.uri().query().unwrap_or_default().as_bytes())
            .any(|(k, v)| k == "state" && v.starts_with("drive."));
        let analytics =
            url::form_urlencoded::parse(req.uri().query().unwrap_or_default().as_bytes())
                .any(|(k, v)| k == "state" && v.starts_with("ga."));
        let session = if analytics {
            app.analytics
        } else if drive {
            app.sheets
        } else {
            app.search_console
        };
        let Ok(mut session) = session.try_lock_owned() else {
            return StatusCode::CONFLICT.into_response();
        };
        let query = req.uri().query().unwrap_or_default().to_owned();
        return match tokio::task::spawn_blocking(move || session.callback(&query, app.port)).await {
            Ok(Ok(())) => "Connected. Close this tab and return to Sonjoo.".into_response(),
            Ok(Err(error)) => (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
    }
    if let Err(r) = guard(&app, &req) {
        return *r;
    }
    let path = req.uri().path().to_string();
    let method = req.method().to_string();
    let query = url::form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    if app.desktop && path == DESKTOP_STOP_PATH && method == "POST" {
        let token = req
            .headers()
            .get("x-sonjoo-token")
            .and_then(|value| value.to_str().ok());
        if !token.is_some_and(|token| constant_token(token, &app.token)) {
            return fail(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "A desktop token is required.",
            );
        }
        app.stream_shutdown.send_replace(true);
        return StatusCode::NO_CONTENT.into_response();
    }
    if path == "/api" || path.starts_with("/api/") {
        if !authenticated(&app, req.headers()) {
            return api_error(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "This request carried no valid dashboard token.",
                Some(
                    "Read the token from Sonjoo's serve.json and send it as the X-Sonjoo-Token header.",
                ),
                None,
            );
        }
        let seg = path.trim_start_matches('/').split('/').collect::<Vec<_>>();
        let allowed = allowed_methods(&path);
        if allowed.is_empty() {
            return api_error(
                StatusCode::NOT_FOUND,
                "unknown-route",
                format!("No route matches {path}."),
                Some("GET /api lists the routes."),
                None,
            );
        }
        if !allowed.is_empty() && !allowed.iter().any(|m| m == &method) {
            let mut r = api_error(
                StatusCode::METHOD_NOT_ALLOWED,
                "method-not-allowed",
                format!("{method} is not allowed on {path}."),
                Some("GET /api lists every route and its method."),
                None,
            );
            r.headers_mut().insert(
                header::ALLOW,
                HeaderValue::from_str(&allowed.join(", ")).expect("static HTTP methods"),
            );
            return r;
        }
        if method == "POST"
            && matches!(
                seg.as_slice(),
                ["api", "search-console"] | ["api", "audits", _, "search-console"]
            )
        {
            let Ok(Json(action)) = Json::<search_console::Action>::from_request(req, &()).await
            else {
                return option_error("Invalid Search Console action or Desktop app credentials.");
            };
            let audit = seg.get(2).copied();
            if audit.is_some_and(|id| !valid_id(id)) {
                return fail(StatusCode::BAD_REQUEST, "invalid-id", "Invalid audit ID.");
            }
            if audit.is_none()
                && matches!(
                    action,
                    search_console::Action::Analytics(_)
                        | search_console::Action::Inspect { .. }
                        | search_console::Action::InspectionPreview { .. }
                )
            {
                return option_error("Select a saved audit for this action.");
            }
            let audit = audit.unwrap_or_default().to_owned();
            let store = app.store.clone();
            let port = app.port;
            return search_console_request(&app, move |session, cancelled| {
                session.run(action, port, &store, &audit, cancelled)
            })
            .await
            .map(good)
            .unwrap_or_else(|response| response);
        }
        if path == "/api/measurements" {
            let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
                return option_error("Expected a measurement request.");
            };
            return providers::request(&app, input).await;
        }
        if path == "/api/sheets" {
            let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
                return option_error("Expected a Google Sheets request.");
            };
            return sheet_action(&app, input).await;
        }
        if path == "/api/project-notes" {
            let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
                return option_error("Expected a JSON request.");
            };
            let store = app.store.clone();
            return match tokio::task::spawn_blocking(move || {
                let domain = input["domain"].as_str().unwrap_or("");
                let url = input["url"].as_str().unwrap_or("");
                if domain.is_empty()
                    || domain.len() > 255
                    || url.len() > 8192
                    || !input["url"].is_string()
                {
                    return option_error("Choose a site and a valid page or the site checklist.");
                }
                if let Some(data) = input.get("data") {
                    let valid = if url.is_empty() {
                        data.as_array().is_some_and(|items| {
                            items.len() <= 500
                                && items.iter().all(|item| {
                                    ["title", "topic", "state", "priority", "notes", "reference"]
                                        .iter()
                                        .all(|key| item[*key].is_string())
                                })
                        })
                    } else {
                        data.as_str()
                            .is_some_and(|phrase| phrase.chars().count() <= 180)
                    };
                    if !valid {
                        return option_error(
                            "Use up to 500 checklist items or a target of up to 180 characters.",
                        );
                    }
                }
                match store.project_notes(domain, url, &input) {
                    Ok(notes) => good(notes),
                    Err(error) => option_error(error),
                }
            })
            .await
            {
                Ok(response) => response,
                Err(_) => option_error("Could not access project notes."),
            };
        }
        if path == "/api/landing-pages/preview" {
            let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
                return option_error("Expected a JSON request.");
            };
            return landing_preview(&app.store, &input);
        }
        if path == "/api/markup" {
            let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
                return option_error("Invalid JSON-LD.");
            };
            return match crate::rules::group2::check_markup(&input) {
                Ok(data) => good(data),
                Err(msg) => option_error(msg),
            };
        }
        if path == "/api/draft" || path == "/api/crux" {
            let field_data = path == "/api/crux";
            let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
                return option_error("Expected a JSON request.");
            };
            let Ok(slot) = app.extraction_preview_slots.clone().try_acquire_owned() else {
                return option_error("Preview busy. Try again shortly.");
            };
            return match tokio::task::spawn_blocking(move || {
                let _slot = slot;
                if field_data {
                    crux::query(input)
                } else {
                    crate::rules::group2::draft(&input).map_err(anyhow::Error::msg)
                }
            })
            .await
            {
                Ok(Ok(value)) => good(value),
                Ok(Err(message)) => option_error(message),
                Err(_) => option_error("Analysis interrupted."),
            };
        }
        if path == "/api/logs" {
            let Ok(Json(input)) = Json::<Value>::from_request(req, &()).await else {
                return option_error("Expected a log project request.");
            };
            if input["action"] == "export" {
                return log_export(&app, input).await;
            }
            return match tokio::task::spawn_blocking(move || crate::logs::request(input)).await {
                Ok(Ok(value)) => good(value),
                Ok(Err(error)) => option_error(error),
                Err(_) => fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "Log operation interrupted",
                ),
            };
        }
        if path == "/api/robots/compare" {
            let Ok(slot) = app.extraction_preview_slots.clone().try_acquire_owned() else {
                return fail(
                    StatusCode::TOO_MANY_REQUESTS,
                    "preview-busy",
                    "Local policy previews are busy.",
                );
            };
            let Json(input) = match Json::<crate::crawler::robots_store::PolicyTest>::from_request(
                req,
                &(),
            )
            .await
            {
                Ok(input) => input,
                Err(_) => return option_error("Send a URL and both local robots.txt policies."),
            };
            return tokio::task::spawn_blocking(move || {
                let _slot = slot;
                match input.compare() {
                    Ok(value) => good(value),
                    Err(error) => option_error(error),
                }
            })
            .await
            .unwrap_or_else(|_| {
                fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "Cannot compare policies.",
                )
            });
        }
        if path == "/api/extraction/preview" {
            return extraction_preview(&app, req).await;
        }
        if let ["api", source @ ("audits" | "runs"), id, section] = seg.as_slice() {
            if *section == "crawl" && method == "POST" {
                if field(&query, "view") != Some("editorial")
                    || field(&query, "against").is_some()
                    || field(&query, "reviewOptions").is_some()
                {
                    return option_error("Use view=editorial for a local dictionary.");
                }
                let Ok(bytes) = to_bytes(req.into_body(), 64 * 1024).await else {
                    return option_error("Review settings exceed 64 KiB.");
                };
                let Ok(options) = String::from_utf8(bytes.to_vec()) else {
                    return option_error("Use UTF-8 review settings.");
                };
                let mut query = query;
                query.push(("reviewOptions".into(), options));
                return crawl_projection(app, id, *source == "runs", query).await;
            }
            if *section == "crawl"
                && method == "GET"
                && matches!(
                    field(&query, "view"),
                    Some(
                        "architecture"
                            | "semantic"
                            | "editorial"
                            | "link-ideas"
                            | "search-repairs"
                            | "search-content"
                            | "search-links"
                    )
                )
                && field(&query, "against").is_none()
            {
                return crawl_projection(app, id, *source == "runs", query).await;
            }
            let format = if *section == "export"
                && method == "POST"
                && field(&query, "format") == Some("sheets")
            {
                Some(ProfessionalFormat::Sheets)
            } else {
                ProfessionalFormat::parse(field(&query, "format"))
            };
            if (*section == "export" && (method == "POST" || format.is_some()))
                || (*section == "crawl" && method == "GET" && format.is_some())
            {
                let Some(format) = format else {
                    return option_error(
                        "Choose format=client-html or format=pdf for a branded report or format=sheets for a Google Sheets preview.",
                    );
                };
                return professional_download(
                    app,
                    req,
                    id,
                    *source == "runs",
                    *section == "crawl",
                    format,
                    query,
                )
                .await;
            }
        }
        if method == "GET" && path == "/api/events" {
            if app.streams.fetch_add(1, Ordering::SeqCst) >= 8 {
                app.streams.fetch_sub(1, Ordering::SeqCst);
                return api_error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "too-many-streams",
                    "This server streams to at most 8 dashboards.",
                    Some("Close another dashboard tab and reload."),
                    None,
                );
            }
            let mut response =
                Sse::new(event_stream(&app, Duration::from_secs(15))).into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
                .headers_mut()
                .insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
            response
                .headers_mut()
                .insert("x-accel-buffering", HeaderValue::from_static("no"));
            return response;
        }
        if method == "GET" && path == "/api/info" {
            let browser = crate::browser::available();
            return good(
                json!({"name":crate::PRODUCT_NAME,"version":env!("CARGO_PKG_VERSION"),"ruleCount":engine::rule_count(),"categoryCount":20,"robotsProfiles":crate::crawler::diagnostics::POLICY_PROFILES.into_iter().collect::<std::collections::BTreeMap<_,_>>(),"auditDefaults":{"ci":crate::config::default_config()["ci"],"maxPages":crate::config::DEFAULT_AUDIT_MAX_PAGES,"measureCwv":crate::config::DEFAULT_AUDIT_RENDER,"discoverSitemaps":crate::config::DEFAULT_AUDIT_DISCOVER_SITEMAPS},"categories":engine::categories().iter().map(|c|json!({"id":c["id"],"name":c["name"],"weight":c["weight"]})).collect::<Vec<_>>(),"dbPath":std::env::var("HOME").ok().and_then(|home|app.store.path.to_str().and_then(|p|p.strip_prefix(&home)).map(|p|format!("~{p}"))).unwrap_or_else(||app.store.path.to_string_lossy().into_owned()),"capabilities":{"browserRender":browser,"chromiumOnly":cfg!(all(target_os = "linux", target_arch = "aarch64")),"mobileParity":browser,"simulateInteraction":browser,"persistence":true,"imageSizing":browser,"accessibilityEngine":browser,"codeCoverage":browser},"invocation":"global","uptimeSeconds":app.started.elapsed().as_secs()}),
            );
        }
        if method == "GET" && path == "/api/rules" {
            let rules: Vec<_> = engine::rule_definitions()
                .iter()
                .map(|rule| json!({"id": rule.id, "name": rule.name, "category": rule.category}))
                .collect();
            return good(json!(rules));
        }
        if method == "GET" && path == "/api" {
            return good(json!({
                "name": crate::PRODUCT_NAME,
                "version": env!("CARGO_PKG_VERSION"),
                "routes": routes(),
                "inventoryExport": professional::xlsx::inventory_schema()
            }));
        }
        if path == "/api/database/clear" {
            match Json::<Value>::from_request(req, &()).await {
                Ok(Json(body)) if body["confirm"] == true => {}
                Ok(_) => return option_error("Confirm that you want to clear the local database."),
                Err(error) => return fail(error.status(), "invalid-option", error.body_text()),
            }
            return tokio::task::spawn_blocking(move || clear_local_database(&app))
                .await
                .unwrap_or_else(|_| database_clear_failed());
        }
        if path == "/api/schedules" {
            if method == "GET" {
                return match schedule::list(&app.store) {
                    Ok(schedules) => good(json!(schedules)),
                    Err(error) => fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        error.to_string(),
                    ),
                };
            }
            let Json(input) = match Json::<schedule::Create>::from_request(req, &()).await {
                Ok(input) => input,
                Err(error) => return fail(error.status(), "invalid-option", error.body_text()),
            };
            if !valid_id(&input.audit_id)
                || !matches!(input.interval_hours, 24 | 168)
                || input
                    .monitor_minutes
                    .is_some_and(|m| !(15..=720).contains(&m))
            {
                return option_error(
                    "Choose a saved audit and a daily, weekly or 15–720 minute page schedule.",
                );
            }
            return match schedule::create(&app.store, input, schedule::now()) {
                Ok(schedule::CreateOutcome::Created) => {
                    (StatusCode::CREATED, Json(json!({"created":true}))).into_response()
                }
                Ok(schedule::CreateOutcome::Existing) => fail(
                    StatusCode::CONFLICT,
                    "schedule-exists",
                    "This website already has a schedule. Manage it in Schedules.",
                ),
                Ok(schedule::CreateOutcome::ReportMissing) => fail(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    "Choose a saved audit for this website.",
                ),
                Ok(schedule::CreateOutcome::ListReport) => {
                    option_error("Open a saved website audit to schedule a linked-page crawl.")
                }
                Ok(schedule::CreateOutcome::ProfileUnavailable) => option_error(
                    "Choose an available linked-page profile for this website or use recorded audit settings.",
                ),
                Err(error) => fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    error.to_string(),
                ),
            };
        }
        if seg.get(1) == Some(&"profiles") && (seg.len() == 2 || seg.len() == 3) {
            return dispatch_profiles(&app, seg.get(2).copied(), &query, req).await;
        }
        if seg.len() == 3 && seg[1] == "schedules" && method == "PATCH" {
            let Ok(id) = seg[2].parse::<i64>() else {
                return option_error("Use a valid schedule ID.");
            };
            let Json(update) = match Json::<schedule::Update>::from_request(req, &()).await {
                Ok(update) => update,
                Err(error) => return fail(error.status(), "invalid-option", error.body_text()),
            };
            if (update.alerts.is_none()
                && update.enabled.is_none()
                && update.monitor_minutes.is_none()
                && update.interval_hours.is_none()
                && update.profile_mode.is_none()
                && update.profile_id.is_none())
                || update
                    .monitor_minutes
                    .is_some_and(|m| !(15..=720).contains(&m) || update.interval_hours.is_some())
                || update
                    .interval_hours
                    .is_some_and(|hours| !matches!(hours, 24 | 168))
            {
                return option_error("Choose a schedule state, cadence or crawl profile.");
            }
            return match schedule::update(&app.store, id, update, schedule::now()) {
                Ok(schedule::UpdateOutcome::Updated) => good(json!({"updated":true})),
                Ok(schedule::UpdateOutcome::Missing) => fail(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    "This schedule was not found.",
                ),
                Ok(schedule::UpdateOutcome::ProfileUnavailable) => option_error(
                    "Choose an available linked-page profile for this website or use recorded audit settings.",
                ),
                Err(error) => fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    error.to_string(),
                ),
            };
        }
        if path == "/api/runs" && method == "POST" {
            let confirmed = temporary_confirmation(&req);
            if !req
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| {
                    s.split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .eq_ignore_ascii_case("application/json")
                })
            {
                let kind = req
                    .headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                return api_error(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "unsupported-media-type",
                    format!(
                        "Expected application/json, got \"{}\".",
                        if kind.is_empty() { "nothing" } else { &kind }
                    ),
                    Some("Send Content-Type: application/json."),
                    None,
                );
            }
            let Ok(bytes) = to_bytes(req.into_body(), 2 * 1024 * 1024).await else {
                return api_error(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "payload-too-large",
                    "The request body is larger than 2 MiB.",
                    Some("Use a smaller URL list or CSV file."),
                    None,
                );
            };
            let mut value: Value = if bytes.iter().all(u8::is_ascii_whitespace) {
                json!({})
            } else if let Ok(value) = serde_json::from_slice(&bytes) {
                value
            } else {
                return option_error("The request body is not valid JSON.");
            };
            fn strip_keys(v: &mut Value) {
                match v {
                    Value::Object(o) => {
                        o.remove("__proto__");
                        o.remove("constructor");
                        for v in o.values_mut() {
                            strip_keys(v);
                        }
                    }
                    Value::Array(a) => {
                        for v in a {
                            strip_keys(v)
                        }
                    }
                    _ => {}
                }
            }
            strip_keys(&mut value);
            if let Err(error) = check_memory_minimum(&value, &bytes) {
                return *error;
            }
            let review = value.as_object_mut().and_then(|o| o.remove("auditReview"));
            let sign_in = value
                .as_object_mut()
                .and_then(|o| o.remove("browserSignIn"));
            let search_console = value
                .as_object_mut()
                .and_then(|o| o.remove("searchConsole"));
            let mut job = match resolve_dashboard_run(&app.store, &value) {
                Ok(v) => v,
                Err(e) => return *e,
            };
            if let Some(sign_in) = sign_in {
                let opts = &job.options;
                let marker = sign_in["marker"].as_str().unwrap_or("");
                let Ok(url) = crate::context::validate_url(&opts.url) else {
                    return option_error("Enter an authorized website address.");
                };
                if sign_in["origin"] != url.origin().ascii_serialization()
                    || sign_in["authorized"] != true
                    || !(url.scheme() == "https"
                        || matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
                    || !regex::Regex::new(r"^[.#][a-zA-Z_][a-zA-Z0-9_-]{0,79}$")
                        .unwrap()
                        .is_match(marker)
                    || !opts.crawl
                    || opts.staging
                    || opts.sitemap_only
                    || !opts.seed_urls.is_empty()
                    || !opts.landing_pages.is_empty()
                    || opts.measure_cwv
                    || opts.concurrency != 1
                    || opts.sitemap_discovery_enabled(&job.config)
                    || job.config["crawler"]["respect_robots"] == false
                    || !job.config["crawler"]["network_profile"].is_null()
                    || !job.config["crawler"]["robots_simulation"].is_null()
                    || job.config["_runtime"]["captureMiB"].is_number()
                    || search_console.is_some()
                {
                    return option_error(
                        "Authorize one HTTPS origin, a signed-in #id or .class, and a linked crawl with one worker, live robots and no rendering, sitemap imports, captures or other credentials.",
                    );
                }
                job.config["_runtime"]["signIn"] = json!(marker);
            }
            if let Some(input) = review {
                job.review = Some(
                    match prompts::automatic::Automatic::parse(&app, input, &job) {
                        Ok(review) => review,
                        Err(error) => return option_error(error),
                    },
                );
            }
            if !job.options.landing_pages.is_empty()
                && job.config["crawler"]["robots_simulation"].is_object()
            {
                return option_error("Choose a saved audit without a robots.txt simulation.");
            }
            if let Some(input) = search_console {
                use search_console::{Input, Snapshot};
                let Ok(input) = serde_json::from_value::<Input>(input) else {
                    return option_error(
                        "Choose a Pages.csv file or a Search Console property and dates.",
                    );
                };
                job.search_console = Some(match input {
                    Input::Csv { input } => match Snapshot::csv(&input) {
                        Ok(snapshot) => snapshot,
                        Err(error) => {
                            return fail(
                                StatusCode::BAD_REQUEST,
                                "search-console",
                                error.to_string(),
                            );
                        }
                    },
                    Input::Google(request) => {
                        let url = job.options.url.clone();
                        match search_console_request(&app, move |session, cancelled| {
                            session.performance(&url, request, cancelled)
                        })
                        .await
                        {
                            Ok(snapshot) => snapshot,
                            Err(response) => return response,
                        }
                    }
                });
            }
            return match start_manual_run(app, job, confirmed) {
                Ok(v) => accepted_run(v),
                Err(r) => *r,
            };
        }
        if path == "/api/runs/current" {
            let mut s = app.inner.lock().unwrap();
            if method == "GET" {
                s.expire_result();
                let mut current = json!({"run":if app.active.load(Ordering::SeqCst){s.state.clone()}else{Value::Null}});
                if let Some(id) = s.temporary_id() {
                    current["temporaryRunId"] = json!(id);
                }
                return good(current);
            }
            if method == "DELETE" {
                if !app.active.load(Ordering::SeqCst) {
                    return StatusCode::NO_CONTENT.into_response();
                }
                if field(&query, "runId").is_some_and(|id| s.state["runId"] != id) {
                    return fail(
                        StatusCode::CONFLICT,
                        "run-changed",
                        "Another audit is running. Nothing was cancelled.",
                    );
                }
                s.cancel.store(true, Ordering::SeqCst);
                s.state["activity"] = json!("Cancelling audit…");
                notify(&app, s.state.clone());
                return (StatusCode::ACCEPTED, axum::Json(json!({"cancelled":true})))
                    .into_response();
            }
        }
        if seg.len() >= 3 && seg[1] == "runs" {
            let id = seg[2];
            let export_format = field(&query, "format").unwrap_or("html");
            if seg.get(3) == Some(&"export")
                && method == "GET"
                && matches!(
                    export_format,
                    "json" | "json.gz" | "html" | "markdown" | "llm"
                )
            {
                let source = {
                    let mut session = app.inner.lock().unwrap();
                    if session.state["runId"] != id {
                        return api_error(
                            StatusCode::NOT_FOUND,
                            "not-found",
                            format!("Run {id} was not found."),
                            Some("Only the current or most recent run is kept."),
                            None,
                        );
                    }
                    session.expire_result();
                    session.result.clone()
                };
                let Some(source) = source else {
                    return fail(
                        StatusCode::NOT_FOUND,
                        "not-found",
                        format!("The result of run {id} was not found."),
                    );
                };
                if export_format == "html" {
                    return html_download(&app, id, source, true).await;
                }
                if matches!(export_format, "markdown" | "llm") {
                    return text_download(&app, id, source, export_format, true).await;
                }
                let store = app.store.clone();
                if export_format == "json" {
                    return retained_json_download(&app, id, source).await;
                }
                return gzip_download(&app, id, move || retained_gzip_file(source, &store)).await;
            }
            let mut s = app.inner.lock().unwrap();
            if s.state["runId"] != id {
                return api_error(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    format!("Run {id} was not found."),
                    Some("Only the current or most recent run is kept."),
                    None,
                );
            }
            if seg.len() == 3 && method == "GET" {
                return good(s.state.clone());
            }
            s.expire_result();
            let missing_result = || {
                api_error(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    format!("The result of run {id} was not found."),
                    if seg.get(3) == Some(&"result") {
                        Some("Finished runs are kept for 15 minutes or until the next one.")
                    } else {
                        None
                    },
                    None,
                )
            };
            let already_saved = !s.state["auditId"].is_null();
            let Some(report) = s.result.as_ref() else {
                return missing_result();
            };
            if seg.get(3) == Some(&"search-console") {
                let report = report.clone();
                drop(s);
                return report
                    .search_results(&app.store)
                    .map(good)
                    .unwrap_or_else(option_error);
            }
            if seg.get(3) == Some(&"crawl")
                && method == "GET"
                && field(&query, "view") == Some("detail")
            {
                return match crawl_url_detail_request(&query) {
                    Ok(request) => crawl_url_detail_response(
                        report.crawl_url_detail(&app.store, request),
                        request.section,
                    ),
                    Err(error) => *error,
                };
            }
            let saving = seg.get(3) == Some(&"save") && method == "POST";
            if saving && already_saved {
                return api_error(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    format!("An unsaved result for run {id} was not found."),
                    Some("It was already saved, or it is no longer retained."),
                    None,
                );
            }
            let drill_down =
                seg.len() == 6 && seg[3] == "rules" && seg[5] == "pages" && method == "GET";
            if seg.get(3) == Some(&"result") && method == "GET" {
                let state = s.state.clone();
                let report = report.clone();
                drop(s);
                return match report_file(|out| report.write_detail(&app.store, id, &state, out)) {
                    Ok(file) => detail_body(file),
                    Err(e) => fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "report-error",
                        e.to_string(),
                    ),
                };
            }
            if drill_down {
                return rule_pages(report, &app.store, seg[4], &query);
            }
            if seg.get(3) == Some(&"crawl") {
                let report = report.clone();
                drop(s);
                return crawl_inventory(&report, &app.store, id, &query, None, &|_, _| {});
            }
            if seg.get(3) == Some(&"export") && method == "GET" {
                return invalid_export(export_format);
            }
            if saving {
                return match report.save(&app.store) {
                    Ok(audit_id) => {
                        s.state["auditId"] = json!(audit_id);
                        s.result = Some(RetainedReport::Saved(audit_id.clone()));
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
            let list = if field(&query, "includeValidation") == Some("false") {
                Store::list_ordinary
            } else {
                Store::list_with_status
            };
            return match list(
                &app.store,
                field(&query, "domain").filter(|s| !s.is_empty()),
                field(&query, "status").filter(|s| !s.is_empty()),
                limit,
                offset,
            ) {
                Ok(v) => good(json!(v)),
                Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
            };
        }
        if seg.len() >= 3 && seg[1] == "audits" {
            let id = seg[2];
            if !valid_id(id) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid-id",
                    format!("\"{id}\" is not an audit id."),
                    Some("Audit ids look like 2026-09-03-a1b2c3. GET /api/audits lists them."),
                    None,
                );
            }
            if seg.len() == 4 && seg[3] == "crawl-metrics" && method == "GET" {
                let (store, audit) = (app.store.clone(), id.to_owned());
                return match tokio::task::spawn_blocking(move || store.crawl_metrics(&audit)).await
                {
                    Ok(Ok(value)) => good(value),
                    Ok(Err(err)) => fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        err.to_string(),
                    ),
                    Err(err) => fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        err.to_string(),
                    ),
                };
            }
            if seg.len() == 4 && seg[3] == "captures" && matches!(method.as_str(), "GET" | "DELETE")
            {
                if method == "GET" && field(&query, "export") == Some("wacz") {
                    let store = app.store.clone();
                    let audit = id.to_owned();
                    return archive_download(&app, id, "application/wacz", "wacz", move || {
                        let db = store.connection()?;
                        let file =
                            report_file(|out| crate::captures::wacz::export(&db, &audit, out))?;
                        let length = file.metadata()?.len();
                        Ok((file, length))
                    })
                    .await;
                }
                if method == "GET" && field(&query, "export") == Some("warc") {
                    let store = app.store.clone();
                    let audit = id.to_owned();
                    return archive_download(&app, id, "application/warc", "warc", move || {
                        let db = store.connection()?;
                        let file = report_file(|out| crate::captures::export(&db, &audit, out))?;
                        let length = file.metadata()?.len();
                        Ok((file, length))
                    })
                    .await;
                }
                return private_evidence(&app.store, id, &query, method == "DELETE")
                    .unwrap_or_else(option_error);
            }
            if seg.len() == 4 && seg[3] == "search-console" {
                return search_console::saved_results(&app.store, id)
                    .map(good)
                    .unwrap_or_else(option_error);
            }
            if seg.len() == 4 && seg[3] == "evidence" {
                return evidence_request(app.store.clone(), id.into(), query, req).await;
            }
            if seg.len() == 4 && seg[3] == "validation" && matches!(method.as_str(), "GET" | "POST")
            {
                return dispatch_validation(app, id, &query, req).await;
            }
            if seg.len() == 6 && seg[3] == "rules" && seg[5] == "pages" && method == "GET" {
                return rule_pages(
                    &RetainedReport::Saved(id.into()),
                    &app.store,
                    seg[4],
                    &query,
                );
            }
            if seg.get(3) == Some(&"crawl") {
                if method == "GET" && field(&query, "view") == Some("detail") {
                    return match crawl_url_detail_request(&query) {
                        Ok(request) => crawl_url_detail_response(
                            app.store.crawl_url_detail(id, request),
                            request.section,
                        ),
                        Err(error) => *error,
                    };
                }
                if let Some(against) = field(&query, "against") {
                    if !valid_id(against) || against == id {
                        return option_error("Choose a different saved crawl to compare.");
                    }
                    if let Err(e) = crate::explorer::InventoryQuery::parse(|key| field(&query, key))
                    {
                        return option_error(e);
                    }
                    let mapping =
                        match crate::explorer::history::Mapping::parse(field(&query, "urlMap")) {
                            Ok(v) => v,
                            Err(e) => return option_error(e),
                        };
                    return match streamed_crawl_comparison(
                        app.store.clone(),
                        id.into(),
                        against.into(),
                        query.clone(),
                        mapping,
                    )
                    .await
                    {
                        Ok(Some(response)) => response,
                        Ok(None) => crawl_unavailable(),
                        Err(e) => {
                            fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
                        }
                    };
                }
                return crawl_inventory(
                    &RetainedReport::Saved(id.into()),
                    &app.store,
                    id,
                    &query,
                    None,
                    &|_, _| {},
                );
            }
            let comparing = seg.get(3) == Some(&"compare") && method == "GET";
            let against = field(&query, "against");
            if comparing && field(&query, "view") == Some("findings") {
                let Some(previous) = against.filter(|value| valid_id(value) && *value != id) else {
                    return option_error("Choose a different saved audit to compare.");
                };
                let offset = match bounded(&query, "offset", 0, 0, 100_000_000) {
                    Ok(n) => n,
                    Err(error) => return *error,
                };
                let filter = field(&query, "change").unwrap_or_default();
                if !matches!(
                    filter,
                    "" | "new" | "persistent" | "resolved" | "unverified" | "unconfirmed"
                ) {
                    return option_error("Choose a supported URL finding group.");
                }
                let (store, current, previous, filter) = (
                    app.store.clone(),
                    id.to_owned(),
                    previous.to_owned(),
                    filter.to_owned(),
                );
                return match tokio::task::spawn_blocking(move || {
                    store.compare_findings(&current, &previous, &filter, offset)
                })
                .await
                {
                    Ok(Ok(value)) => good(value),
                    Ok(Err(error)) => option_error(error),
                    Err(error) => fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        error.to_string(),
                    ),
                };
            }
            let comparison_failure = if comparing && against.is_none_or(valid_id) {
                match app.store.compare_dashboard(id, against) {
                    Ok(value) => return good(value),
                    Err(error) => Some(error),
                }
            } else {
                None
            };
            let exporting = seg.get(3) == Some(&"export") && method == "GET";
            if exporting && matches!(field(&query, "format"), Some("markdown" | "llm")) {
                return text_download(
                    &app,
                    id,
                    RetainedReport::Saved(id.to_owned()),
                    field(&query, "format").unwrap_or("llm"),
                    false,
                )
                .await;
            }
            if exporting && field(&query, "format").unwrap_or("html") == "html" {
                return html_download(&app, id, RetainedReport::Saved(id.to_owned()), false).await;
            }
            if exporting && field(&query, "format") == Some("json.gz") {
                let store = app.store.clone();
                let audit_id = id.to_owned();
                return gzip_download(&app, id, move || {
                    store.spool_gzip_json_report(&audit_id, false)
                })
                .await;
            }
            if exporting && field(&query, "format") == Some("json") {
                match app.store.spool_json_report(id) {
                    Ok(Some((file, length))) => {
                        return export_attachment(
                            json_file_body(file, length),
                            "application/json; charset=utf-8",
                            "json",
                            id,
                        );
                    }
                    Err(e) if e.to_string() == "not-found" => {
                        return fail(
                            StatusCode::NOT_FOUND,
                            "not-found",
                            format!("Audit {id} was not found."),
                        );
                    }
                    Ok(None) | Err(_) => {
                        return fail(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "export-error",
                            "The JSON export could not be prepared.",
                        );
                    }
                }
            }
            if exporting {
                return invalid_export(field(&query, "format").unwrap_or_default());
            }
            if seg.len() == 3 && method == "GET" {
                let Ok(slot) = app.json_slots.clone().acquire_owned().await else {
                    return fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        "History unavailable",
                    );
                };
                let store = app.store.clone();
                let id = id.to_owned();
                let priorities = field(&query, "view") == Some("priorities");
                return tokio::task::spawn_blocking(move || {
                    let _slot = slot;
                    let response = if priorities {
                        store.dashboard_priorities(&id).map(good)
                    } else {
                        report_file(|out| store.write_detail(&id, out)).map(detail_body)
                    };
                    match response {
                        Ok(response) => response,
                        Err(e) if e.to_string() == "not-found" => api_error(
                            StatusCode::NOT_FOUND,
                            "not-found",
                            format!("Audit {id} was not found."),
                            Some("GET /api/audits lists the stored audits."),
                            None,
                        ),
                        Err(e) => fail(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "report-error",
                            e.to_string(),
                        ),
                    }
                })
                .await
                .unwrap_or_else(|_| {
                    fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "report-error",
                        "Could not prepare the report.",
                    )
                });
            }
            if let Err(e) = app.store.check_report_history(id) {
                if e.to_string() != "not-found" {
                    return fail(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "report-error",
                        e.to_string(),
                    );
                }
                return api_error(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    format!("Audit {id} was not found."),
                    None,
                    None,
                );
            }
            if seg.len() == 3 && method == "DELETE" {
                let mut session = app.inner.lock().unwrap();
                session.expire_result();
                if matches!(session.result.as_ref(), Some(RetainedReport::Saved(saved)) if saved == id)
                {
                    // The recent-run routes remain available even when its history entry is deleted.
                    let file = report_file(|writer| {
                        app.store.read_agent_report(id, |reader| {
                            io::copy(reader, writer)?;
                            Ok(())
                        })
                    });
                    let file = match file {
                        Ok(file) => file,
                        Err(error) => {
                            return fail(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "internal",
                                error.to_string(),
                            );
                        }
                    };
                    session.result = Some(RetainedReport::Temporary(Arc::new(Mutex::new(file))));
                }
                return match app.store.delete(id) {
                    Ok(_) => {
                        if let Ok(mut cache) = app.architecture.lock()
                                && cache.as_ref().is_some_and(|view| matches!(&view.key, ArchitectureKey::Saved(key) if key == id)) {
                                    *cache = None;
                                }
                        StatusCode::NO_CONTENT.into_response()
                    }
                    Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
                };
            }
            if comparing {
                if let Some(against) = against
                    && !valid_id(against)
                {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        "invalid-id",
                        format!("\"{against}\" is not an audit id."),
                        Some("Audit ids look like 2026-09-03-a1b2c3. GET /api/audits lists them."),
                        None,
                    );
                }
                return fail(
                    StatusCode::NOT_FOUND,
                    "not-found",
                    comparison_failure
                        .expect("valid comparison was attempted")
                        .to_string(),
                );
            }
        }
        if path == "/api/domains" && method == "GET" {
            let Ok(preparation) = app.json_slots.clone().acquire_owned().await else {
                return fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "History unavailable",
                );
            };
            let result = tokio::task::spawn_blocking(move || {
                let _preparation = preparation;
                report_file(|out| app.store.write_domains(out))
            })
            .await;
            return match result {
                Ok(Ok(file)) => detail_body(file),
                Ok(Err(e)) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
                Err(_) => fail(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "History unavailable",
                ),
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
        return api_error(
            StatusCode::NOT_FOUND,
            "unknown-route",
            format!("No route matches {path}."),
            Some("GET /api lists the routes."),
            None,
        );
    }
    if method != "GET" && method != "HEAD" {
        return fail(
            StatusCode::METHOD_NOT_ALLOWED,
            "method-not-allowed",
            "Static assets require GET or HEAD",
        );
    }
    let is_license = path == "/license";
    let read_document = is_license
        && field(&query, "format") != Some("text")
        && req
            .headers()
            .get(header::ACCEPT)
            .and_then(|h| h.to_str().ok())
            .is_some_and(|accept| accept.split(',').any(|entry| entry.trim() == "text/html"));
    let page_title = workbench_title(&path).or(read_document.then_some("MIT License"));
    let (body, mime) = if let Some(title) = page_title {
        let content = match path.as_str() {
            "/license" => license_content(include_str!("../LICENSE")),
            "/donate" => crate::donation::page(),
            _ => "<p class=\"route-loading\" role=\"status\">Loading workspace…</p>".into(),
        };
        (
            Body::from(workbench_page(title, &content)),
            "text/html; charset=utf-8",
        )
    } else if is_license {
        (
            Body::from(&include_bytes!("../LICENSE")[..]),
            "text/plain; charset=utf-8",
        )
    } else if let Some((content, mime)) = workbench_asset(&path) {
        (Body::from(content), mime)
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut r = Response::new(if method == "HEAD" {
        Body::empty()
    } else {
        body
    });
    if is_license {
        r.headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Accept"));
    }
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if page_title.is_some() {
        r.headers_mut().insert(
            header::SET_COOKIE,
            HeaderValue::from_str(&format!(
                "sonjoo_token={}; HttpOnly; SameSite=Strict; Path=/",
                app.token
            ))
            .unwrap(),
        );
        r.headers_mut()
            .insert("x-frame-options", HeaderValue::from_static("DENY"));
        r.headers_mut().insert("content-security-policy", HeaderValue::from_static(
            "default-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
        ));
    }
    r
}
pub async fn serve(port: u16, no_open: bool) -> Result<()> {
    serve_with(port, no_open, false, None).await
}
pub async fn serve_with(
    port: u16,
    no_open: bool,
    verbose: bool,
    initial: Option<AuditOptions>,
) -> Result<()> {
    serve_with_initial_depth(port, no_open, verbose, initial, None).await
}

pub async fn serve_with_initial_depth(
    port: u16,
    no_open: bool,
    verbose: bool,
    initial: Option<AuditOptions>,
    max_depth: Option<usize>,
) -> Result<()> {
    let initial = initial.map(|options| {
        let mut config = crate::config::default_config();
        if let Some(depth) = max_depth {
            config["crawler"]["max_depth"] = json!(depth);
        }
        DashboardRun::new(options, config)
    });
    serve_dashboard(port, no_open, verbose, initial, false).await
}

pub async fn serve_desktop() -> Result<()> {
    serve_dashboard(0, true, false, None, true).await
}

fn startup_help(anchor: &str, action: &str) -> String {
    format!(
        "{action} https://sajaddehshiri.ir/sonjoo-seo-audit/resources/troubleshooting/#{anchor}"
    )
}

fn bind_failure(error: std::io::Error, port: u16) -> anyhow::Error {
    use std::io::ErrorKind;
    let other = if port == 7361 { 7362 } else { 7361 };
    let (anchor, cause) = match error.kind() {
        ErrorKind::AddrInUse => ("port-already-in-use", "Port already in use"),
        ErrorKind::PermissionDenied => (
            "port-permission-denied",
            "Permission denied binding to this port",
        ),
        _ => return error.into(),
    };
    let advice = startup_help(
        anchor,
        &format!("{cause} ({error}). Try sonjoo serve --port {other}."),
    );
    anyhow::Error::new(error).context(advice)
}

#[test]
fn startup_guidance_matches_docs() {
    use std::io::ErrorKind;
    let docs =
        include_str!("../docs/site/src/content/docs/resources/troubleshooting.md").to_lowercase();
    for kind in [ErrorKind::AddrInUse, ErrorKind::PermissionDenied] {
        let err = bind_failure(std::io::Error::new(kind, "original cause"), 7361);
        assert!(err.to_string().contains("original cause"));
        assert!(err.to_string().contains("--port 7362"));
        assert!(
            docs.contains(
                &err.to_string()
                    .split('#')
                    .next_back()
                    .unwrap()
                    .replace('-', " ")
            )
        );
    }
}

async fn serve_dashboard(
    port: u16,
    no_open: bool,
    verbose: bool,
    initial: Option<DashboardRun>,
    desktop: bool,
) -> Result<()> {
    let store = Store::open()?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| bind_failure(e, port))?;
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
        active: Arc::new(AtomicBool::new(false)),
        streams: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        export_slots: Arc::new(Semaphore::new(2)),
        html_slots: Arc::new(Semaphore::new(2)),
        json_slots: Arc::new(Semaphore::new(1)),
        pdf_slot: Arc::new(Semaphore::new(1)),
        extraction_preview_slots: Arc::new(Semaphore::new(2)),
        picker_samples: PickerSamples::default(),
        architecture: Arc::new(Mutex::new(None)),
        ai: Arc::default(),
        analytics: Arc::default(),
        sheets: Arc::default(),
        sheet_preview: Arc::default(),
        search_console: Arc::default(),
        stream_shutdown: watch::channel(false).0,
        verbose,
        desktop,
    };
    if let Some(job) = initial {
        start_manual_run(app.clone(), job, None)
            .map_err(|_| anyhow::anyhow!("The initial audit options are not valid"))?;
    }
    let file = storage::home().join(if desktop {
        DESKTOP_CONNECTION_FILE
    } else {
        "serve.json"
    });
    let content = serde_json::to_vec_pretty(
        &json!({"port":port,"token":token,"pid":std::process::id(),"startedAt":engine::now()}),
    )?;
    (|| -> std::io::Result<()> {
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
        handle.write_all(&content)
    })().map_err(|error| {
        let advice=startup_help("connection-file-unwritable",&format!("Cannot write the dashboard connection file ({error}). Check write permissions and free space in SONJOO_HOME."));
        anyhow::Error::new(error).context(advice)
    })?;
    println!("{} — http://127.0.0.1:{port}", crate::PRODUCT_NAME);
    if !no_open {
        let warn = move |cause: String| {
            eprintln!(
                "{cause}. {}",
                startup_help(
                    "browser-launch-failed",
                    &format!("Dashboard running. Open http://127.0.0.1:{port}/ manually.")
                )
            )
        };
        match desktop::open_browser(port) {
            Ok(Some(mut launcher)) => {
                // Some launchers wait for the user to close the browser.
                std::thread::spawn(move || match launcher.wait() {
                    Ok(status) if !status.success() => {
                        warn(format!("Browser launcher exited with {status}"))
                    }
                    Err(error) => warn(error.to_string()),
                    _ => {}
                });
            }
            Ok(None) => {}
            Err(error) => warn(format!("{error:#}")),
        }
    }
    let shutdown_app = app.clone();
    let active = app.active.clone();
    let mut desktop_stop = app.stream_shutdown.subscribe();
    let shutdown_file = file.clone();
    let schedule_app = app.clone();
    let schedule_worker = tokio::spawn(async move {
        let mut shutdown = schedule_app.stream_shutdown.subscribe();
        let mut ticks = tokio::time::interval(Duration::from_secs(5));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = ticks.tick() => {
                    let app = schedule_app.clone();
                    match tokio::task::spawn_blocking(move || start_due_schedule(&app)).await {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => eprintln!("Local crawl scheduler: {error}"),
                        Err(error) => eprintln!("Local crawl scheduler task: {error}"),
                    }
                }
            }
        }
    });
    let outcome = axum::serve(
        listener,
        Router::new().fallback(any(dispatch)).with_state(app),
    )
    .with_graceful_shutdown(async move {
        tokio::select! {
            _ = termination_signal(), if !desktop || cfg!(unix) => {},
            _ = desktop_stop.wait_for(|stop| *stop), if desktop => {},
        }
        shutdown_app.stream_shutdown.send_replace(true);
        shutdown_app
            .inner
            .lock()
            .unwrap()
            .cancel
            .store(true, Ordering::Relaxed);
        if !desktop {
            let _ = std::fs::remove_file(&shutdown_file);
        }
        if !desktop || cfg!(unix) {
            tokio::spawn(async move {
                termination_signal().await;
                let _ = std::fs::remove_file(shutdown_file);
                std::process::exit(130);
            });
        }
    })
    .await;
    schedule_worker.abort();
    while desktop && active.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = std::fs::remove_file(file);
    outcome?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_memory_is_a_checked_per_run_maximum() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let url = "https://example.test/";
        let resolve = |body: Value| {
            resolve_dashboard_run(&store, &body)
                .map(|job| crate::config::crawl_memory_budget(&job.config).unwrap())
        };
        assert_eq!(
            resolve(json!({"url":url})).unwrap(),
            crate::resource::AUTOMATIC
        );
        assert_eq!(
            resolve(json!({"url":url,"memoryGiB":2.5})).unwrap(),
            2684354560
        );
        #[cfg(target_pointer_width = "64")]
        assert_eq!(
            resolve(json!({"url":url,"options":{"memoryGiB":8.25}})).unwrap(),
            8858370048
        );
        for bad in [
            json!(-1),
            json!(2.49),
            json!("4"),
            json!(false),
            json!(17179869184_u64),
        ] {
            assert!(resolve(json!({"url":url,"memoryGiB":bad})).is_err());
        }
        assert!(
            resolve(json!({"url":url,"config":{"crawler":{"memory_budget_bytes":536870912}}}))
                .is_err()
        );
        for (body, accepted) in [
            (r#"{"memoryGiB":2.4999999999999999}"#, false),
            (r#"{"options":{"memoryGiB":24999999999999999e-16}}"#, false),
            (r#"{"options":{"memoryGiB":0.025e2}}"#, true),
            (r#"{"memoryGiB":2.5000000000000001}"#, true),
        ] {
            let value = serde_json::from_str(body).unwrap();
            assert_eq!(
                check_memory_minimum(&value, body.as_bytes()).is_ok(),
                accepted
            );
        }
        for bytes in [536870912_u64, 2147483648, 2684354560] {
            let config = json!({"crawler":{"memory_budget_bytes":bytes}});
            assert_eq!(crate::config::crawl_memory_budget(&config).unwrap(), bytes);
        }
    }

    #[test]
    fn maximum_depth_overrides_and_clears_defaults_and_profile_configuration() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        profiles::create(
            &store,
            serde_json::from_value(json!({
                "url":"https://example.test/","name":"Depth","isDefault":true,
                "options":{"crawl":true},"config":{"crawler":{"max_depth":2}}
            }))
            .unwrap(),
        )
        .unwrap();
        let url = "https://example.test/guide";
        for (request, expected) in [
            (json!({"url":url}), Some(2)),
            (json!({"url":url,"maxDepth":0}), Some(0)),
            (json!({"url":url,"options":{"maxDepth":null}}), None),
            (
                json!({"url":url,"useSiteProfile":false,"crawl":true,"maxDepth":null,
                    "config":{"crawler":{"max_depth":4}}}),
                None,
            ),
        ] {
            let run = resolve_dashboard_run(&store, &request).unwrap();
            assert_eq!(run.options.crawl_depth_limit(&run.config), expected);
        }
        for depth in [json!(-1), json!(1.5), json!(10_001), json!("2")] {
            assert!(resolve_dashboard_run(&store, &json!({"url":url,"maxDepth":depth})).is_err());
        }
    }

    #[test]
    fn profile_extractions_are_reused_isolated_overridden_and_frozen() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let extraction = json!([{
            "name":"Offers","method":"css","expression":".offer","output":"text",
            "source":"original","multiple":true
        }]);
        let profile = profiles::create(
            &store,
            serde_json::from_value(json!({
                "url":"https://example.test/","name":"Catalog","isDefault":true,
                "config":{"custom":{"extract":extraction}}
            }))
            .unwrap(),
        )
        .unwrap();
        let initial =
            resolve_dashboard_run(&store, &json!({"url":"https://example.test/catalog"})).unwrap();
        assert_eq!(initial.config["custom"]["extract"], extraction);
        for request in [
            json!({"url":"https://example.test:8443/catalog"}),
            json!({"url":"https://example.test/catalog","config":{"custom":{"extract":[]}}}),
        ] {
            let run = resolve_dashboard_run(&store, &request).unwrap();
            assert_eq!(run.config["custom"]["extract"], json!([]));
        }
        let shorthand = json!([{"name":"Heading","selector":"h1","multiple":true}]);
        let other = profiles::create(
            &store,
            serde_json::from_value(json!({
                "url":"https://example.test/","name":"CSS shorthand",
                "config":{"custom":{"extract":shorthand}}
            }))
            .unwrap(),
        )
        .unwrap();
        let bounded = resolve_dashboard_run(
            &store,
            &json!({"url":"https://example.test/catalog","profileId":other.id}),
        )
        .unwrap();
        assert_eq!(other.config["custom"]["extract"], shorthand);
        assert_eq!(bounded.config["custom"]["extract"][0]["method"], "css");
        assert_eq!(bounded.config["custom"]["extract"][0]["selector"], "h1");
        let audit_id = store
            .save(
                &json!({"url":initial.options.url,"categoryResults":[],"crawledPages":1,
                    "timestamp":engine::now(),"run":{"effectiveOptions":initial.options,
                    "effectiveConfig":initial.config,"siteProfile":initial.site_profile}}),
                "dashboard",
            )
            .unwrap();
        for invalid in [
            json!({"extract":null}),
            json!({"search":[]}),
            json!({"extract":[{"name":"Bad CSS","method":"css","expression":"h2["}]}),
            json!({"extract":vec![json!({"name":"Legacy","selector":"h1"});
                                   crate::custom::MAX_EXTRACTION_RULES + 1]}),
            json!({"extract":[{"name":"Example","selector":"h1"},
                              {"name":" example ","method":"css","expression":"h2"}]}),
            json!({"extract":[{"selector":"h1"}]}),
        ] {
            let input = serde_json::from_value(json!({"config":{"custom":invalid}})).unwrap();
            assert!(profiles::update(&store, profile.id, input).is_err());
        }
        assert_eq!(
            profiles::get(&store, profile.id).unwrap().unwrap().config["custom"]["extract"],
            extraction
        );
        profiles::update(
            &store,
            profile.id,
            serde_json::from_value(json!({"config":{"custom":{"extract":[]}}})).unwrap(),
        )
        .unwrap();
        let replay = resolve_dashboard_run(
            &store,
            &json!({"url":"https://example.test/catalog","sourceAuditId":audit_id}),
        )
        .unwrap();
        assert_eq!(replay.config["custom"]["extract"], extraction);
        let next =
            resolve_dashboard_run(&store, &json!({"url":"https://example.test/catalog"})).unwrap();
        assert_eq!(next.config["custom"]["extract"], json!([]));
    }

    #[test]
    fn profile_selection_and_temporary_overrides_are_origin_scoped() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let profile = profiles::create(
            &store,
            serde_json::from_value(json!({
                "url":"https://example.test/entry","name":"Production","isDefault":true,
                "options":{"crawl":true,"maxPages":32,"maxDuration":60,"categories":["core"]},
                "config":{"crawler":{"exclude":["/drafts/**"]},"rules":{"enable":["core-*"]}}
            }))
            .unwrap(),
        )
        .unwrap();

        let run = resolve_dashboard_run(
            &store,
            &json!({"url":"https://example.test/other",
            "maxPages":7,"maxDuration":null,"config":{"crawler":{"exclude":[]}}}),
        )
        .unwrap();
        assert_eq!(run.options.url, "https://example.test/other");
        assert!(run.options.crawl);
        assert_eq!(run.options.max_pages, 7);
        assert_eq!(run.options.max_duration, None);
        assert_eq!(run.config["crawler"]["exclude"], json!([]));
        assert_eq!(run.config["rules"]["enable"], json!(["core-*"]));
        assert_eq!(run.site_profile.unwrap()["id"], profile.id);
        assert_eq!(
            profiles::get(&store, profile.id).unwrap().unwrap().options["maxPages"],
            32
        );

        let other =
            resolve_dashboard_run(&store, &json!({"url":"https://example.test:8443/other"}))
                .unwrap();
        assert!(other.site_profile.is_none());
        assert_eq!(other.options.max_pages, 50);
        assert!(other.options.measure_cwv);
        let rejected = resolve_dashboard_run(
            &store,
            &json!({"url":"https://example.test:8443/",
            "profileId":profile.id}),
        )
        .err()
        .unwrap();
        assert_eq!(rejected.status(), StatusCode::NOT_FOUND);
        let baseline = resolve_dashboard_run(
            &store,
            &json!({"url":"https://example.test/","useSiteProfile":false}),
        )
        .unwrap();
        assert!(!baseline.options.crawl);
        assert!(baseline.site_profile.is_none());
    }

    #[test]
    fn frozen_reruns_replay_snapshots_and_explicit_scope_replaces_saved_lists() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let profile = profiles::create(
            &store,
            serde_json::from_value(json!({
                "url":"https://example.test/","name":"List","isDefault":true,
                "options":{"urlList":"https://example.test/a\nhttps://example.test/b"},
                "config":{"crawler":{"include":["/a","/b"]}}
            }))
            .unwrap(),
        )
        .unwrap();
        let initial =
            resolve_dashboard_run(&store, &json!({"url":"https://example.test/"})).unwrap();
        assert_eq!(initial.options.seed_urls.len(), 2);
        let one = resolve_dashboard_run(
            &store,
            &json!({"url":"https://example.test/a","crawl":false,"urlList":null}),
        )
        .unwrap();
        assert!(one.options.seed_urls.is_empty());
        assert!(!one.options.crawl);
        let mixed = resolve_dashboard_run(
            &store,
            &json!({"urlList":"https://example.test/a\nhttps://example.test:8443/c"}),
        )
        .unwrap();
        assert!(mixed.site_profile.is_none());
        assert_eq!(mixed.options.seed_urls.len(), 2);

        let source_report = json!({"url":initial.options.url,"categoryResults":[],"crawledPages":2,
            "timestamp":engine::now(),"run":{"effectiveOptions":initial.options,"effectiveConfig":initial.config,
                "siteProfile":initial.site_profile}});
        let audit_id = store.save(&source_report, "dashboard").unwrap();
        profiles::update(
            &store,
            profile.id,
            serde_json::from_value(json!({
                "name":"New scope","options":{"crawl":true,"maxPages":99},
                "config":{"crawler":{"include":["/new"]}}
            }))
            .unwrap(),
        )
        .unwrap();
        let replay = resolve_dashboard_run(
            &store,
            &json!({"url":"https://example.test/a","sourceAuditId":audit_id}),
        )
        .unwrap();
        assert_eq!(replay.options.seed_urls.len(), 2);
        assert_eq!(replay.config["crawler"]["include"], json!(["/a", "/b"]));
        assert_eq!(replay.site_profile.unwrap()["name"], "List");
        assert_eq!(store.raw(&audit_id).unwrap(), source_report);
        let rejected = resolve_dashboard_run(
            &store,
            &json!({"sourceAuditId":audit_id,
            "urlList":"https://example.test/a\nhttps://example.test:8443/c"}),
        )
        .err()
        .unwrap();
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn temporary_reports_and_fix_validation_use_the_captured_profile_settings() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let url = "https://example.test/a";
        let input = |pattern| {
            serde_json::from_value(json!({
                "url":url,"name":"Site crawl","isDefault":true,
                "options":{"crawl":true,"maxPages":7,"categories":["core"]},
                "config":{"crawler":{"exclude":[pattern]}}
            }))
            .unwrap()
        };
        let profile = profiles::create(&store, input("/old/**")).unwrap();
        let job = resolve_dashboard_run(&store, &json!({"url":url,"save":false})).unwrap();
        let mut run = job.options.profile();
        run["effectiveOptions"] = json!(job.options);
        run["effectiveConfig"] = job.config.clone();
        run["siteProfile"] = json!(job.site_profile);
        let title = json!({"ruleId":"core-title-present","status":"fail","score":0,"weight":25,
            "message":"Title is missing","details":{"pageUrl":url}});
        let report = json!({"url":url,"timestamp":engine::now(),"overallScore":0,"run":run,
            "coverage":{"pages":[url],"detail":"per-page"},"crawledPages":1,
            "extras":{"crawlIndex":{"scope":{"mode":"linked"},"rows":[{"url":url}]}},
            "categoryResults":[engine::category_result("core",vec![title])]});
        let state = json!({"args":job.options});
        let detail = storage::transient_detail_with_state(report.clone(), "local", &state);
        assert_eq!(detail["audit"]["run"]["siteProfile"]["id"], profile.id);
        assert_eq!(
            detail["audit"]["run"]["effectiveConfig"]["crawler"]["exclude"],
            json!(["/old/**"])
        );
        let id = store
            .save_with(&report, "dashboard", None, Some(&job.config))
            .unwrap();
        profiles::update(&store, profile.id, input("/new/**")).unwrap();
        let target = Target {
            rule_id: Some("core-title-present".into()),
            url: Some(url.into()),
        };
        let prepared = Prepared::prepare(&store, &id, &target, true).ok().unwrap();
        assert_eq!(
            prepared.plan.config["crawler"]["exclude"],
            json!(["/old/**"])
        );
        assert_eq!(store.raw(&id).unwrap(), report);
    }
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
mod interface_tests {
    use super::*;

    #[tokio::test]
    async fn saved_json_export_distinguishes_missing_archive_chunks_from_missing_audits() {
        let app = app();
        let report = json!({
            "url":"https://example.test/", "timestamp":engine::now(), "overallScore":65,
            "crawledPages":1001, "categoryResults":[]
        });
        let id = app.store.save(&report, "cli").unwrap();
        let paths =
            ["json", "json.gz"].map(|format| format!("/api/audits/{id}/export?format={format}"));
        let deleted = app
            .store
            .connection()
            .unwrap()
            .execute(
                "DELETE FROM native_audit_chunks WHERE audit_id=?1 AND ordinal=0",
                [&id],
            )
            .unwrap();
        assert_eq!(deleted, 1);
        for path in &paths {
            let response = dispatch_inner(app.clone(), request(path)).await;
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert!(!response.headers().contains_key(header::CONTENT_DISPOSITION));
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["error"]["code"],
                "export-error"
            );
        }

        assert!(app.store.delete(&id).unwrap());
        for path in &paths {
            let response = dispatch_inner(app.clone(), request(path)).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["error"]["code"],
                "not-found"
            );
        }
    }

    #[tokio::test]
    async fn gzip_download_holds_export_slot_until_body_is_dropped() {
        let app = app();
        let prepare = || {
            let store = app.store.clone();
            move || {
                retained_gzip_file(
                    RetainedReport::unsaved(
                        json!({"url":"https://example.test/","categoryResults":[]}),
                    ),
                    &store,
                )
            }
        };
        let first = gzip_download(&app, "test", prepare()).await;
        let second = gzip_download(&app, "test", prepare()).await;
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(second.status(), StatusCode::OK);
        assert_eq!(first.headers()[header::CONTENT_TYPE], "application/gzip");
        let busy = gzip_download(&app, "test", prepare()).await;
        assert_eq!(busy.status(), StatusCode::TOO_MANY_REQUESTS);
        drop(first);
        assert_eq!(
            gzip_download(&app, "test", prepare()).await.status(),
            StatusCode::OK
        );
    }

    fn app() -> App {
        let store =
            Store::at(std::env::temp_dir().join(format!("seo-http-{}.db", storage::id()))).unwrap();
        let (sender, _) = watch::channel(idle());
        App {
            store,
            inner: Arc::new(Mutex::new(Session {
                state: idle(),
                result: None,
                finished: None,
                cancel: Arc::new(AtomicBool::new(false)),
            })),
            sender,
            token: "testing-token".into(),
            port: 7360,
            started: Instant::now(),
            active: Arc::new(AtomicBool::new(false)),
            streams: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            export_slots: Arc::new(Semaphore::new(2)),
            html_slots: Arc::new(Semaphore::new(2)),
            json_slots: Arc::new(Semaphore::new(1)),
            pdf_slot: Arc::new(Semaphore::new(1)),
            extraction_preview_slots: Arc::new(Semaphore::new(2)),
            picker_samples: PickerSamples::default(),
            architecture: Arc::new(Mutex::new(None)),
            ai: Arc::default(),
            analytics: Arc::default(),
            sheets: Arc::default(),
            sheet_preview: Arc::default(),
            search_console: Arc::default(),
            stream_shutdown: watch::channel(false).0,
            verbose: false,
            desktop: false,
        }
    }
    #[test]
    fn automatic_review_requires_one_explicit_authorization_per_crawl() {
        let app = app();
        let opts = parse_run_args(&json!({"url":"https://example.test/","crawl":true})).unwrap();
        let job = DashboardRun::new(opts, json!({"crawler":{"record_text":true}}));
        assert!(job.review.is_none());
        let input = json!({"authorized":false,"path":"/","connectionId":"fixture",
            "plan":{"audit":"https://example.test/","provider":"lmstudio","model":"test","questions":["Intent?"],
             "requestLimit":14,"tokenLimit":100000,"ratePerMillion":0,"costCents":0}});
        let error = prompts::automatic::Automatic::parse(&app, input, &job)
            .err()
            .unwrap();
        assert!(error.to_string().contains("Authorize visible text"));
    }
    #[test]
    fn stale_confirmation_never_replaces_a_new_temporary_report() {
        let app = app();
        {
            let mut session = app.inner.lock().unwrap();
            session.state["runId"] = json!("new-run");
            session.result = Some(RetainedReport::InMemory(Arc::new(json!({}))));
        }
        for stale in ["none", "old-run"] {
            let job =
                resolve_dashboard_run(&app.store, &json!({"url":"https://example.test/"})).unwrap();
            let error = start_manual_run(app.clone(), job, Some(stale.into())).unwrap_err();
            assert_eq!(error.status(), StatusCode::CONFLICT);
            assert_eq!(app.inner.lock().unwrap().temporary_id(), Some("new-run"));
            assert!(!app.active.load(Ordering::SeqCst));
        }
    }

    fn request(path: &str) -> Request {
        Request::builder()
            .uri(path)
            .header("host", "127.0.0.1:7360")
            .header("x-sonjoo-token", "testing-token")
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn external_links_only_open_top_level_dashboard_pages() {
        let app = app();
        let navigation = |path: &str| {
            Request::builder()
                .uri(path)
                .header(header::HOST, "127.0.0.1:7360")
                .header("sec-fetch-site", "cross-site")
                .header("sec-fetch-mode", "navigate")
                .header("sec-fetch-dest", "document")
        };
        for path in ["/", "/settings", "/audits/2026-12-17-abc123"] {
            let response =
                dispatch_inner(app.clone(), navigation(path).body(Body::empty()).unwrap()).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()["x-frame-options"], "DENY");
            assert!(
                response.headers()[header::SET_COOKIE]
                    .to_str()
                    .unwrap()
                    .contains("HttpOnly; SameSite=Strict")
            );
        }
        for path in ["/api", "/api/info", "/api/events", "/workbench/app.js"] {
            let req = navigation(path)
                .header("x-sonjoo-token", "testing-token")
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                dispatch_inner(app.clone(), req).await.status(),
                StatusCode::FORBIDDEN,
                "{path}"
            );
        }
        for (name, value) in [
            ("sec-fetch-mode", "cors"),
            ("sec-fetch-dest", "iframe"),
            ("sec-fetch-dest", "empty"),
            ("host", "localhost:1234"),
            ("host", "external.example"),
            ("origin", "https://external.example"),
        ] {
            let mut req = navigation("/").body(Body::empty()).unwrap();
            req.headers_mut()
                .insert(name, HeaderValue::from_static(value));
            assert_eq!(
                dispatch_inner(app.clone(), req).await.status(),
                StatusCode::FORBIDDEN,
                "{name}={value}"
            );
        }
        let post = navigation("/").method("POST").body(Body::empty()).unwrap();
        assert_eq!(
            dispatch_inner(app, post).await.status(),
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn picker_samples_are_session_local_bounded_and_single_use() {
        let samples = PickerSamples::default();
        let oldest = samples.insert("old".into());
        let next = samples.insert("next".into());
        for _ in 0..3 {
            samples.insert("other".into());
        }
        assert!(samples.take(&oldest).is_none());
        assert!(PickerSamples::default().take(&next).is_none());
        assert_eq!(samples.take(&next).as_deref(), Some("next"));
        assert!(samples.take(&next).is_none());
        let expired = samples.insert("expired".into());
        samples.0.lock().unwrap().back_mut().unwrap().deadline = tokio::time::Instant::now();
        assert!(samples.take(&expired).is_none());
    }

    #[tokio::test]
    async fn extraction_preview_uses_authentication_validated_rules_and_bounded_samples() {
        let app = app();
        let path = "/api/extraction/preview";
        let sample = json!({
            "rule":{"name":"Titles","method":"css","expression":"h2",
                "source":"rendered","output":"text","multiple":true},
            "html":"<main><h2>One</h2><h2>Two</h2><script>window.payload = 'unused'</script></main>"
        });
        let preview = |body: &Value| {
            let mut req = request(path);
            *req.method_mut() = axum::http::Method::POST;
            req.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            *req.body_mut() = Body::from(body.to_string());
            req
        };
        for (remove_token, bad_origin, expected) in [(true, false, 401), (false, true, 403)] {
            let mut req = preview(&sample);
            if remove_token {
                req.headers_mut().remove("x-sonjoo-token");
            }
            if bad_origin {
                req.headers_mut().insert(
                    header::ORIGIN,
                    HeaderValue::from_static("https://unrelated.test"),
                );
            }
            assert_eq!(dispatch_inner(app.clone(), req).await.status(), expected);
        }
        assert_eq!(
            dispatch_inner(app.clone(), request(path)).await.status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        let response = dispatch_inner(app.clone(), preview(&sample)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let result: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(result["source"], "rendered");
        assert_eq!(result["status"], "matched");
        assert_eq!(result["values"], json!(["One", "Two"]));
        let mut invalid = sample.clone();
        invalid["rule"]["expression"] = json!("h2[");
        let result = dispatch_inner(app.clone(), preview(&invalid)).await;
        let value: Value =
            serde_json::from_slice(&to_bytes(result.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(value["status"], "invalid");
        assert_eq!(
            dispatch_inner(
                app.clone(),
                preview(&json!({"rule":sample["rule"],"url":"https://unrelated.test"}))
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
        let html = "a".repeat(crate::custom::MAX_EXTRACTION_INPUT_BYTES + 1);
        assert_eq!(
            dispatch_inner(app, preview(&json!({"rule":sample["rule"],"html":html})))
                .await
                .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
    #[test]
    fn contract_fixture_dashboard_bounds_and_options() {
        assert_eq!(bounded(&[], "limit", 10, 1, 100).unwrap(), 10);
        assert_eq!(
            bounded(&[("limit".into(), "0x10".into())], "limit", 10, 1, 100).unwrap(),
            16
        );
        assert!(bounded(&[("limit".into(), "1.5".into())], "limit", 10, 1, 100).is_err());
        assert!(
            parse_run_args(&json!({"url":"https://example.test","options":{"maxPages":false}}))
                .is_err()
        );
    }

    #[test]
    fn mobile_budget_round_trips_without_enabling_mobile() {
        let mut args = json!({"url":"https://example.com","crawl":true,"mobileBudget":"all"});
        assert!(!parse_run_args(&args).unwrap().mobile);
        args["mobile"] = json!(true);
        args["measureCwv"] = json!(true);
        for budget in [json!("all"), json!(30), json!(25)] {
            args["mobileBudget"] = budget.clone();
            assert_eq!(
                parse_run_args(&args).unwrap().profile()["mobileBudget"],
                budget
            );
        }
        args.as_object_mut().unwrap().remove("mobileBudget");
        assert_eq!(parse_run_args(&args).unwrap().profile()["mobileBudget"], 25);
        for invalid in [
            json!(0),
            json!(-1),
            json!(1.5),
            json!("30"),
            json!("any"),
            json!(null),
            json!(4294967296u64),
        ] {
            args["mobileBudget"] = invalid;
            assert!(parse_run_args(&args).is_err());
        }
    }

    #[test]
    fn nested_run_args_retain_top_level_url_and_types() {
        let opts=parse_run_args(&json!({"url":"https://example.com","ignored":"top-level ignored when nested","options":{"crawl":true,"maxPages":3,"discoverSitemaps":true}})).unwrap();
        assert_eq!(opts.url, "https://example.com/");
        assert!(opts.crawl);
        assert_eq!(opts.max_pages, 3);
        assert_eq!(opts.discover_sitemaps, Some(true));
        for v in [
            json!({"url":"https://example.com","maxPages":"3"}),
            json!({"url":"https://example.com","discoverSitemaps":"true"}),
            json!({"url":"https://example.com","maxDuration":9}),
            json!({"url":"https://example.com","categories":[1]}),
            json!({"url":"https://example.com","maxpages":3}),
            json!([]),
        ] {
            assert!(parse_run_args(&v).is_err());
        }
        assert_eq!(
            parse_run_args(&json!({"url":"https://example.com","maxPages":3.0}))
                .unwrap()
                .max_pages,
            3
        );
    }
    #[tokio::test]
    async fn domain_history_streams_sparse_sites_and_preserves_older_comparisons() {
        let app = app();
        let db = app.store.connection().unwrap();
        db.execute_batch(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<12)
             INSERT INTO audits(audit_id,domain,start_url,overall_score,started_at,status)
             SELECT n,'busy.test','https://busy.test/',n,'2026-01-03T00:00:00Z','completed' FROM seq;
             INSERT INTO audits(audit_id,domain,start_url,overall_score,started_at,status,source)
             VALUES ('old','old.test','https://old.test/',22,'2025-01-01 01:00:00','completed','cli'),
                    ('skip','old.test','https://old.test/',33,'2026-04-04 01:00:00','completed','validation'),
                    ('offset','offset.test','https://offset.test/',35,'2026-01-02T23:00:00-03:00','completed','cli');
             INSERT INTO audit_comparisons(current_audit_id,previous_audit_id,domain,score_delta,new_issues_count,fixed_issues_count)
             VALUES(12,1,'busy.test',11,0,1);"
        ).unwrap();
        let response = dispatch_inner(app.clone(), request("/api/domains")).await;
        assert_eq!(response.status(), 200);
        let rows: Vec<Value> =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(rows, app.store.domains().unwrap());
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["domain"], "offset.test");
        assert_eq!(rows[1]["auditCount"], 12);
        assert_eq!(rows[1]["scoreDelta"], 11);
        assert_eq!(
            rows[1]["sparkline"],
            json!([3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
        );
        assert_eq!(rows[2]["latest"]["auditId"], "old");
        assert_eq!(rows[2]["auditCount"], 1);
    }

    #[tokio::test]
    async fn stale_cancel_does_not_stop_a_new_run() {
        let app = app();
        let cancel = |id: &str| {
            let mut req = request(&format!("/api/runs/current?runId={id}"));
            *req.method_mut() = axum::http::Method::DELETE;
            dispatch_inner(app.clone(), req)
        };
        assert_eq!(cancel("a").await.status(), StatusCode::NO_CONTENT);
        app.inner.lock().unwrap().state = json!({"runId":"b","status":"running"});
        app.active.store(true, Ordering::SeqCst);
        assert_eq!(cancel("a").await.status(), StatusCode::CONFLICT);
        assert!(!app.inner.lock().unwrap().cancel.load(Ordering::SeqCst));
        assert_eq!(cancel("b").await.status(), StatusCode::ACCEPTED);
        assert!(app.inner.lock().unwrap().cancel.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn auth_and_integer_errors_match_source() {
        let app = app();
        let missing = Request::builder()
            .uri("/api")
            .header("host", "127.0.0.1:7360")
            .body(Body::empty())
            .unwrap();
        let r = dispatch_inner(app.clone(), missing).await;
        assert_eq!(r.status(), 401);
        let v: Value =
            serde_json::from_slice(&to_bytes(r.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(
            v["error"]["message"],
            "This request carried no valid dashboard token."
        );
        assert!(v["error"]["hint"].is_string());
        let r = dispatch_inner(app.clone(), request("/api/audits?limit=201")).await;
        assert_eq!(r.status(), 400);
        let v: Value =
            serde_json::from_slice(&to_bytes(r.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(
            v["error"]["details"],
            json!({"option":"limit","allowed":"1–200","received":"201"})
        );
        let r = dispatch_inner(app, request("/api/runs/current")).await;
        let v: Value =
            serde_json::from_slice(&to_bytes(r.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(v, json!({"run":null}));
    }

    #[tokio::test]
    async fn local_evidence_joins_only_unambiguous_saved_urls_and_preserves_audits() -> Result<()> {
        let app = app();
        let report = json!({
            "url":"https://example.test/","timestamp":engine::now(),"overallScore":65,
            "crawledPages":3,"categoryResults":[],
            "run":{"crawlFilters":{"allowQueryParams":["lang"]}},
            "extras":{"crawlIndex":{"scope":{"mode":"linked","entry":"https://example.test/"},"links":[],"rows":[
                {"url":"https://example.test/a?lang=en","status":200,"indexability":"indexable"},
                {"url":"https://example.test/b?id=1","status":404},
                {"url":"https://example.test/b?id=2","status":200}
            ]}}
        });
        let saved = app.store.save(&report, "cli")?;
        let other = app.store.save(&report, "cli")?;
        let path = format!("/api/audits/{saved}/evidence");
        let post = |body: Value| {
            let mut req = request(&path);
            *req.method_mut() = axum::http::Method::POST;
            req.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            *req.body_mut() = Body::from(body.to_string());
            dispatch_inner(app.clone(), req)
        };
        async fn read(response: Response) -> Result<Value> {
            assert_eq!(response.status(), 200);
            Ok(serde_json::from_slice(
                &to_bytes(response.into_body(), 65536).await?,
            )?)
        }
        let mut input = json!({"source":"=Sales","date":"2026-02-28","format":"csv",
            "input":concat!("clicks,URL,note\n",
              "9,https://EXAMPLE.test:443/a?ref=1&lang=en#x,\"a,b\"\n",
              "5,https://example.test/a?lang=en,duplicate\n",
              "8,https://example.test/b?id=1,=formula\n",
              "2,https://example.test/b?id=3,ambiguous\n",
              "0,https://other.test/a?lang=en,external\n",
              "1,https://user:secret@example.test/a,credentials\n",
              "4,https://example.test/a\n",
              "6,https://example.test/a?lang=fr,language")});
        let first = read(post(input.clone()).await).await?["batch"]
            .as_i64()
            .unwrap();
        let view = read(dispatch_inner(app.clone(), request(&path)).await).await?;
        assert_eq!(
            view["counts"],
            json!({"matched":2,"ambiguous":1,"duplicate":1,"unmatched":2,"invalid":2})
        );
        assert_eq!(
            view["rows"][0],
            json!([
                "matched",
                "https://example.test/a?lang=en",
                "200",
                "indexable",
                "2",
                "https://EXAMPLE.test:443/a?ref=1&lang=en#x",
                "9",
                "a,b"
            ])
        );
        assert!(!view.to_string().contains("secret"));
        assert_eq!(view["imports"][0]["date"], "2026-02-28");
        let cross = format!("/api/audits/{other}/evidence?batch={first}");
        assert_eq!(
            dispatch_inner(app.clone(), request(&cross)).await.status(),
            404
        );
        let second = read(post(json!({"source":"QA","date":"2026-03-01","format":"list","input":"https://example.test/a?lang=en"})).await).await?["batch"].as_i64().unwrap();
        let query = format!("{path}?batch={second}&against={first}");
        let compared = read(dispatch_inner(app.clone(), request(&query)).await).await?;
        assert_eq!(compared["counts"], json!({"matched":1,"previous-only":1}));
        assert_eq!(compared["rows"][0][8], "9");
        let export = dispatch_inner(
            app.clone(),
            request(&format!(
                "{query}&export=csv&outcome=previous-only&q=FORMULA"
            )),
        )
        .await;
        assert_eq!(export.status(), 200);
        let bytes = to_bytes(export.into_body(), 65536).await?;
        let mut csv = csv::Reader::from_reader(&bytes[..]);
        let records = csv.records().collect::<csv::Result<Vec<_>>>()?;
        assert_eq!(records.len(), 1);
        assert_eq!(&records[0][3], "'=Sales");
        assert_eq!(records[0].iter().next_back(), Some("'=formula"));
        input["date"] = json!("2026-02-29");
        assert_eq!(post(input.clone()).await.status(), 400);
        input["date"] = json!("2026-03-01");
        for bad in [
            "missing,header\nx,y".into(),
            "url,URL\nx,y".into(),
            format!("url\n{}", "https://example.test/\n".repeat(1001)),
        ] {
            input["input"] = json!(bad);
            assert_eq!(post(input.clone()).await.status(), 400);
        }
        assert_eq!(app.store.raw(&saved)?, report);
        let db = app.store.connection()?;
        let count = || {
            db.query_row("SELECT count(*) FROM url_evidence_imports", [], |row| {
                row.get::<_, usize>(0)
            })
        };
        assert_eq!(count()?, 2);
        assert!(app.store.delete(&saved)?);
        assert_eq!(count()?, 0);
        Ok(())
    }

    #[tokio::test]
    async fn architecture_routes_match_saved_archived_and_retained_evidence() {
        let app = app();
        let entry = "https://example.test/";
        let old_page = "https://example.test/shop/old?token=private";
        let report = json!({
            "url":entry,"timestamp":engine::now(),"overallScore":90,"crawledPages":1_001,
            "coverage":{"attempted":3,"measured":2,"notFetched":1,"detail":"per-page"},
            "categoryResults":[{"categoryId":"links","results":[{
                "ruleId":"links-broken-internal","status":"fail","score":0,"message":"Broken",
                "details":{"pageUrl":entry,"brokenLinks":[{"href":"https://example.test/blog/unfetched","statusCode":410}]},
            }]}],
            "extras":{
                "crawlIndex":{
                    "scope":{"mode":"linked","entry":entry},
                    "rows":[{"url":entry,"depth":0,"status":200},
                        {"url":old_page,"depth":1,"status":410},
                        {"url":"https://example.test/blog/unfetched","depth":2}],
                    "links":[{"sourceUrl":entry,"targetUrl":old_page,"linkType":"follow"},
                        {"sourceUrl":entry,"targetUrl":"https://example.test/blog/unfetched","linkType":"follow"}],
                    "details":{"ignored":{"privateBody":"not for the graph"}},
                },
                "linkScores":{entry:91.4},"linkScoreSummary":{"lowestIndexable":[{"url":entry}]},
            },
        });
        let saved = app.store.save(&report, "cli").unwrap();
        let db = rusqlite::Connection::open(&app.store.path).unwrap();
        let native: String = db
            .query_row(
                "SELECT result FROM native_audits WHERE audit_id=?1",
                [&saved],
                |row| row.get(0),
            )
            .unwrap();
        let native: Value = serde_json::from_str(&native).unwrap();
        assert_eq!(
            native["extras"]["linkScores"],
            report["extras"]["linkScores"]
        );
        assert_eq!(
            native["extras"]["linkScoreSummary"],
            report["extras"]["linkScoreSummary"]
        );
        let retained = storage::id();
        {
            let mut session = app.inner.lock().unwrap();
            session.state["runId"] = json!(retained);
            session.result = Some(RetainedReport::unsaved(report));
        }
        let saved_path = format!("/api/audits/{saved}/crawl?view=architecture");
        let retained_path = format!("/api/runs/{retained}/crawl?view=architecture");
        let mut responses = Vec::new();
        for path in [&saved_path, &retained_path] {
            let response = dispatch_inner(app.clone(), request(path)).await;
            assert_eq!(response.status(), StatusCode::OK);
            let body = to_bytes(response.into_body(), 65_536).await.unwrap();
            let view: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(view["nodes"][0]["linkScore"], 91.4);
            assert_eq!(
                view["nodes"][1]["displayUrl"],
                "https://example.test/shop/old"
            );
            assert_eq!(view["summary"]["brokenTargets"], 2);
            assert_eq!(view["nodes"][2]["measurement"], "not-fetched");
            assert!(view["nodes"][2]["status"].is_null());
            assert_eq!(view["nodes"][2]["brokenLinkStatus"], 410);
            assert_eq!(view["summary"]["weakPages"], 1);
            assert!(view["details"].is_null());
            responses.push(view);
        }
        assert_eq!(responses[0], responses[1]);
        db.execute("UPDATE audits SET extras_json=json_remove(extras_json,'$._rulePageRows') WHERE audit_id=?1",[&saved]).unwrap();
        let unindexed = dispatch_inner(app.clone(), request(&saved_path)).await;
        let bytes = to_bytes(unindexed.into_body(), 65_536).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            responses[0]
        );
        let query = format!("{saved_path}&limit=81");
        assert_eq!(
            dispatch_inner(app.clone(), request(&query)).await.status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            dispatch_inner(app.clone(), request(&saved_path))
                .await
                .status(),
            StatusCode::OK
        );
        app.store.delete(&saved).unwrap();
        assert_eq!(
            dispatch_inner(app.clone(), request(&saved_path))
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            dispatch_inner(app.clone(), request(&retained_path))
                .await
                .status(),
            StatusCode::OK
        );
        app.inner.lock().unwrap().finished = Some(Instant::now() - Duration::from_secs(901));
        assert_eq!(
            dispatch_inner(app, request(&retained_path)).await.status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn inventory_routes_paginate_sort_filter_and_export_saved_and_retained_rows() {
        let app = app();
        let response = dispatch_inner(app.clone(), request("/api")).await;
        let index: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        let schema = &index["inventoryExport"];
        let columns = schema["columns"].as_array().unwrap();
        assert!(columns.contains(&json!({"key":"wordCount","xlsxHeader":"Word count"})));
        let total = 10_000;
        let row_url = |i| format!("https://example.com/p/{i}");
        let rows: Vec<_> = (0..total).map(|i| json!({
            "url": row_url(i), "title": if i % 2 == 0 { "Project Index" } else { "Article" },
            "status": if i % 2 == 0 { 200 } else { 404 }, "finalStatus": if i % 2 == 0 { 200 } else { 404 },
            "wordCount": i, "sources":["link"]
        })).collect();
        let edges: Vec<_> = (0..total * 3)
            .map(|i| {
                json!({
                    "sourceUrl": row_url(i % total), "targetUrl": row_url((i + 1) % total),
                    "anchor":"Next page", "linkType":"follow"
                })
            })
            .collect();
        let result = json!({
            "url": "https://example.com/", "timestamp":engine::now(), "overallScore":65,
            "crawledPages":total, "categoryResults":[],
            "extras":{"crawlIndex":{"rows":rows,"links":edges,"scope":{"mode":"linked"},"coverage":{"measured":total}}}
        });
        let saved = app.store.save(&result, "cli").unwrap();
        let projected = app.store.inventory_source(&saved, false).unwrap().unwrap();
        assert!(projected.header.get("links").is_none());
        let mut count = 0;
        projected
            .visit("rows", |_| {
                count += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(count, total);
        drop(projected);
        let retained = storage::id();
        {
            let mut session = app.inner.lock().unwrap();
            session.state["runId"] = json!(retained);
            session.result = Some(RetainedReport::unsaved(result));
        }
        let saved_url = format!("/api/audits/{saved}/crawl");
        let retained_url = format!("/api/runs/{retained}/crawl");
        for endpoint in [&saved_url, &retained_url] {
            let response = dispatch_inner(
                app.clone(),
                request(&format!(
                    "{endpoint}?q=INDEX&statusClass=2xx&sort=wordCount&order=desc&offset=2&limit=2"
                )),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let page: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap())
                    .unwrap();
            assert_eq!(page["total"], 5000);
            assert_eq!(page["rows"].as_array().unwrap().len(), 2);
            assert_eq!(page["rows"][0]["url"], row_url(9994));
            assert_eq!(page["rows"][0]["wordCount"], 9994);
            assert_eq!(page["rows"][1]["url"], row_url(9992));
            assert!(page.get("links").is_none());
            assert_eq!(page["coverage"]["measured"], total);

            let response = dispatch_inner(app.clone(), request(&format!(
                "{endpoint}?export=inventory&q=/p/999&statusClass=2xx&sort=wordCount&order=desc&limit=1"
            ))).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert!(
                response.headers()[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap()
                    .starts_with("text/csv")
            );
            let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
            let mut csv = csv::Reader::from_reader(bytes.as_ref());
            assert!(
                csv.headers()
                    .unwrap()
                    .iter()
                    .eq(columns.iter().map(|column| column["key"].as_str().unwrap()))
            );
            let urls: Vec<_> = csv
                .records()
                .map(|row| row.unwrap()[0].to_owned())
                .collect();
            assert_eq!(urls, [9998, 9996, 9994, 9992, 9990].map(row_url));

            let response = dispatch_inner(app.clone(), request(&format!(
                "{endpoint}?export=inventory&format=xlsx&q=/p/999&statusClass=2xx&sort=wordCount&order=desc&offset=2&limit=1"
            ))).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                ProfessionalFormat::Xlsx.download_type().1
            );
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            let length = response.headers()[header::CONTENT_LENGTH]
                .to_str()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let bytes = to_bytes(response.into_body(), 65_536).await.unwrap();
            assert_eq!(length, bytes.len());
            let mut workbook = zip::ZipArchive::new(io::Cursor::new(bytes)).unwrap();
            let mut manifest = String::new();
            workbook
                .by_name("xl/workbook.xml")
                .unwrap()
                .read_to_string(&mut manifest)
                .unwrap();
            assert!(manifest.contains(&format!(r#"name="{}""#, schema["sheet"].as_str().unwrap())));
            let mut sheet = String::new();
            workbook
                .by_name("xl/worksheets/sheet2.xml")
                .unwrap()
                .read_to_string(&mut sheet)
                .unwrap();
            let headers = sheet.split_once("</row>").unwrap().0;
            let labels = headers
                .split("<t>")
                .skip(1)
                .map(|s| s.split_once("</t>").unwrap().0);
            assert!(
                labels.eq(columns
                    .iter()
                    .map(|column| column["xlsxHeader"].as_str().unwrap()))
            );
            let offsets: Vec<_> = urls.iter().map(|url| sheet.find(url).unwrap()).collect();
            assert!(offsets.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(!sheet.contains(&row_url(9991)));
        }
        let detail = dispatch_inner(
            app.clone(),
            request(&format!(
                "{saved_url}?url=https%3A%2F%2Fexample.com%2Fp%2F0"
            )),
        )
        .await;
        let detail: Value =
            serde_json::from_slice(&to_bytes(detail.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(detail["inlinks"].as_array().unwrap().len(), 3);
        let invalid = dispatch_inner(app, request(&format!("{saved_url}?sort=unsupported"))).await;
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn url_detail_is_exact_bounded_and_consistent_across_retained_and_saved_reports() {
        async fn get(app: &App, path: &str, status: StatusCode) -> Value {
            let response = dispatch_inner(app.clone(), request(path)).await;
            assert_eq!(response.status(), status, "{path}");
            serde_json::from_slice(&to_bytes(response.into_body(), 65_536).await.unwrap()).unwrap()
        }

        let app = app();
        let page = "https://example.com/p?key=\"&p=1";
        let near = "https://example.com/p?key=\"&p=11";
        let missing = "https://example.com/unobserved";
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("url", page)
            .finish();
        let missing_query = format!(
            "url={}",
            url::form_urlencoded::byte_serialize(missing.as_bytes()).collect::<String>()
        );
        let rule = |url, id, status, message| {
            json!({
                "ruleId":id, "status":status, "score":50, "message":message,
                "details":{"pageUrl":url}
            })
        };
        let mut title = rule(
            page,
            "core-title-present",
            "fail",
            "Selected title is missing",
        );
        title["details"]["authorization"] = json!("never send this");
        title["details"]["clipped"] = json!("a".repeat(3_000));
        let address = format!("https://example.com/{}?asset=original", "a".repeat(300));
        title["details"]["affected"] = json!([
            {"href":address,"status":404},
            {"src":format!("/assets/{}", "b".repeat(1_100))},
            {"targetUrl":"https://username:password@example.com/"},
            {"resourceUrl":"javascript:bad()"},
            {"href":"/unmodified/path?cost=2&status=available"}
        ]);
        let mut advisory = rule(page, "links-broken-internal", "warn", "Selected advisory");
        advisory["advisory"] = json!(true);
        advisory["details"]["suggestion"] = json!("Verify the affected links.");
        let rules = vec![
            advisory,
            rule(page, "core-description-present", "warn", "Selected warning"),
            title,
            rule(near, "core-title-present", "fail", "Other page evidence"),
            rule(page, "core-h1-present", "pass", "One H1"),
            rule(page, "core-title-length", "fail", "Selected second failure"),
            rule(page, "cwv-lcp", "not-measured", "No browser measurement"),
        ];
        let result = json!({"url":"https://example.com/","timestamp":engine::now(),"overallScore":65,
            "crawledPages":2,"coverage":{"detail":"per-page"},
            "categoryResults":[engine::category_result("core", rules)],
            "extras":{"crawlIndex":{"rows":[{"url":page,"status":200,"internalOutlinkCount":2},
                {"url":near,"status":200},{"url":missing,"measurement":"not-fetched"}],
                "links":[{"sourceUrl":near,"targetUrl":page,"anchor":"First"},
                    {"sourceUrl":near,"targetUrl":page,"anchor":"Second"},
                    {"sourceUrl":near,"targetUrl":missing,"anchor":"Discovered"},
                    {"sourceUrl":page,"targetUrl":near,"anchor":"First outbound"},
                    {"sourceUrl":page,"targetUrl":"https://example.com/outside","anchor":"Second outbound"}],
                "coverage":{"measured":2},"details":{(page):{"marker":"selected"},(near):{"marker":"neighbor"}}}}
        });
        let saved = app.store.save(&result, "cli").unwrap();
        let saved_endpoint = format!("/api/audits/{saved}/crawl");
        let legacy = get(&app, &format!("{saved_endpoint}?{query}"), StatusCode::OK).await;
        assert!(legacy.get("findings").is_none());
        assert_eq!(legacy["outlinks"].as_array().unwrap().len(), 2);

        let mut base = None;
        for retained in [
            None,
            Some(RetainedReport::Saved(saved.clone())),
            Some(RetainedReport::unsaved(result.clone())),
            Some(RetainedReport::InMemory(Arc::new(result.clone()))),
        ] {
            let endpoint = if let Some(retained) = retained {
                let mut session = app.inner.lock().unwrap();
                session.state["runId"] = json!("retained-detail");
                session.result = Some(retained);
                "/api/runs/retained-detail/crawl"
            } else {
                &saved_endpoint
            };
            let findings = get(
                &app,
                &format!("{endpoint}?view=findings&urlRegex=1%24"),
                StatusCode::OK,
            )
            .await;
            assert_eq!(findings["coverage"]["members"], 2);
            assert_eq!(findings["coverage"]["population"], 3);
            assert_eq!(findings["coverage"]["exact"], true);
            assert!(
                findings["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r[0] == "core-title-present" && r[3] == 2)
            );
            assert!(!findings.to_string().contains("never send this"));
            let anchors = get(
                &app,
                &format!("{endpoint}?view=links&urlRegex=11%24&limit=1"),
                StatusCode::OK,
            )
            .await;
            assert_eq!(anchors["total"], 3);
            assert_eq!(anchors["coverage"]["members"], 1);
            assert_eq!(anchors["rows"][0][0], "First");
            let detail = get(
                &app,
                &format!("{endpoint}?{query}&view=detail&limit=1"),
                StatusCode::OK,
            )
            .await;
            assert_eq!(detail["row"]["url"], page);
            assert_eq!(detail["evidence"]["marker"], "selected");
            assert_eq!(detail["findings"]["state"], "measured");
            assert_eq!(
                detail["findings"]["counts"],
                json!({"passed":1,"failed":2,"warnings":1,"advisory":1,"unmeasured":1})
            );
            assert_eq!(detail["findings"]["total"], 4);
            assert_eq!(
                detail["findings"]["items"][0]["message"],
                "Selected title is missing"
            );
            let technical = &detail["findings"]["items"][0]["details"];
            assert!(technical.get("authorization").is_none());
            assert_eq!(technical["clipped"].as_str().unwrap().len(), 220);
            assert_eq!(technical["affected"][0]["href"], address);
            assert_eq!(technical["affected"][1], json!({}));
            assert_eq!(technical["affected"][2], json!({}));
            assert_eq!(technical["affected"][3], json!({}));
            assert_eq!(
                technical["affected"][4]["href"],
                "/unmodified/path?cost=2&status=available"
            );
            assert_eq!(detail["inlinks"]["total"], 2);
            assert_eq!(detail["inlinks"]["items"][0]["sourceKnown"], true);
            assert_eq!(detail["outlinks"]["items"][0]["targetKnown"], true);
            let outbound = get(
                &app,
                &format!("{endpoint}?{query}&view=detail&section=outlinks&offset=1&limit=1"),
                StatusCode::OK,
            )
            .await;
            assert_eq!(outbound["items"][0]["targetKnown"], false);
            let findings = get(
                &app,
                &format!("{endpoint}?{query}&view=detail&section=findings&offset=1&limit=3"),
                StatusCode::OK,
            )
            .await;
            assert_eq!(
                findings["items"][2]["recommendation"],
                "Verify the affected links."
            );
            assert_eq!(findings["items"][0]["message"], "Selected second failure");
            assert_eq!(findings["items"][1]["message"], "Selected warning");
            assert_eq!(findings["items"][2]["advisory"], true);
            let unmeasured = get(
                &app,
                &format!("{endpoint}?{missing_query}&view=detail"),
                StatusCode::OK,
            )
            .await;
            assert!(unmeasured["evidence"].is_null());
            assert_eq!(unmeasured["findings"]["state"], "unmeasured");
            assert_eq!(unmeasured["inlinks"]["state"], "measured");
            assert_eq!(unmeasured["outlinks"]["state"], "unmeasured");
            if let Some(expected) = &base {
                assert_eq!(&detail, expected);
            } else {
                base = Some(detail);
            }
        }
        let bad = get(
            &app,
            &format!("{saved_endpoint}?{query}&view=detail&limit=101"),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(bad["error"]["details"]["option"], "limit");
        assert_eq!(
            get(
                &app,
                &format!("{saved_endpoint}?url=https%3A%2F%2Fexample.com%2Funknown&view=detail"),
                StatusCode::NOT_FOUND
            )
            .await["error"]["code"],
            "not-found"
        );

        let mut old = result;
        old["extras"]["crawlIndex"]
            .as_object_mut()
            .unwrap()
            .remove("details");
        let historical = app.store.save(&old, "cli").unwrap();
        app.store.connection().unwrap().execute(
            "UPDATE audits SET extras_json=json_remove(extras_json, '$._rulePageRows') WHERE audit_id=?1",
            [&historical],
        ).unwrap();
        let historical_findings = get(
            &app,
            &format!("/api/audits/{historical}/crawl?{query}&view=detail&section=findings&offset=2&limit=1"),
            StatusCode::OK,
        ).await;
        assert_eq!(
            historical_findings["items"][0]["message"],
            "Selected warning"
        );
        old["coverage"]["detail"] = json!("aggregated");
        let aggregate = app.store.save(&old, "cli").unwrap();
        let legacy = get(
            &app,
            &format!("/api/audits/{aggregate}/crawl?{query}&view=detail"),
            StatusCode::OK,
        )
        .await;
        assert!(legacy["evidence"].is_null());
        let counts = get(
            &app,
            &format!("/api/audits/{aggregate}/crawl?view=findings"),
            StatusCode::OK,
        )
        .await;
        assert_eq!(counts["coverage"]["exact"], false);
        assert_eq!(counts["total"], 0);
        assert_eq!(legacy["findings"]["state"], "unavailable");
        assert_eq!(legacy["findings"]["total"], 0);
    }

    #[tokio::test]
    async fn event_stream_delivers_snapshot_then_updates_and_closes() {
        let app = app();
        let response = dispatch_inner(app.clone(), request("/api/events")).await;
        let mut events = response.into_body().into_data_stream();
        tokio::time::timeout(Duration::from_secs(2), async {
            let first = events.next().await.unwrap().unwrap();
            assert_eq!(first, format!("event: snapshot\ndata: {}\n\n", idle()));
            let state = json!({"status":"running","activity":"Checking links"});
            notify(&app, state.clone());
            let next = events.next().await.unwrap().unwrap();
            assert_eq!(next, format!("event: state\ndata: {state}\n\n"));
            app.stream_shutdown.send_replace(true);
            assert!(events.next().await.is_none());
        })
        .await
        .unwrap();
        assert_eq!(app.streams.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn event_stream_cap_and_disconnect_cleanup() {
        let app = app();
        let mut streams = Vec::new();
        for _ in 0..8 {
            let response = dispatch_inner(app.clone(), request("/api/events")).await;
            assert_eq!(response.status(), 200);
            streams.push(response);
        }
        assert_eq!(
            dispatch_inner(app.clone(), request("/api/events"))
                .await
                .status(),
            429
        );
        drop(streams);
        assert_eq!(app.streams.load(Ordering::SeqCst), 0);
        assert_eq!(
            dispatch_inner(app, request("/api/events")).await.status(),
            200
        );
    }
    #[tokio::test]
    async fn stalled_consumer_and_shutdown_release_slots() {
        let app = app();
        app.streams.store(1, Ordering::SeqCst);
        let stream = event_stream(&app, Duration::from_millis(1));
        tokio::time::timeout(Duration::from_secs(1), async {
            while !stream.producer.is_finished() {
                tokio::task::yield_now().await
            }
        })
        .await
        .unwrap();
        assert_eq!(app.streams.load(Ordering::SeqCst), 0);
        drop(stream);
        assert_eq!(app.streams.load(Ordering::SeqCst), 0);
        app.streams.store(1, Ordering::SeqCst);
        let stream = event_stream(&app, Duration::from_secs(15));
        app.stream_shutdown.send_replace(true);
        tokio::time::timeout(Duration::from_secs(1), async {
            while !stream.producer.is_finished() {
                tokio::task::yield_now().await
            }
        })
        .await
        .unwrap();
        assert_eq!(app.streams.load(Ordering::SeqCst), 0);
    }
}
