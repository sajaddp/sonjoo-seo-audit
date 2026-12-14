//! Keep this scenario in its own test binary. Independent runs share one
//! process allowance, including when Cargo runs other targets in parallel.
#[allow(dead_code)] // Shared loopback fixture also supports the TLS suite.
mod network_support;

use anyhow::{ensure, Result};
use flate2::read::GzDecoder;
use network_support::{Response, Server};
use serde_json::{json, Value};
use sonjoo::{
    config,
    crawl_store::{self, CrawlJournal},
    engine::{self, AuditOptions},
    storage::Store,
};
use std::{sync::Barrier, thread};

const PAGES: usize = 17;

#[test]
fn pressure_preserves_pending_work_and_concurrent_reports() -> Result<()> {
    // Pin the production process to the reference budget without changing
    // the test runner's environment or relying on the host's available RAM.
    if std::env::var("SONJOO_PROCESS_MEMORY_BYTES").as_deref() != Ok("2147483648") {
        let result = std::process::Command::new(std::env::current_exe()?)
            .env("SONJOO_PROCESS_MEMORY_BYTES", "2147483648")
            .arg("--nocapture")
            .status()?;
        ensure!(result.success(), "Reference-budget process failed");
        return Ok(());
    }
    let site = Server::new(|request| match request.path.as_str() {
        "/" => Response::html(format!(
            "<title>Index</title><h1>Home</h1>{}",
            (1..PAGES)
                .map(|id| format!("<a href='/page/{id}'>Page {id}</a>"))
                .collect::<String>()
        )),
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/page/1" => Response::html("<h1>Missing title</h1>"),
        path if path.starts_with("/page/") => Response::html(format!(
            "<title>{path}</title><h1>{path}</h1><p>{}</p>",
            "sample ".repeat(96_000)
        )),
        _ => Response::new(404, ""),
    });
    let config = config::merge_configs(
        &config::default_config(),
        &json!({
            "crawler":{"memory_budget_bytes":536870912, "delay_ms":0,"per_host_delay_ms":0,"per_host_concurrency":5},
            "rules":{"enable":["core-title-present","core-h1-present"]},
            "external_links":{"enabled":false}
        }),
    );
    let mut opts = AuditOptions {
        url: site.url("/"),
        crawl: true,
        max_pages: 1,
        concurrency: 20,
        measure_cwv: false,
        discover_sitemaps: Some(false),
        ..Default::default()
    };
    let dir = tempfile::tempdir()?;
    let root = Some(dir.path());
    let journal = CrawlJournal::create(root, &opts, &config)?;
    let id = journal.id().to_owned();
    assert_eq!(
        engine::collect_journal_snapshot(&opts, &config, Default::default(), &journal, |_| {})?
            .page_count(),
        1
    );
    drop(journal);
    opts.max_pages = PAGES;
    let entry_requests = site.count("/");

    // Seven readers leave about 12 MiB or 41 MiB free. Exercise rejection
    // before the 40 MiB robots response and before the 42 MiB worker.
    for (tags, stage) in [(490_000, "robots.txt response"), (482_000, "crawl worker")] {
        for _ in 0..3 {
            under_pressure(tags, || {
                let journal = CrawlJournal::resume(root, &id)?;
                let error = engine::collect_journal_snapshot(
                    &opts,
                    &config,
                    Default::default(),
                    &journal,
                    |_| {},
                )
                .err()
                .expect("a worker was admitted under pressure");
                let message = error.to_string();
                ensure!(
                    message.starts_with(&format!("resource-exhausted: {stage}"))
                        && message.contains("process-wide"),
                    "{error:#}"
                );
                Ok(())
            })?;
        }
    }

    // Leave room for one HTTP worker and its parser, but not a second
    // worker. The scheduler must drain each observation and keep going.
    under_pressure(478_000, || {
        let journal = CrawlJournal::resume(root, &id)?;
        let resumed =
            engine::collect_journal_snapshot(&opts, &config, Default::default(), &journal, |_| {})?;
        assert_eq!(resumed.page_count(), PAGES);
        assert_eq!(site.count("/"), entry_requests);
        for id in 1..PAGES {
            assert_eq!(site.count(&format!("/page/{id}")), 1);
        }
        Ok(())
    })?;

    let store = Store::at(dir.path().join("audits.db"))?;
    let audit = || engine::audit_spooled(&opts, &config, Default::default(), |_| {});
    let save = |report: &engine::SpooledAudit| {
        store.save_spooled_with(report, "test", None, Some(&config))
    };
    let download = |id: &str| -> Result<Value> {
        let (file, len) = store.spool_gzip_json_report(id, false)?;
        assert_eq!(len, file.metadata()?.len());
        // Decode the small fixture only in this oracle, including the gzip trailer.
        let saved: Value = serde_json::from_reader(GzDecoder::new(file))?;
        let report = &saved["result"];
        assert_eq!(report["crawledPages"], PAGES);
        let mut findings = std::collections::BTreeMap::new();
        for category in report["categoryResults"].as_array().unwrap() {
            for row in category["results"].as_array().unwrap() {
                let key = (
                    row["ruleId"].as_str().unwrap(),
                    row["details"]["pageUrl"].as_str().unwrap(),
                );
                assert!(
                    findings.insert(key, &row["status"]).is_none(),
                    "duplicate {key:?}"
                );
            }
        }
        assert_eq!(findings.len(), 2 * PAGES);
        for id in 0..PAGES {
            let url = if id == 0 {
                site.url("/")
            } else {
                site.url(&format!("/page/{id}"))
            };
            assert_eq!(findings[&("core-h1-present", url.as_str())], "pass");
            assert_eq!(
                findings[&("core-title-present", url.as_str())],
                if id == 1 { "fail" } else { "pass" }
            );
        }
        Ok(saved)
    };
    let first = save(&audit()?)?;
    let expected = download(&first)?;

    // Complete both audits before the barrier so a failed audit cannot
    // leave the other threads blocked while waiting to save.
    let pair = thread::scope(|s| -> Result<_> {
        let second = s.spawn(audit);
        let third = audit();
        Ok([second.join().unwrap()?, third?])
    })?;
    let start = Barrier::new(4);
    thread::scope(|s| -> Result<()> {
        let gate = &start;
        let writers = pair.map(|report| {
            s.spawn(move || {
                gate.wait();
                save(&report)
            })
        });
        let readers = [(); 2].map(|_| {
            s.spawn(|| {
                start.wait();
                download(&first)
            })
        });
        for reader in readers {
            assert_eq!(reader.join().unwrap()?, expected);
        }
        for writer in writers {
            download(&writer.join().unwrap()?)?;
        }
        Ok(())
    })?;
    assert_eq!(store.list(None, 10, 0)?.len(), 3);
    Ok(())
}

// The raw tree and rendered markup share one live page lease. Ten
// independent readers contend for seven slots in the process allowance.
fn under_pressure(tags: usize, check: impl FnOnce() -> Result<()>) -> Result<()> {
    let snapshot = json!({"url":"https://example.test/","pages":[{
        "url":"https://example.test/","html":"<br>".repeat(4_000),
        "renderedHtml":"<br>".repeat(tags-4_000)
    }]});
    let start = Barrier::new(10);
    let drain = std::sync::RwLock::new(());
    thread::scope(|scope| {
        let hold = drain.write().unwrap();
        let (send, results) = std::sync::mpsc::channel();
        for _ in 0..10 {
            let send = send.clone();
            let (start, drain, snapshot) = (&start, &drain, &snapshot);
            scope.spawn(move || {
                start.wait();
                let page = crawl_store::load_value(snapshot);
                send.send(page.as_ref().err().map(ToString::to_string))
                    .unwrap();
                drop(send);
                // Keep the DOM on its owner thread until the journal attempt ends.
                let _released = drain.read();
                drop(page);
            });
        }
        drop(send);
        let held: Vec<_> = results.into_iter().collect();
        assert_eq!(held.iter().filter(|error| error.is_none()).count(), 7);
        for error in held.iter().flatten() {
            ensure!(
                error.starts_with("resource-exhausted: rendered HTML parser"),
                "{error}"
            );
        }
        let result = check();
        drop(hold);
        result
    })
}
