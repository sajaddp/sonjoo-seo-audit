//! Opt-in production benchmark. The Python driver owns fixture and worker processes.
#[allow(dead_code)] // The transport suite uses the other fixture request fields.
mod network_support;

use anyhow::{Context as _, Result, bail, ensure};
use network_support::{Response, Server};
use serde::Deserialize;
use serde_json::{Value, json};
use sonjoo::{config, context::CssSelector, crawl_store, engine, reports};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;
use url::Url;

const DRIVER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/crawl_benchmark/runner.py"
);
const BIN: &str = env!("CARGO_BIN_EXE_sonjoo");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Worker {
    origin: String,
    pages: usize,
    concurrency: usize,
    scenario: String,
    policy: String,
    mode: String,
    #[serde(default)]
    journal_id: Option<String>,
}

impl Worker {
    fn options(&self) -> Result<engine::AuditOptions> {
        ensure!(self.pages > 0, "page-record budget must be positive");
        ensure!(
            matches!(
                self.scenario.as_str(),
                "healthy" | "mixed" | "resource-heavy" | "rendered"
            ),
            "invalid scenario"
        );
        ensure!(
            matches!(
                self.policy.as_str(),
                "local-throughput" | "production-default"
            ),
            "invalid policy"
        );
        let url = Url::parse(&self.origin)?;
        ensure!(
            url.scheme() == "http"
                && url.host_str() == Some("127.0.0.1")
                && url.port().is_some()
                && url.origin().ascii_serialization() == self.origin,
            "worker requires the fixture loopback origin"
        );
        let opts = engine::AuditOptions {
            url: url.into(),
            crawl: true,
            // The fixture oracle measures a link-discovered population.
            discover_sitemaps: Some(false),
            max_pages: self.pages,
            concurrency: self.concurrency,
            timeout: if self.scenario == "mixed" {
                1000
            } else {
                30_000
            },
            measure_cwv: self.mode == "rendered",
            ..Default::default()
        };
        opts.validate()?;
        Ok(opts)
    }

    fn settings(&self) -> Value {
        let mut config = config::default_config();
        config["crawler"]["max_pages"] = json!(self.pages);
        config["crawler"]["concurrency"] = json!(self.concurrency);
        config["external_links"]["enabled"] = json!(false);
        config["_runtime"]["network"]["allowedOrigins"] = json!([self.origin]);
        if self.policy == "local-throughput" {
            config["crawler"]["delay_ms"] = json!(0);
            config["crawler"]["per_host_delay_ms"] = json!(0);
            config["crawler"]["per_host_concurrency"] = json!(self.concurrency.min(5));
        }
        if self.scenario == "mixed" {
            config["crawler"]["exclude"] = json!(["/filtered"]);
        }
        config
    }
}

fn path(url: &str) -> Result<String> {
    Ok(Url::parse(url)?.path().to_owned())
}

fn inventory(collected: &engine::Collected) -> Result<Value> {
    let mut documents = BTreeMap::new();
    let anchors = CssSelector::parse("a[href]")?;
    for page in &collected.pages {
        let url = page.url.as_str();
        let links = page
            .elements(&anchors)
            .filter_map(|element| element.attr("href"))
            .filter_map(|href| page.resolve(href))
            .map(|url| url.path().to_owned())
            .collect::<BTreeSet<_>>();
        let canonical = page
            .attr("link[rel=canonical]", "href")
            .and_then(|href| page.resolve(&href))
            .map(|url| url.path().to_owned());
        documents.insert(path(url)?, json!({
            "status": page.status, "canonical": canonical, "links": links,
            "redirect": if page.redirect_chain.len() > 1 { &page.redirect_chain[..] } else { &[] },
            "rendered": page.rendered_html.as_ref().is_some_and(|html| html.contains("data-rendered=\"yes\"") && (collected.pages.len() == 1 || html.contains("data-lab-link=\"yes\""))),
            "renderError": page.render_diagnostics.as_ref().and_then(|value| value.get("renderError")),
        }));
    }
    let mut records = BTreeMap::new();
    for record in &collected.page_records {
        let key = path(record["url"].as_str().context("missing record URL")?)?;
        ensure!(
            !records.contains_key(&key),
            "duplicate terminal record: {key}"
        );
        records.insert(key, json!({"status": record["statusCode"], "sources": record["discoverySources"], "error": record["error"]}));
    }
    let snapshot = collected
        .crawl_snapshot
        .as_ref()
        .context("missing crawl snapshot")?;
    let sitemap = collected
        .pages
        .first()
        .map(|page| {
            page.sitemap_urls
                .iter()
                .map(|url| path(url))
                .collect::<Result<BTreeSet<_>>>()
        })
        .transpose()?;
    Ok(
        json!({"records":records, "documents":documents, "sitemap":sitemap,
              "attempted":collected.attempted,"failures":collected.failures,
              "frontier":snapshot["_frontier"],"crawlReport":collected.crawl_report}),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuditProjection {
    category_results: Vec<ProjectedCategory>,
    coverage: ProjectedCoverage,
    crawled_pages: usize,
    completion_state: String,
    rule_coverage: Value,
}

#[derive(Deserialize)]
struct ProjectedCoverage {
    pages: Vec<String>,
    measured: usize,
}

#[derive(Deserialize)]
struct ProjectedCategory {
    #[serde(deserialize_with = "title_findings")]
    results: Vec<Value>,
}

fn title_findings<'de, D>(input: D) -> std::result::Result<Vec<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{SeqAccess, Visitor};
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Row {
        rule_id: String,
        status: String,
        #[serde(default)]
        details: Value,
    }
    struct Findings;
    impl<'de> Visitor<'de> for Findings {
        type Value = Vec<Value>;
        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("audit rule rows")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut rows: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut matches = Vec::new();
            while let Some(row) = rows.next_element::<Row>()? {
                if row.rule_id == "core-title-present" && row.status == "fail" {
                    matches.push(json!({"ruleId":row.rule_id,"status":row.status,"pageUrl":row.details["pageUrl"]}));
                }
            }
            Ok(matches)
        }
    }
    input.deserialize_seq(Findings)
}

fn inspect_audit(input: impl std::io::Read) -> Result<Value> {
    let report: AuditProjection = serde_json::from_reader(input)?;
    let pages = report
        .coverage
        .pages
        .iter()
        .map(|url| path(url))
        .collect::<Result<BTreeSet<_>>>()?;
    ensure!(
        pages.len() == report.coverage.pages.len(),
        "duplicate audit coverage URL"
    );
    ensure!(
        report.rule_coverage["catalogSize"]
            .as_u64()
            .is_some_and(|n| n > 0)
            && report.rule_coverage["catalogSize"] == report.rule_coverage["selectedRules"],
        "default rule selection differs"
    );
    let findings = report
        .category_results
        .into_iter()
        .flat_map(|category| category.results)
        .collect::<Vec<_>>();
    Ok(
        json!({"pages":pages,"measuredPages":report.coverage.measured,
        "completionState":report.completion_state, "titleFindings":findings,
        "ruleCoverage":report.rule_coverage, "crawledPages":report.crawled_pages}),
    )
}

fn verify_cli_audit() -> Result<()> {
    let exported = inspect_audit(std::io::BufReader::new(fs::File::open("audit.json")?))?;
    let home = env::var_os("SONJOO_HOME").context("missing isolated home")?;
    let db = rusqlite::Connection::open_with_flags(
        Path::new(&home).join("audits.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let (id, saved, compressed): (String,String,Option<usize>) = db.query_row(
        "SELECT n.audit_id,n.result,a.bytes FROM native_audits n LEFT JOIN native_audit_archives a USING(audit_id)",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let saved = if let Some(size) = compressed {
        let mut statement =
            db.prepare("SELECT data FROM native_audit_chunks WHERE audit_id=?1 ORDER BY ordinal")?;
        let mut chunks = statement.query([id])?;
        let mut bytes = Vec::new();
        while let Some(row) = chunks.next()? {
            bytes.extend_from_slice(row.get_ref(0)?.as_blob()?);
        }
        ensure!(bytes.len() == size, "stored audit length mismatch");
        inspect_audit(std::io::BufReader::new(flate2::read::GzDecoder::new(
            bytes.as_slice(),
        )))?
    } else {
        inspect_audit(saved.as_bytes())?
    };
    ensure!(saved == exported, "saved audit and JSON export differ");
    write_json("audit-checks.json", &exported)
}

fn write_json(file: impl AsRef<Path>, value: &Value) -> Result<()> {
    let file = file.as_ref();
    let temporary = file.with_extension("tmp");
    let mut writer = std::io::BufWriter::new(fs::File::create(&temporary)?);
    serde_json::to_writer(&mut writer, value)?;
    std::io::Write::flush(&mut writer)?;
    drop(writer);
    fs::rename(temporary, file)?;
    Ok(())
}

fn fixture_request(origin: &str, path: &str) -> Result<reqwest::blocking::Response> {
    Ok(reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .get(format!("{origin}{path}"))
        .send()?
        .error_for_status()?)
}

fn request_total(origin: &str) -> Result<u64> {
    Ok(fixture_request(origin, "/__counts")?.text()?.parse()?)
}

fn collect(worker: Worker) -> Result<()> {
    let mut opts = worker.options()?;
    if worker.mode == "verify-audit" {
        return verify_cli_audit();
    }
    let mut settings = worker.settings();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut metrics = json!({"options":opts,"configuration":settings});
    let mut progress_counts = 0;
    let mut checkpoint_progress = 0;
    let requests_before = request_total(&worker.origin)?;
    let started = Instant::now();
    let journal = match worker.mode.as_str() {
        "checkpoint" | "control" => {
            Some(crawl_store::CrawlJournal::create(None, &opts, &settings)?)
        }
        "resume" => {
            let journal = crawl_store::CrawlJournal::resume(
                None,
                worker.journal_id.as_deref().context("missing journal id")?,
            )?;
            let (saved, saved_settings) = journal.profile()?;
            ensure!(
                serde_json::to_value(&saved)? == serde_json::to_value(&opts)?
                    && saved_settings == settings,
                "journal profile differs from its worker"
            );
            opts = saved;
            settings = saved_settings;
            Some(journal)
        }
        "collection" | "phases" | "rendered" => None,
        _ => bail!("unknown worker mode"),
    };
    let outcome = engine::collect_pages_with_journal(
        &opts,
        &settings,
        cancel.clone(),
        journal.as_ref(),
        |event| {
            let complete = event["crawl"]["crawled"].as_u64().unwrap_or(0);
            if complete >= checkpoint_progress + 128 {
                checkpoint_progress = complete;
                let _ = write_json(
                    "progress.json",
                    &json!({"completedDocumentsAtLeast": complete}),
                );
            }
            if event["crawlEvent"]["reason"] == "rate-limited" {
                progress_counts += 1;
            }
            if worker.mode == "checkpoint" && event["crawl"]["crawled"].as_u64().unwrap_or(0) >= 500
            {
                cancel.store(true, Ordering::Relaxed);
            }
        },
    );
    metrics["collectionSeconds"] = json!(started.elapsed().as_secs_f64());
    metrics["retryEvents"] = json!(progress_counts);
    write_json("measurement.json", &metrics)?;
    if worker.mode == "checkpoint" {
        let error = outcome.err().context("checkpoint unexpectedly completed")?;
        ensure!(
            error.to_string().starts_with("aborted:"),
            "checkpoint failed: {error}"
        );
        metrics["journalId"] = json!(journal.as_ref().context("missing journal")?.id());
        write_json("measurement.json", &metrics)?;
        return Ok(());
    }
    let collected = outcome?;
    let collection_requests = request_total(&worker.origin)?;
    metrics["collectionRequests"] = json!(collection_requests - requests_before);
    write_json("measurement.json", &metrics)?;
    let mut snapshot_path = None;
    let mut audit_exported = false;
    let mut storage = 0.0;
    if matches!(
        worker.mode.as_str(),
        "phases" | "rendered" | "resume" | "control"
    ) {
        let persist = Instant::now();
        let saved = match &journal {
            Some(journal) => {
                crawl_store::save_journal_snapshot(journal, &opts, &collected, &settings, None)?
            }
            None => crawl_store::save_with_config(&opts, &collected, &settings, None)?.1,
        };
        storage += persist.elapsed().as_secs_f64();
        metrics["snapshotBytes"] = json!(fs::metadata(&saved)?.len());
        snapshot_path = Some(saved);
    }
    if matches!(worker.mode.as_str(), "phases" | "rendered") {
        // Inventory verification runs in the driver after the timed network and rule phases.
        let stats = fixture_request(&worker.origin, "/__stats")?;
        write_json("collection-stats.json", &serde_json::from_reader(stats)?)?;
        write_json("inventory.json", &inventory(&collected)?)?;
        let analysis = Instant::now();
        let mut audit =
            engine::analyze_contexts_configured(&opts, &settings, collected, cancel, |_| {})?;
        metrics["analysisSeconds"] = json!(analysis.elapsed().as_secs_f64());
        metrics["analysisRequests"] = json!(request_total(&worker.origin)? - collection_requests);
        metrics["auditRuleCoverage"] = audit["ruleCoverage"].clone();
        write_json("measurement.json", &metrics)?;
        let persist = Instant::now();
        let mut file = std::io::BufWriter::new(fs::File::create("audit.json")?);
        reports::write_audit_json(&mut audit, &mut file)?;
        std::io::Write::flush(&mut file)?;
        storage += persist.elapsed().as_secs_f64();
        audit_exported = true;
    } else {
        write_json("inventory.json", &inventory(&collected)?)?;
    }
    if let Some(saved) = snapshot_path {
        let persisted: Value = serde_json::from_reader(fs::File::open(saved)?)?;
        ensure!(
            persisted["pageRecords"].as_array().map(Vec::len) == Some(worker.pages),
            "saved snapshot record count differs"
        );
        metrics["storageSeconds"] = json!(storage);
    }
    if audit_exported {
        let analyzed = inspect_audit(std::io::BufReader::new(fs::File::open("audit.json")?))?;
        metrics["reportBytes"] = json!(fs::metadata("audit.json")?.len());
        write_json("audit-checks.json", &analyzed)?;
    }
    write_json("measurement.json", &metrics)
}

fn driver(profile: &str) -> Result<()> {
    let status = Command::new("python3")
        .arg(DRIVER)
        .arg(profile)
        .arg(env::current_exe()?)
        .arg(BIN)
        .arg(if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        })
        .status()?;
    ensure!(
        status.success(),
        "crawl benchmark driver exited with {status}"
    );
    Ok(())
}

#[test]
fn smoke() -> Result<()> {
    const PAGES: usize = 100;
    let paths = (1..PAGES)
        .map(|index| format!("/page/{index}"))
        .collect::<BTreeSet<_>>();
    let links = paths
        .iter()
        .map(|path| format!("<a href='{path}'>Page</a>"))
        .collect::<String>();
    let mut expected = paths.clone();
    expected.insert("/".to_owned());
    let site = Server::new(move |request| match request.path.as_str() {
        "/" => Response::html(format!("<!doctype html><title>Home</title>{links}")),
        "/robots.txt" => Response::new(200, "User-agent: *\n").header("Content-Type", "text/plain"),
        path if paths.contains(path) => {
            Response::html("<!doctype html><title>Page</title><a href='/'>Home</a>")
        }
        _ => Response::new(404, ""),
    });
    let worker = Worker {
        origin: site.url(""),
        pages: PAGES,
        concurrency: 3,
        scenario: "healthy".into(),
        policy: "local-throughput".into(),
        mode: "collection".into(),
        journal_id: None,
    };
    let collected = engine::collect_pages_configured(
        &worker.options()?,
        &worker.settings(),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )?;
    assert_eq!(collected.attempted, PAGES);
    assert_eq!(collected.failures, 0);
    assert_eq!(collected.page_records.len(), PAGES);
    for record in collected.page_records {
        assert_eq!(record["statusCode"], 200, "{record}");
        let path = path(record["url"].as_str().context("missing record URL")?)?;
        assert!(
            expected.remove(&path),
            "unexpected or duplicate path: {path}"
        );
    }
    assert!(expected.is_empty(), "missing paths: {expected:?}");

    if env::var("SONJOO_BENCH_FIXTURE_SMOKE").as_deref() == Ok("1") {
        driver("smoke")?;
    }
    Ok(())
}

#[test]
fn core_and_benchmark_accept_large_page_budgets() -> Result<()> {
    let mut worker = Worker {
        origin: "http://127.0.0.1:8080".into(),
        pages: 0,
        concurrency: 1,
        scenario: "healthy".into(),
        policy: "local-throughput".into(),
        mode: "collection".into(),
        journal_id: None,
    };
    assert!(
        worker
            .options()
            .err()
            .unwrap()
            .to_string()
            .contains("page-record budget")
    );
    for pages in [10_000, 10_001, 5_000_000, usize::MAX] {
        worker.pages = pages;
        let opts = worker.options()?;
        assert_eq!(opts.max_pages, pages);
        let configured = engine::AuditOptions::from_config(opts.url, &worker.settings())?;
        assert_eq!(configured.max_pages, pages);
        configured.validate()?;
    }
    let mut opts = worker.options()?;
    opts.max_pages = 0;
    assert!(opts.validate().is_err());
    let error = engine::collect_pages(&opts, Arc::new(AtomicBool::new(false)), |_| {})
        .err()
        .context("zero-budget crawl started")?;
    assert!(error.to_string().contains("maxPages must be at least 1"));
    Ok(())
}

#[test]
#[ignore = "opt-in release benchmark; choose SONJOO_BENCH_PROFILE"]
fn benchmark() -> Result<()> {
    if let Some(spec) = env::var_os("SONJOO_BENCH_WORKER_SPEC") {
        return collect(serde_json::from_reader(fs::File::open(spec)?)?);
    }
    let profile = env::var("SONJOO_BENCH_PROFILE")
        .context("set SONJOO_BENCH_PROFILE to baseline, scale, rendered or recovery")?;
    ensure!(
        matches!(
            profile.as_str(),
            "baseline" | "scale" | "rendered" | "recovery"
        ),
        "unknown benchmark profile: {profile}"
    );
    ensure!(
        !cfg!(debug_assertions),
        "benchmark profiles require --release"
    );
    driver(&profile)
}
