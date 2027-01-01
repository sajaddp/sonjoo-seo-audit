mod network_support;
use network_support::{Response, Server};
use sonjoo::{
    context::{Fetcher, RequestOptions, StatusCache, TransportOptions, parse_retry_after},
    crawler::{self, CrawlOptions, RobotsMatcher},
    sitemap,
    url_filter::UrlFilterOptions,
};
use std::{
    collections::HashMap,
    io::Write,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;
fn fetcher(server: &Server) -> Fetcher {
    Fetcher::new(&Url::parse(&server.base).unwrap(), 1000).with_options(TransportOptions {
        timeout_ms: 1000,
        backoff_base_ms: 5,
        max_retry_after_ms: 100,
        ..Default::default()
    })
}
fn crawl_options() -> CrawlOptions {
    CrawlOptions {
        max_pages: 30,
        concurrency: 3,
        timeout_ms: 1000,
        backoff_base_ms: 5,
        max_retry_after_ms: 100,
        ..Default::default()
    }
}
fn crawl(site: &Server, options: CrawlOptions) -> crawler::CrawlOutcome {
    crawler::crawl(
        &site.url("/"),
        &options,
        fetcher(site),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap()
}

#[test]
fn sitemap_discovery_uses_the_crawl_queue_and_its_existing_policy() {
    let other = Server::new(|_| Response::html("<title>Outside crawl scope</title>"));
    let other_origin = other.base.clone();
    let site = Server::new(move |request| {
        let origin = format!("http://{}", request.headers["host"]);
        match request.path.as_str() {
            "/" => Response::html(
                r#"<a href="/include/linked?utm_source=raw&amp;b=2&amp;a=1#top">Linked</a>"#,
            ),
            "/robots.txt" => Response::new(
                200,
                format!(
                    "User-agent: *\nDisallow: /include/robots\nDisallow: /blocked-map.xml\nSitemap: {origin}/index.xml\nSitemap: {origin}/blocked-map.xml\n"
                ),
            ),
            "/index.xml" => Response::new(
                200,
                format!(
                    "<sitemapindex><sitemap><loc>{origin}/eligible.xml</loc></sitemap></sitemapindex>"
                ),
            ),
            "/eligible.xml" => {
                let urls = [
                    format!("{origin}/include/sole"),
                    format!("{origin}/include/linked?b=2&amp;a=1&amp;gclid=map#foot"),
                    format!("{origin}/include/robots"),
                    format!("{origin}/include/exclude"),
                    format!("{origin}/outside-filter"),
                    format!("{origin}/include/file.pdf"),
                    format!("{origin}/include/redirect-blocked"),
                    format!("{origin}/include/redirect-outside"),
                    format!("{other_origin}/include/wrong-origin"),
                ];
                let entries = urls
                    .iter()
                    .map(|url| format!("<url><loc>{url}</loc></url>"))
                    .collect::<String>();
                Response::new(200, format!("<urlset>{entries}</urlset>"))
            }
            "/include/redirect-blocked" => {
                Response::new(302, "").header("Location", "/include/robots")
            }
            "/include/redirect-outside" => {
                Response::new(302, "").header("Location", &format!("{other_origin}/redirected"))
            }
            _ => Response::html("<title>Available fixture page</title>"),
        }
    });
    let options = CrawlOptions {
        filter: UrlFilterOptions {
            include: vec!["/include/**".into()],
            exclude: vec!["/include/exclude".into()],
            ..Default::default()
        },
        ..crawl_options()
    };
    let baseline = crawl(&site, options.clone());
    assert_eq!(baseline.pages.len(), 2);
    assert_eq!(site.count("/index.xml"), 0);
    assert_eq!(site.count("/include/sole"), 0);
    let active = crawl(
        &site,
        CrawlOptions {
            discover_sitemaps: true,
            ..options
        },
    );
    assert_eq!(active.pages.len(), 3);
    assert_eq!(active.records.len(), 5);
    let linked = site.url("/include/linked?a=1&b=2");
    let sitemap_only = site.url("/include/sole");
    assert_eq!(
        site.count("/include/linked?a=1&b=2"),
        2,
        "one fetch per crawl"
    );
    assert_eq!(site.count("/include/sole"), 1);
    assert_eq!(active.discovery_sources[&linked], ["link", "sitemap"]);
    assert_eq!(active.discovery_sources[&sitemap_only], ["sitemap"]);
    for path in [
        "/include/robots",
        "/include/exclude",
        "/outside-filter",
        "/include/file.pdf",
        "/blocked-map.xml",
    ] {
        assert_eq!(site.count(path), 0, "{path}");
    }
    assert!(other.requests.lock().unwrap().is_empty());
}

#[test]
fn policy_blocked_sitemap_redirects_do_not_abandon_a_healthy_origin() {
    let site = Server::new(|request| match request.path.as_str() {
        "/sitemap.xml" => {
            let origin = format!("http://{}", request.headers["host"]);
            let entries = (0..10)
                .map(|i| format!("<url><loc>{origin}/alias/{i}</loc></url>"))
                .collect::<String>();
            Response::new(
                200,
                format!("<urlset>{entries}<url><loc>{origin}/valid</loc></url></urlset>"),
            )
        }
        path if path.starts_with("/alias/") => {
            Response::new(302, "").header("Location", "/blocked")
        }
        _ => Response::html("<title>Fixture page</title>"),
    });
    let result = crawl(
        &site,
        CrawlOptions {
            discover_sitemaps: true,
            concurrency: 1,
            filter: UrlFilterOptions {
                exclude: vec!["/blocked".into()],
                ..Default::default()
            },
            ..crawl_options()
        },
    );
    assert_eq!(site.count("/blocked"), 0);
    assert_eq!(site.count("/valid"), 1);
    assert_eq!(result.report["abandonedHosts"], serde_json::json!([]));
    assert_eq!(
        result.snapshot["_discoveryMeasurement"][site.url("/alias/0")],
        "redirect-policy-blocked"
    );
    assert_eq!(result.report["discovery"]["unmeasured"], 10);
}

#[test]
fn rendered_discovery_adds_only_new_normalized_destinations_and_survives_render_failure() {
    use sonjoo::browser::BrowserResult;
    let site = Server::new(|request| match request.path.as_str() {
        "/" => Response::html(
            r#"<a href="/static?utm_source=raw&amp;lang=en#intro">Static</a>
               <a href="/changed-to-follow" rel="nofollow">Change after rendering</a>
               <a href="/unrenderable">A page with a render failure</a>
               <a href="/rendered-error">A browser error response</a>"#,
        ),
        "/unrenderable" => Response::html(r#"<a href="/from-raw-fallback">Raw fallback</a>"#),
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /blocked"),
        _ => Response::html("<title>Available fixture page</title>"),
    });
    let workers = Mutex::new(std::collections::HashSet::new());
    let render = |url: &str, _: &Fetcher| {
        workers.lock().unwrap().insert(std::thread::current().id());
        let html = if url == site.url("/") {
            r##"<a href="/static?lang=en&amp;utm_medium=render#copy">Retained static link</a>
               <a href="/changed-to-follow">Now followable</a>
               <a href="/rendered/first?gclid=ignored#copy">JavaScript only</a>
               <a href="/rendered/first#duplicate" rel="nofollow">Duplicate</a>
               <a href="/ignored-link" rel="nofollow">Unfollowed</a>
               <a href="/blocked">Robots blocked</a>
               <a href="/asset.js">Asset</a>
               <a href="#section">Same document</a>
               <a href="javascript:void(0)">Script action</a>
               <a href="http://localhost:81/not-in-scope">Different origin</a>"##
        } else if url == site.url("/unrenderable") {
            anyhow::bail!("fixture cannot render this page")
        } else if url == site.url("/rendered/first") {
            r#"<a href="next">Follow a second JavaScript discovery</a>"#
        } else if url == site.url("/rendered-error") {
            r#"<a href="/from-error-document">Link on a browser error document</a>"#
        } else {
            "<title>Render without links</title>"
        };
        Ok(BrowserResult {
            html: html.into(),
            status_code: if url == site.url("/rendered-error") {
                404
            } else {
                200
            },
            response_time_ms: 0.,
            cwv: serde_json::Value::Null,
            diagnostics: serde_json::json!({"documentUrl": url}),
            assets: vec![],
            probes: serde_json::Value::Null,
            coverage: None,
            mobile_html: None,
        })
    };
    let outcome = crawler::crawl_with_renderer(
        &site.url("/"),
        &crawl_options(),
        fetcher(&site),
        Arc::default(),
        Some(&render),
        |_| {},
    )
    .unwrap();
    assert!(workers.into_inner().unwrap().len() <= crawl_options().concurrency);
    assert_eq!(outcome.pages.len(), 8);
    assert_eq!(outcome.discovery_sources[&site.url("/")], ["entry"]);
    assert_eq!(
        outcome.report["discovery"]["javascript"]["pagesUnmeasured"],
        2
    );
    assert_eq!(
        outcome.discovery_sources[&site.url("/static?lang=en")],
        ["link"]
    );
    assert_eq!(
        outcome.discovery_sources[&site.url("/changed-to-follow")],
        ["link", "javascript"]
    );
    assert_eq!(
        outcome.discovery_sources[&site.url("/rendered/first")],
        ["javascript"]
    );
    assert_eq!(
        outcome.discovery_sources[&site.url("/rendered/next")],
        ["javascript"]
    );
    assert_eq!(outcome.depth_by_url[&site.url("/rendered/next")], 2);
    for path in [
        "/from-raw-fallback",
        "/changed-to-follow",
        "/rendered/first",
        "/rendered/next",
    ] {
        assert_eq!(site.count(path), 1, "{path}");
    }
    for path in [
        "/ignored-link",
        "/blocked",
        "/asset.js",
        "/from-error-document",
    ] {
        assert_eq!(site.count(path), 0, "{path}");
    }
}

#[test]
fn capped_sitemap_discovery_keeps_its_frontier_and_sources_across_journal_resume() {
    use sonjoo::{config, crawl_store::CrawlJournal, engine};

    let updated = Arc::new(AtomicBool::new(false));
    let site = Server::new({
        let updated = updated.clone();
        move |request| match request.path.as_str() {
            "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
            "/sitemap.xml" => {
                let path = if updated.load(Ordering::Acquire) {
                    "/changed"
                } else {
                    "/original"
                };
                Response::new(
                    200,
                    format!(
                        "<urlset><url><loc>http://{}{path}</loc></url></urlset>",
                        request.headers["host"]
                    ),
                )
            }
            _ => Response::html("<title>Available fixture page</title>"),
        }
    });
    let settings = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"delay_ms":0,"per_host_delay_ms":0}}),
    );
    let opts = engine::AuditOptions {
        url: site.url("/"),
        crawl: true,
        discover_sitemaps: Some(true),
        max_pages: 1,
        measure_cwv: false,
        ..Default::default()
    };
    let directory = tempfile::tempdir().unwrap();
    let journal = CrawlJournal::create(Some(directory.path()), &opts, &settings).unwrap();
    let id = journal.id().to_owned();
    let capped = engine::collect_pages_with_journal(
        &opts,
        &settings,
        Arc::default(),
        Some(&journal),
        |_| {},
    )
    .unwrap();
    assert_eq!(capped.pages.len(), 1);
    assert_eq!(site.count("/original"), 0);
    assert_eq!(site.count("/sitemap.xml"), 1);
    let entry_requests = site.count("/");
    drop(journal);
    updated.store(true, Ordering::Release);

    let journal = CrawlJournal::resume(Some(directory.path()), &id).unwrap();
    let resumed = engine::collect_pages_with_journal(
        &engine::AuditOptions {
            max_pages: 10,
            ..opts
        },
        &settings,
        Arc::default(),
        Some(&journal),
        |_| {},
    )
    .unwrap();
    assert_eq!(resumed.pages.len(), 2);
    let original = resumed
        .page_records
        .iter()
        .find(|row| row["url"] == site.url("/original"))
        .unwrap();
    assert_eq!(original["discoverySources"], serde_json::json!(["sitemap"]));
    assert_eq!(site.count("/original"), 1);
    assert_eq!(site.count("/changed"), 0);
    assert_eq!(site.count("/sitemap.xml"), 1);
    assert_eq!(site.count("/"), entry_requests);
}

#[test]
fn deadline_during_sitemap_discovery_keeps_historical_sources_across_repeated_resumes() {
    use sonjoo::{config, crawl_store::CrawlJournal, engine};

    let refreshed = Arc::new(AtomicBool::new(false));
    let site = Server::new({
        let refreshed = refreshed.clone();
        move |request| {
            let origin = format!("http://{}", request.headers["host"]);
            let location = |path| {
                Response::new(
                    200,
                    format!("<urlset><url><loc>{origin}{path}</loc></url></urlset>"),
                )
            };
            match request.path.as_str() {
                "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
                "/sitemap.xml" => Response::new(
                    200,
                    format!(
                        "<sitemapindex><sitemap><loc>{origin}/first.xml</loc></sitemap>\
                        <sitemap><loc>{origin}/delayed.xml</loc></sitemap></sitemapindex>"
                    ),
                ),
                "/first.xml" => location(if refreshed.load(Ordering::Acquire) {
                    "/replacement"
                } else {
                    "/prior"
                }),
                "/delayed.xml" => {
                    if !refreshed.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(1200));
                    }
                    location("/late")
                }
                _ => Response::html("<title>Available fixture page</title>"),
            }
        }
    });
    let settings = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"delay_ms":0,"per_host_delay_ms":0}}),
    );
    let opts = engine::AuditOptions {
        url: site.url("/"),
        crawl: true,
        discover_sitemaps: Some(true),
        max_duration: Some(1),
        measure_cwv: false,
        ..Default::default()
    };
    let directory = tempfile::tempdir().unwrap();
    let journal = CrawlJournal::create(Some(directory.path()), &opts, &settings).unwrap();
    let id = journal.id().to_owned();
    let collect = |options: &engine::AuditOptions, journal: &CrawlJournal| {
        engine::collect_pages_with_journal(
            options,
            &settings,
            Arc::default(),
            Some(journal),
            |_| {},
        )
        .unwrap()
    };
    let first = collect(&opts, &journal);
    assert_eq!(first.crawl_report["stoppedByDeadline"], true);
    assert_eq!(
        first.crawl_report["discovery"]["sitemap"]["complete"],
        false
    );
    assert_eq!(
        site.count("/prior"),
        0,
        "discovered but outside the first run's deadline"
    );
    drop(journal);
    refreshed.store(true, Ordering::Release);

    let opts = engine::AuditOptions {
        max_duration: None,
        ..opts
    };
    for _ in 0..2 {
        let journal = CrawlJournal::resume(Some(directory.path()), &id).unwrap();
        let resumed = collect(&opts, &journal);
        assert_eq!(
            resumed.crawl_report["discovery"]["sitemap"]["complete"],
            true
        );
        assert_eq!(
            resumed.crawl_report["discovery"]["bySource"]["sitemap"],
            serde_json::json!({"eligible":3,"measured":3,"unmeasured":0})
        );
        for path in ["/prior", "/replacement", "/late"] {
            let row = resumed
                .page_records
                .iter()
                .find(|row| row["url"] == site.url(path))
                .unwrap();
            assert_eq!(
                row["discoverySources"],
                serde_json::json!(["sitemap"]),
                "{path}"
            );
            assert_eq!(site.count(path), 1, "{path}");
        }
        assert_eq!(
            site.count("/sitemap.xml"),
            2,
            "the finished inventory is reused"
        );
    }
}

fn network_oracle() -> serde_json::Value {
    let value: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/network-reference.json")).unwrap();
    value
}
fn oracle_response(route: &serde_json::Value, request: &network_support::Request) -> Response {
    let status = if request.method == "HEAD" {
        route["headStatus"].as_u64()
    } else {
        None
    }
    .or_else(|| route["status"].as_u64())
    .unwrap_or(200) as u16;
    let mut response = Response::new(status, route["body"].as_str().unwrap_or(""));
    for (k, v) in route["headers"].as_object().into_iter().flatten() {
        response = response.header(k, v.as_str().unwrap());
    }
    response
}
fn normalize_oracle(value: &serde_json::Value, server: &Server) -> serde_json::Value {
    serde_json::from_str(&value.to_string().replace(&server.base, "BASE").replace(
        Url::parse(&server.base).unwrap().authority(),
        "BASE_AUTHORITY",
    ))
    .unwrap()
}
fn request_sequence(server: &Server) -> serde_json::Value {
    serde_json::json!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|(r, _)| format!("{} {}", r.method, r.path))
            .collect::<Vec<_>>()
    )
}
#[test]
fn retry_after_parses_seconds_dates_and_invalid_values() {
    assert_eq!(parse_retry_after(Some("1.5"), 0), Some(1500));
    for date in [
        "Sunday, 06-Nov-94 08:49:37 GMT",
        "Sun Nov  6 08:49:37 1994",
        "1994-11-06T09:49:37+01:00",
    ] {
        assert_eq!(
            parse_retry_after(Some(date), 784111776000),
            Some(1000),
            "{date}"
        );
    }
    assert_eq!(
        parse_retry_after(Some("Wed, 21 Oct 2015 07:28:00 GMT"), 1445412479000),
        Some(1000)
    );
    assert_eq!(parse_retry_after(Some("soon"), 0), None);
    assert_eq!(parse_retry_after(None, 0), None);
    for invalid in [
        "-1",
        "+1",
        "1.",
        "Wed, 21 Oct 2015 07:28:00 XYZ",
        "Wed, 21 Oct 2015 07:28:60 GMT",
    ] {
        assert_eq!(parse_retry_after(Some(invalid), 1445412479000), None);
    }
}
#[test]
fn retry_after_resolves_two_digit_years_against_the_supplied_clock() {
    // At 2026-12-15 00:00:00 UTC, 2060 is inside the 50-year window.
    let now = 1_797_292_800_000;
    assert_eq!(
        parse_retry_after(Some("Thursday, 01-Jan-60 00:00:00 GMT"), now),
        Some(1_042_848_000_000)
    );
    assert_eq!(
        parse_retry_after(Some("Sunday, 06-Nov-94 08:49:37 GMT"), now),
        Some(0)
    );
}
#[test]
fn status_retries_head_get_four_times_and_does_not_call_refusal_broken() {
    let site = Server::new(|_| Response::new(429, "").header("Retry-After", "0"));
    let f = fetcher(&site);
    assert_eq!(f.fetch_status(&site.url("/busy")).unwrap().status, 429);
    assert_eq!(site.count("/busy"), 8);
    assert_eq!(f.request_count(), 8);
    assert_eq!(f.fetch_status(&site.url("/busy#part")).unwrap().status, 429);
    assert_eq!(site.count("/busy"), 8);
}
#[test]
fn pending_request_memo_is_shared_by_concurrent_callers() {
    let site = Server::new(|_| {
        std::thread::sleep(Duration::from_millis(30));
        Response::new(200, "OK")
    });
    let f = fetcher(&site);
    std::thread::scope(|scope| {
        let handles = (0..20)
            .map(|_| {
                let f = f.clone();
                let url = site.url("/same");
                scope.spawn(move || f.fetch_status(&url).unwrap().status)
            })
            .collect::<Vec<_>>();
        for h in handles {
            assert_eq!(h.join().unwrap(), 200)
        }
    });
    assert_eq!(site.count("/same"), 1);
}
#[test]
fn per_host_and_global_limits_apply_to_actual_http_connections() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let site = Server::new({
        let active = active.clone();
        let peak = peak.clone();
        move |_| {
            let count = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(count, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30));
            active.fetch_sub(1, Ordering::SeqCst);
            Response::new(200, "")
        }
    });
    let f = fetcher(&site).with_options(TransportOptions {
        concurrency: 10,
        per_host_concurrency: 2,
        ..Default::default()
    });
    std::thread::scope(|scope| {
        for n in 0..8 {
            let f = f.clone();
            let url = site.url(&format!("/{n}"));
            scope.spawn(move || f.fetch_status(&url).unwrap());
        }
    });
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}
#[test]
fn global_limit_bounds_actual_requests_across_distinct_host_authorities() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let sites = (0..3)
        .map(|_| {
            let active = active.clone();
            let peak = peak.clone();
            Server::new(move |_| {
                let count = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(count, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                active.fetch_sub(1, Ordering::SeqCst);
                Response::new(200, "")
            })
        })
        .collect::<Vec<_>>();
    let f = fetcher(&sites[0]).with_options(TransportOptions {
        concurrency: 2,
        per_host_concurrency: 3,
        ..Default::default()
    });
    std::thread::scope(|scope| {
        for (host, site) in sites.iter().enumerate() {
            for n in 0..3 {
                let f = f.clone();
                let url = site.url(&format!("/{host}-{n}"));
                scope.spawn(move || f.fetch_status(&url).unwrap());
            }
        }
    });
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}
#[test]
fn reduced_memory_budget_limits_workers_without_dropping_pages() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let site = Server::new({
        let active = active.clone();
        let peak = peak.clone();
        move |request| {
            if request.path == "/" {
                let links = (1..=24)
                    .map(|n| format!("<a href=\"/{n}\">{n}</a>"))
                    .collect::<String>();
                return Response::new(200, links);
            }
            let count = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(count, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30));
            active.fetch_sub(1, Ordering::SeqCst);
            Response::new(200, "<title>Collected</title>")
        }
    });
    let options = CrawlOptions {
        max_pages: 25,
        memory_budget_bytes: 512 * 1024 * 1024,
        concurrency: 20,
        respect_robots: false,
        ..Default::default()
    };
    let result = crawler::crawl(
        &site.url("/"),
        &options,
        fetcher(&site).with_options(TransportOptions {
            concurrency: 20,
            per_host_concurrency: 20,
            ..Default::default()
        }),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.records.len(), options.max_pages);
    assert!(result.errors.is_empty());
    for n in 1..=24 {
        assert_eq!(site.count(&format!("/{n}")), 1);
    }
    assert!((1..=6).contains(&peak.load(Ordering::SeqCst)));
}

#[test]
fn failed_audit_transaction_does_not_publish_a_report() {
    let site = Server::new(|request| match request.path.as_str() {
        "/" => Response::new(200, "<title>Audit fixture</title><p>Observed content.</p>")
            .header("Content-Type", "text/html"),
        _ => Response::new(404, ""),
    });
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("audits.db");
    sonjoo::storage::Store::at(db.clone()).unwrap();
    let connection = rusqlite::Connection::open(db).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER reject_finding
             BEFORE INSERT ON audit_results
             BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;",
        )
        .unwrap();
    let report = directory.path().join("audit.json.gz");
    let mut audit = std::process::Command::new(env!("CARGO_BIN_EXE_sonjoo"));
    audit
        .current_dir(directory.path())
        .env("SONJOO_HOME", directory.path())
        .args([
            "audit",
            &site.url("/"),
            "--crawl",
            "--max-pages",
            "1",
            "--categories",
            "core",
            "--no-render",
            "--fail-under",
            "70",
            "--format",
            "json.gz",
            "--save",
            "--output",
        ])
        .arg(&report);
    let result = audit.output().unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "{stderr}");
    assert!(stderr.contains("fixture write failure"), "{stderr}");
    assert!(!report.exists());
    for sql in [
        "SELECT count(*) FROM audits",
        "SELECT count(*) FROM audit_results",
        "SELECT count(*) FROM native_audit_archives",
        "SELECT count(*) FROM native_audit_chunks",
        "SELECT count(*) FROM native_audits",
        "SELECT count(*) FROM audit_checkpoints",
    ] {
        assert_eq!(
            connection
                .query_row(sql, [], |row| row.get::<_, u64>(0))
                .unwrap(),
            0
        );
    }
    // Retry the same request after removing the write failure. The captured
    // page is durable, but neither a report nor a receipt has been published.
    let requests = site.count("/");
    assert!(requests > 0);
    connection
        .execute_batch("DROP TRIGGER reject_finding")
        .unwrap();
    let retry = audit.output().unwrap();
    let stderr = String::from_utf8_lossy(&retry.stderr);
    // Saving succeeds, but the one-page fixture still fails the score gate.
    assert_eq!(retry.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("Resuming interrupted audit"), "{stderr}");
    assert!(stderr.contains("score provisional"), "{stderr}");
    assert!(report.is_file());
    assert_eq!(site.count("/"), requests);
    let published: (i64, i64) = connection
        .query_row(
            "SELECT count(*), count(c.token) FROM audits a
             LEFT JOIN audit_checkpoints c USING (audit_id)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(published, (1, 1));
    assert!(
        !connection
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn long_paused_host_does_not_hold_global_slot_and_cancel_is_responsive() {
    let busy = Server::new(|_| Response::new(429, "").header("Retry-After", "60"));
    let okay = Server::new(|_| Response::new(200, "OK"));
    let cancel = Arc::new(AtomicBool::new(false));
    let f = fetcher(&busy)
        .with_cancel(cancel.clone())
        .with_options(TransportOptions {
            concurrency: 1,
            per_host_concurrency: 2,
            ..Default::default()
        });
    std::thread::scope(|scope| {
        let worker = {
            let f = f.clone();
            let url = busy.url("/busy");
            scope.spawn(move || f.fetch_status(&url))
        };
        let until = Instant::now() + Duration::from_secs(2);
        while busy.count("/busy") < 2 {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
        let start = Instant::now();
        assert_eq!(f.fetch_status(&okay.url("/ok")).unwrap().status, 200);
        assert!(start.elapsed() < Duration::from_secs(1));
        cancel.store(true, Ordering::Relaxed);
        let start = Instant::now();
        assert!(
            worker
                .join()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("aborted")
        );
        assert!(start.elapsed() < Duration::from_millis(250));
    });
}
#[test]
fn caller_budget_does_not_cancel_run_or_keep_abandoned_memo() {
    let hits = Arc::new(AtomicUsize::new(0));
    let site = Server::new({
        let hits = hits.clone();
        move |_| {
            if hits.fetch_add(1, Ordering::SeqCst) == 0 {
                std::thread::sleep(Duration::from_millis(150));
            }
            Response::new(200, "")
        }
    });
    let f = fetcher(&site);
    let error = f
        .fetch_status_with_deadline(
            &site.url("/slow"),
            Some(Instant::now() + Duration::from_millis(30)),
        )
        .unwrap_err();
    assert!(error.to_string().contains("abandoned"), "{error}");
    assert!(!f.cancelled());
    assert_eq!(f.fetch_status(&site.url("/slow")).unwrap().status, 200);
    assert!(site.count("/slow") >= 2);
}
#[test]
fn abandoned_get_confirmation_cannot_reuse_or_cache_the_head_error_status() {
    let gets = Arc::new(AtomicUsize::new(0));
    let site = Server::new({
        let gets = gets.clone();
        move |r| {
            if r.method == "HEAD" {
                Response::new(404, "")
            } else {
                if gets.fetch_add(1, Ordering::SeqCst) == 0 {
                    std::thread::sleep(Duration::from_millis(250));
                }
                Response::new(200, "")
            }
        }
    });
    let f = fetcher(&site);
    let error = f
        .fetch_status_with_deadline(
            &site.url("/target"),
            Some(Instant::now() + Duration::from_millis(100)),
        )
        .unwrap_err();
    assert!(error.to_string().starts_with("abandoned:"));
    assert_eq!(gets.load(Ordering::SeqCst), 1);
    assert_eq!(f.fetch_status(&site.url("/target")).unwrap().status, 200);
    assert_eq!(gets.load(Ordering::SeqCst), 2);
}
#[test]
fn browser_private_origins_and_strict_mode_block_before_request() {
    let site = Server::new(|_| Response::html("site"));
    let sentinel = Server::new(|_| Response::html("sentinel"));
    let f = fetcher(&site);
    assert!(
        f.fetch_browser(&sentinel.url("/private"), "GET", &[])
            .is_err()
    );
    let alias = sentinel.url("/alias").replace("127.0.0.1", "localhost");
    assert!(f.fetch_browser(&alias, "GET", &[]).is_err());
    assert_eq!(sentinel.requests.lock().unwrap().len(), 0);
    assert_eq!(
        f.fetch_browser(&site.url("/allowed"), "GET", &[])
            .unwrap()
            .status,
        200
    );
    let strict = f.clone().with_network_mode("strict", vec![]);
    assert!(
        strict
            .fetch_browser(&site.url("/blocked"), "GET", &[])
            .is_err()
    );
    assert_eq!(site.count("/blocked"), 0);
    let allowed = Url::parse(&sentinel.base).unwrap().authority().to_owned();
    assert_eq!(
        f.clone()
            .with_network_mode("strict", vec![allowed])
            .fetch_browser(&sentinel.url("/explicit"), "GET", &[])
            .unwrap()
            .status,
        200
    );
    assert_eq!(
        f.with_network_mode("open", vec![])
            .fetch_browser(&sentinel.url("/open"), "GET", &[])
            .unwrap()
            .status,
        200
    );
}
#[test]
fn browser_post_body_stays_guarded_and_unmodified() {
    let site = Server::new(|r| {
        assert_eq!(r.method, "POST");
        assert_eq!(r.body, b"{\"query\":\"real request\"}");
        assert_eq!(
            r.headers.get("cookie").map(String::as_str),
            Some("session=actual")
        );
        assert!(!r.headers.contains_key("proxy-authorization"));
        Response::new(201, "accepted")
    });
    let result = fetcher(&site)
        .request(
            &site.url("/api"),
            RequestOptions {
                method: "POST".into(),
                headers: vec![
                    ("Cookie".into(), "session=actual".into()),
                    ("Proxy-Authorization".into(), "secret".into()),
                ],
                body: Some(b"{\"query\":\"real request\"}".to_vec()),
                private_origin: Some(Url::parse(&site.base).unwrap()),
                follow_redirects: false,
                retry_rate_limits: false,
                memoize: false,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(result.status, 201);
    assert_eq!(result.bytes, b"accepted");
}
#[test]
fn robots_product_token_longest_path_and_delay_match_reference() {
    let robots = RobotsMatcher::new(
        "User-agent: *\nDisallow: /\nUser-agent: Sonjoo\nDisallow: /private\nAllow: /private/open$\nCrawl-delay: 0.25\nUser-agent: bot\nDisallow: /wrong\n",
        "SonjooBot/3.0 (+https://example.com)",
    );
    assert!(robots.is_allowed("https://example.com/"));
    assert!(!robots.is_allowed("https://example.com/private"));
    assert!(robots.is_allowed("https://example.com/private/open"));
    assert!(!robots.is_allowed("https://example.com/private/open?x=1"));
    assert_eq!(robots.crawl_delay_seconds, Some(0.25));
    assert_eq!(
        robots.explain("https://example.com/private").1.as_deref(),
        Some("/private")
    );
}
#[test]
fn crawl_normalizes_filters_nofollow_and_canonical_discovery() {
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /blocked\n"),
        "/" => Response::html(
            "<link rel='canonical' href='/canonical'><a href='/a?z=2&utm_source=x&a=1'>A</a><a href='/blocked'>No</a><a href='/nofollow' rel='nofollow'>No</a><a href='/excluded/x'>No</a><a href='/file.pdf'>PDF</a>",
        ),
        _ => Response::html("leaf"),
    });
    let outcome = crawl(
        &site,
        CrawlOptions {
            concurrency: 1,
            filter: UrlFilterOptions {
                exclude: vec!["/excluded/**".into()],
                ..Default::default()
            },
            ..crawl_options()
        },
    );
    assert_eq!(outcome.pages.len(), 3);
    assert_eq!(site.count("/a?a=1&z=2"), 1);
    for path in ["/blocked", "/nofollow", "/excluded/x", "/file.pdf"] {
        assert_eq!(site.count(path), 0);
    }
    assert_eq!(outcome.depth_by_url[&site.url("/canonical")], 0);
    assert_eq!(outcome.depth_by_url[&site.url("/a?a=1&z=2")], 1);
    assert_eq!(
        outcome.discovery_sources[&site.url("/nofollow")],
        vec!["link"]
    );
}
#[test]
fn crawl_uses_the_redirect_destination_for_links_and_keeps_it_on_resume() {
    let destination = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /nested/blocked"),
        "/nested/" => Response::html(
            "<link rel='canonical' href='canonical'><a href='child/'>Child</a> \
             <a href='blocked'>Blocked</a><img src='photo.png'>",
        ),
        "/nested/child/" | "/nested/canonical" => Response::html("<title>Leaf</title>"),
        _ => Response::new(404, ""),
    });
    let target = destination
        .url("/nested/")
        .replace("127.0.0.1", "localhost");
    let entry = Server::new({
        let target = target.clone();
        move |r| match r.path.as_str() {
            "/go" => Response::new(302, "").header("Location", &target),
            "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /nested/child"),
            _ => Response::new(404, ""),
        }
    });
    let entry_url = entry.url("/go");
    let fetcher = fetcher(&entry);
    fetcher.pin_entry_redirects(&entry_url).unwrap();
    let run = |options: CrawlOptions| {
        crawler::crawl(
            &entry_url,
            &options,
            fetcher.clone(),
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap()
    };
    let first = run(CrawlOptions {
        max_pages: 1,
        ..crawl_options()
    });
    assert_eq!(first.pages[0].document_url().as_str(), target);
    assert_eq!(first.pages[0].images[0].src, format!("{target}photo.png"));
    let resumed = run(CrawlOptions {
        resume: Some(first.snapshot),
        ..crawl_options()
    });
    assert_eq!(resumed.pages.len(), 3);
    assert_eq!(resumed.depth_by_url[&format!("{target}child/")], 1);
    assert_eq!(resumed.depth_by_url[&format!("{target}canonical")], 0);
    assert_eq!(destination.count("/nested/child/"), 1);
    assert_eq!(destination.count("/nested/child"), 0);
    assert_eq!(destination.count("/nested/canonical"), 1);
    assert_eq!(destination.count("/nested/blocked"), 0);
    assert_eq!(entry.count("/child"), 0);
}

#[test]
fn canonical_checks_use_observed_http_evidence_without_an_html_body() {
    use serde_json::json;
    use sonjoo::{
        config,
        engine::{AuditOptions, audit_configured},
    };

    for (robots_status, expected_status) in [(404, "pass"), (503, "not-measured")] {
        let site = Server::new(move |request| match request.path.as_str() {
            "/" => Response::html(
                "<title>Entry</title><link rel='canonical' href='/target'><a href='/target'>Target</a>",
            ),
            "/target" => Response::html("").header("X-Robots-Tag", "noindex"),
            "/robots.txt" => Response::new(robots_status, ""),
            _ => Response::new(404, ""),
        });
        let entry = site.url("/");
        let target = site.url("/target");
        let config = config::merge_configs(
            &config::default_config(),
            &json!({
                "rules": {"enable": ["crawl-canonical-to-disallowed", "crawl-canonical-to-noindex"]},
                "crawler": {"delay_ms": 0, "per_host_delay_ms": 0},
            }),
        );
        let report = audit_configured(
            &AuditOptions {
                url: entry.clone(),
                crawl: true,
                max_pages: 2,
                discover_sitemaps: Some(false),
                measure_cwv: false,
                save: false,
                ..Default::default()
            },
            &config,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap();
        let categories = report["categoryResults"].as_array().unwrap();
        let finding = |id: &str| {
            categories
                .iter()
                .flat_map(|category| category["results"].as_array().unwrap())
                .find(|row| row["ruleId"] == id && row["details"]["pageUrl"] == entry)
                .unwrap()
        };
        let robots = finding("crawl-canonical-to-disallowed");
        assert_eq!(
            robots["status"], expected_status,
            "robots.txt HTTP {robots_status}"
        );
        assert_eq!(robots["details"]["canonical"], target);
        if robots_status == 503 {
            assert_eq!(robots["reason"], "could-not-verify");
        }
        let noindex = finding("crawl-canonical-to-noindex");
        assert_eq!(noindex["status"], "fail");
        assert_eq!(noindex["details"]["canonical"], target);
        assert_eq!(site.count("/target"), 1);
    }
}

#[test]
fn noindex_scope_resets_between_http_header_fields_and_survives_replay() {
    use serde_json::json;
    use sonjoo::{config, crawl_store, engine};

    let site = Server::new(|request| {
        let html = concat!(
            "<title>Localized article</title><link rel='alternate' hreflang='en' href='/'>",
            "<main><p>The community library publishes its opening hours, contact information, ",
            "membership details, and a guide to borrowing books in several languages for readers.</p></main>"
        );
        match request.path.as_str() {
            "/" => Response::html(html)
                .header("X-Robots-Tag", "otherbot: nofollow")
                .header("X-Robots-Tag", "noindex"),
            "/scoped" => Response::html(html).header("X-Robots-Tag", "otherbot: nofollow, noindex"),
            "/global" => Response::html(html).header("X-Robots-Tag", "nofollow, noindex"),
            "/google" => Response::html(html)
                .header("X-Robots-Tag", "otherbot: nofollow")
                .header("X-Robots-Tag", "Googlebot: noindex"),
            _ => Response::new(404, ""),
        }
    });
    let config = config::merge_configs(
        &config::default_config(),
        &json!({
            "rules": {"enable": ["core-title-present", "i18n-hreflang-to-noindex"]},
            "crawler": {"delay_ms": 0, "per_host_delay_ms": 0},
        }),
    );
    let check = |report: &serde_json::Value, source: Option<&str>, label: &str| {
        let finding = report["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|category| category["results"].as_array().unwrap())
            .find(|row| row["ruleId"] == "i18n-hreflang-to-noindex")
            .unwrap();
        assert_eq!(
            finding["status"],
            if source.is_some() { "fail" } else { "pass" },
            "{label}"
        );
        assert_eq!(
            finding["details"]["noindexSource"],
            json!(source),
            "{label}"
        );
        assert_eq!(report["run"]["scoringVersion"], 11);
        assert_eq!(report["scoreReliability"]["state"], "incomplete");
        if source.is_some() {
            assert_eq!(
                report["scoreReliability"]["notApplicablePages"], 0,
                "{label}"
            );
            assert_eq!(report["scoreReliability"]["blockedBy"]["noindex"], 1);
            assert_eq!(report["overallScore"], 0, "{label}");
            assert_eq!(report["scoreCap"]["caps"][0]["ceiling"], 49);
        } else {
            assert_eq!(report["overallScore"], 100, "{label}");
            assert_eq!(report["scoreReliability"]["blockedBy"]["noindex"], 0);
        }
    };

    for (route, source) in [
        ("/", Some("X-Robots-Tag: noindex")),
        ("/scoped", None),
        ("/global", Some("X-Robots-Tag: nofollow, noindex")),
        ("/google", Some("X-Robots-Tag: Googlebot: noindex")),
    ] {
        let options = engine::AuditOptions {
            url: site.url(route),
            measure_cwv: false,
            save: false,
            ..Default::default()
        };
        let report = engine::audit_configured(&options, &config, Arc::default(), |_| {}).unwrap();
        check(&report, source, route);
    }

    let options = engine::AuditOptions {
        url: site.url("/"),
        crawl: true,
        max_pages: 1,
        discover_sitemaps: Some(false),
        measure_cwv: false,
        save: false,
        ..Default::default()
    };
    let collected =
        engine::collect_pages_configured(&options, &config, Arc::default(), |_| {}).unwrap();
    let snapshot = serde_json::to_vec(collected.crawl_snapshot.as_ref().unwrap()).unwrap();
    let (_, replayed) =
        crawl_store::load_value(&serde_json::from_slice(&snapshot).unwrap()).unwrap();
    let report =
        engine::analyze_contexts_configured(&options, &config, replayed, Arc::default(), |_| {})
            .unwrap();
    check(&report, Some("X-Robots-Tag: noindex"), "snapshot replay");
}

#[test]
fn audit_reports_live_crawl_counts_and_retry_events_separately() {
    use sonjoo::engine::{self, AuditOptions};

    let child_attempts = AtomicUsize::new(0);
    let site = Server::new(move |request| match request.path.as_str() {
        "/" => Response::html("<a href='/child'>Child</a>"),
        "/child" if child_attempts.fetch_add(1, Ordering::SeqCst) == 0 => {
            Response::new(429, "").header("Retry-After", "0")
        }
        "/child" => Response::html("<title>Child</title>"),
        _ => Response::new(404, ""),
    });
    let mut updates = Vec::new();
    engine::audit(
        &AuditOptions {
            url: site.url("/"),
            crawl: true,
            max_pages: 2,
            discover_sitemaps: Some(false),
            measure_cwv: false,
            categories: vec!["core".into()],
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false)),
        |update| updates.push(update),
    )
    .unwrap();
    let retry = updates
        .iter()
        .find(|update| update["crawlEvent"]["event"] == "waiting")
        .unwrap();
    assert!(updates.iter().any(|update| {
        let pacing = &update["diagnostics"]["pacing"];
        pacing["state"] == "slowed"
            && pacing["reason"] == "rate-limit"
            && pacing["hostConcurrency"] == 1
    }));
    assert_eq!(retry["crawlEvent"]["status"], 429);
    assert!(retry.get("status").is_none());
    assert!(updates.iter().any(|update| update["crawl"]["crawled"] == 2));
    let auditing = updates
        .iter()
        .find(|update| update["phase"] == "auditing")
        .unwrap();
    assert_eq!(auditing["pages"]["completed"], 0);
    assert_eq!(auditing["pages"]["total"], 2);
}

#[test]
fn list_audits_measure_only_successful_html_and_keep_excluded_urls_in_the_inventory() {
    use sonjoo::engine::{self, AuditOptions};

    let site = Server::new(|request| match request.path.as_str() {
        "/guide" => {
            Response::html("<title>Guide</title><h1>Guide</h1><a href='/missing'>Missing</a>")
        }
        "/file" => Response::new(200, "<a href='/guide'>File link</a>")
            .header("Content-Type", "text/plain"),
        "/redirect" => Response::new(302, "Follow").header("Location", "/file"),
        _ => Response::new(404, "<title>Missing</title><a href='/guide'>Error link</a>")
            .header("Content-Type", "text/html"),
    });
    let audit = |seeds: Vec<String>| {
        engine::audit(
            &AuditOptions {
                url: seeds[0].clone(),
                crawl: true,
                max_pages: seeds.len(),
                seed_urls: seeds,
                measure_cwv: false,
                categories: vec!["core".into()],
                ..Default::default()
            },
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
    };
    let report = audit(vec![
        site.url("/missing"),
        site.url("/guide"),
        site.url("/redirect"),
    ])
    .unwrap();
    assert_eq!(report["crawledPages"], 1);
    assert_eq!(report["coverage"]["attempted"], 3);
    assert_eq!(report["coverage"]["measured"], 1);
    assert_eq!(report["coverage"]["failed"], 2);
    assert_eq!(report["completionState"], "completed-with-gaps");

    let inventory = &report["extras"]["crawlIndex"];
    let row = |path: &str| {
        inventory["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["url"] == site.url(path))
            .unwrap()
    };
    assert_eq!(row("/missing")["indexability"], "http-status");
    assert_eq!(row("/missing")["status"], 404);
    assert_eq!(row("/missing")["error"], "The page returned HTTP 404.");
    assert_eq!(row("/redirect")["indexability"], "redirect");
    assert_eq!(row("/redirect")["status"], 302);
    assert_eq!(row("/redirect")["finalUrl"], site.url("/file"));
    assert_eq!(row("/redirect")["finalStatus"], 200);
    assert!(
        row("/redirect")["error"]
            .as_str()
            .unwrap()
            .contains("text/plain")
    );
    assert_eq!(inventory["links"].as_array().unwrap().len(), 1);
    assert_eq!(inventory["links"][0]["sourceUrl"], site.url("/guide"));
    assert_eq!(inventory["links"][0]["targetUrl"], site.url("/missing"));
    assert!(
        !report["categoryResults"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|rule| rule["details"]["pageUrl"] == site.url("/missing"))
    );

    let error = audit(vec![site.url("/missing"), site.url("/file")]).unwrap_err();
    let error = sonjoo::errors::classify_message(&error.to_string());
    assert_eq!(error["code"], "no-eligible-pages");
    assert!(
        error["hint"]
            .as_str()
            .unwrap()
            .contains("reachable HTML page")
    );
}

#[test]
fn crawler_retries_pages_then_abandons_only_persistently_failing_host() {
    let hit = Arc::new(AtomicUsize::new(0));
    let retry = Server::new({
        let hit = hit.clone();
        move |_| {
            if hit.fetch_add(1, Ordering::SeqCst) < 2 {
                Response::new(429, "").header("Retry-After", "0")
            } else {
                Response::html("Recovered")
            }
        }
    });
    let recovered = crawl(
        &retry,
        CrawlOptions {
            respect_robots: false,
            concurrency: 1,
            ..crawl_options()
        },
    );
    assert_eq!(recovered.pages.len(), 1);
    assert_eq!(retry.count("/"), 3);
    let failure = Server::new(|r| {
        if r.path == "/" {
            Response::html(
                (0..30)
                    .map(|n| format!("<a href='/bad{n}'>Bad</a>"))
                    .collect::<String>(),
            )
        } else {
            Response::new(500, "")
        }
    });
    let abandoned = crawl(
        &failure,
        CrawlOptions {
            max_pages: 31,
            concurrency: 1,
            respect_robots: false,
            ..crawl_options()
        },
    );
    assert_eq!(abandoned.records.len(), 11);
    assert_eq!(abandoned.pages.len(), 11);
    assert_eq!(
        abandoned.report["abandonedHosts"].as_array().unwrap().len(),
        1
    );
    assert_eq!(abandoned.report["notFetched"].as_array().unwrap().len(), 20);
}
#[test]
fn deadline_coverage_and_resume_frontier_keep_the_page_budget() {
    let site = Server::new(|r| {
        if r.path == "/" {
            Response::html(
                (0..10)
                    .map(|n| format!("<a href='/p{n}'>Page</a>"))
                    .collect::<String>(),
            )
        } else {
            std::thread::sleep(Duration::from_millis(40));
            Response::html("Leaf")
        }
    });
    let options = CrawlOptions {
        max_pages: 10,
        concurrency: 1,
        respect_robots: false,
        deadline: Some(Instant::now() + Duration::from_millis(100)),
        ..crawl_options()
    };
    let first = crawl(&site, options.clone());
    assert!(!first.pages.is_empty() && first.pages.len() < 10);
    assert_eq!(first.report["stoppedByDeadline"], true);
    assert_eq!(first.diagnostics["stopReason"], "deadline");
    assert_eq!(first.diagnostics["maxPages"], 10);
    assert_eq!(
        first.report["notFetched"].as_array().unwrap().len(),
        10 - first.records.len()
    );
    let resumed = crawl(
        &site,
        CrawlOptions {
            deadline: None,
            resume: Some(first.snapshot),
            ..options
        },
    );
    assert_eq!(resumed.pages.len(), 10);
    assert_eq!(site.count("/"), 1);
}

#[test]
fn renderer_panic_stops_a_stalled_sibling_before_joining_workers() {
    let (started, waiting) = std::sync::mpsc::channel();
    let waiting = Mutex::new(waiting);
    let (release, stalled) = std::sync::mpsc::channel();
    let stalled = Mutex::new(stalled);
    let site = Server::new(move |request| match request.path.as_str() {
        "/" => Response::html("<a href='/panic'>panic</a><a href='/stall'>stall</a>"),
        "/stall" => {
            started.send(()).unwrap();
            stalled
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .unwrap();
            Response::html("too late")
        }
        _ => Response::html("ready"),
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let render = |url: &str, _: &Fetcher| {
        if url == site.url("/panic") {
            waiting
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))?;
            panic!("injected renderer panic");
        }
        anyhow::bail!("use static links")
    };
    let result = crawler::crawl_with_renderer(
        &site.url("/"),
        &CrawlOptions {
            timeout_ms: 10_000,
            respect_robots: false,
            ..crawl_options()
        },
        fetcher(&site),
        cancel.clone(),
        Some(&render),
        |_| {},
    );
    release.send(()).unwrap();
    assert!(matches!(result, Err(error) if error.to_string().contains("worker panicked")));
    assert!(!cancel.load(Ordering::Relaxed));
}

#[test]
fn crawl_cancellation_stops_in_flight_io_without_cancelling_the_callers_fetcher() {
    let cancel = Arc::new(AtomicBool::new(false));
    let (release, wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(wait);
    let site = Server::new({
        let cancel = cancel.clone();
        move |_| {
            cancel.store(true, Ordering::Relaxed);
            // The crawl must finish before the server delivers any response.
            wait.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .unwrap();
            Response::html("too late")
        }
    });
    let transport = fetcher(&site);
    let result = crawler::crawl(
        &site.url("/"),
        &CrawlOptions {
            timeout_ms: 10_000,
            respect_robots: false,
            ..crawl_options()
        },
        transport.clone(),
        cancel,
        |_| {},
    );
    release.send(()).unwrap();
    assert!(matches!(result, Err(error) if error.to_string().contains("aborted:")));
    assert!(!transport.cancelled());
}

#[test]
fn crawl_deadline_leaves_an_in_flight_html_page_uncollected_and_resumable() {
    let leaf_requests = AtomicUsize::new(0);
    let site = Server::new(move |request| {
        if request.path == "/" {
            return Response::html("<a href='/slow'>Leaf</a>");
        }
        if leaf_requests.fetch_add(1, Ordering::Relaxed) == 0 {
            std::thread::sleep(Duration::from_secs(2));
        }
        Response::html("Leaf")
    });
    let options = CrawlOptions {
        max_pages: 2,
        concurrency: 1,
        timeout_ms: 5000,
        respect_robots: false,
        deadline: Some(Instant::now() + Duration::from_secs(1)),
        ..crawl_options()
    };
    let first = crawl(&site, options.clone());
    let slow = site.url("/slow");
    let pending = serde_json::json!([slow]);
    assert_eq!(site.count("/slow"), 1, "the HTML request was in flight");
    assert_eq!(first.pages.len(), 1);
    assert_eq!(first.records.len(), 1);
    assert!(first.errors.is_empty());
    assert_eq!(first.report["stoppedByDeadline"], true);
    assert_eq!(first.report["notFetched"], pending);
    assert_eq!(first.snapshot["_frontier"], pending);

    let resumed = crawl(
        &site,
        CrawlOptions {
            deadline: None,
            resume: Some(first.snapshot),
            ..options
        },
    );
    assert_eq!(resumed.pages.len(), 2);
    assert!(resumed.errors.is_empty());
    assert_eq!(site.count("/"), 1, "the collected entry is reused");
    assert_eq!(
        site.count("/slow"),
        2,
        "the abandoned page is fetched again"
    );
}

#[test]
fn crawl_delay_is_not_bypassed_by_parallel_workers() {
    let site = Server::new(|r| {
        if r.path == "/robots.txt" {
            Response::new(200, "User-agent: *\nCrawl-delay: 0.2\n")
        } else {
            Response::html(if r.path == "/" {
                "<a href='/a'>A</a><a href='/b'>B</a><a href='/c'>C</a>"
            } else {
                "Leaf"
            })
        }
    });
    let started = Instant::now();
    let outcome = crawl(
        &site,
        CrawlOptions {
            max_pages: 4,
            concurrency: 3,
            ..crawl_options()
        },
    );
    assert!(started.elapsed() >= Duration::from_millis(600));
    let requests = site.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|(r, _)| r.path != "/robots.txt")
            .count(),
        4
    );
    assert_eq!(outcome.report["crawlDelay"]["delayMs"], 200);
    assert_eq!(outcome.report["crawlDelay"]["projectedMs"], 600);
}
#[test]
fn sitemap_indexes_gzip_duplicates_and_unread_children_are_accounted() {
    let site = Server::new(|r| {
        let base = format!("http://{}", r.headers["host"]);
        if r.path == "/sitemap.xml" {
            Response::new(
                200,
                format!(
                    "<sitemapindex>{}</sitemapindex>",
                    (0..12)
                        .map(|n| format!("<sitemap><loc>{base}/c{n}.xml.gz</loc></sitemap>"))
                        .collect::<String>()
                ),
            )
        } else {
            let mut gzip =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            write!(gzip,"<urlset><url><loc>{base}/shared</loc><lastmod>2026-11-23</lastmod><priority>0.5</priority></url><url><loc>{base}/shared</loc></url></urlset>").unwrap();
            Response::new(200, gzip.finish().unwrap()).header("Content-Type", "application/gzip")
        }
    });
    let result = sitemap::fetch_sitemap(&fetcher(&site), &site.url("/"), None).unwrap();
    assert_eq!(result.urls.len(), 20);
    assert_eq!(result.skipped_sitemaps, 2);
    assert_eq!(result.documents.len(), 11);
    assert_eq!(
        result.url_sources.as_ref().unwrap()[&site.url("/shared")]
            .as_array()
            .unwrap()
            .len(),
        10
    );
    assert_eq!(
        result
            .gaps
            .iter()
            .filter(|g| g["kind"] == "unread")
            .map(|gap| gap["count"].as_u64().unwrap_or(1))
            .sum::<u64>(),
        2
    );
    assert!(!result.complete);
}
#[test]
fn sitemap_validation_keeps_verified_children_and_does_not_expand_the_default_crawl() {
    for discover_sitemaps in [false, true] {
        let site = Server::new(|r| {
            let origin = format!("http://{}", r.headers["host"]);
            let ns = "http://www.sitemaps.org/schemas/sitemap/0.9";
            match r.path.as_str() {
                "/" | "/listed" => {
                    Response::html("<title>Healthy fixture</title><p>Useful information</p>")
                }
                "/robots.txt" => Response::new(
                    200,
                    format!(
                        "User-agent: *\nDisallow: /denied.xml\nSitemap: /index.xml # relative\nSitemap: {origin}/index.xml\n"
                    ),
                ),
                "/index.xml" => Response::new(301, "").header("Location", "/first-hop.xml"),
                "/first-hop.xml" => {
                    Response::new(302, "").header("Location", "/index-terminal.xml")
                }
                "/index-terminal.xml" => Response::new(
                    200,
                    format!(
                        "<sitemapindex xmlns='{ns}'>{}</sitemapindex>",
                        [
                            "/index.xml",
                            "/loop.xml",
                            "/via-redirect.xml",
                            "/healthy.xml",
                            "/bad.xml",
                            "/denied.xml",
                            "/offline.xml",
                            "/partial.xml"
                        ]
                        .iter()
                        .map(|path| format!("<sitemap><loc>{origin}{path}</loc></sitemap>"))
                        .collect::<String>()
                    ),
                ),
                "/loop.xml" => Response::new(301, "").header("Location", "/first-hop.xml"),
                "/via-redirect.xml" => Response::new(302, "").header("Location", "/healthy.xml"),
                "/healthy.xml" => Response::new(
                    200,
                    format!(
                        "<urlset xmlns='{ns}'><url><loc>{origin}/listed</loc><lastmod>2025-01-02T03:04+00:00</lastmod></url></urlset>"
                    ),
                ),
                "/bad.xml" => Response::new(
                    200,
                    format!("<urlset xmlns='{ns}'><url><loc>{origin}/bogus</loc></url>"),
                ),
                "/offline.xml" => Response::new(503, ""),
                "/partial.xml" => Response::new(
                    206,
                    format!(
                        "<urlset xmlns='{ns}'><url><loc>{origin}/partial-url</loc></url></urlset>"
                    ),
                )
                .header("Content-Range", "bytes 0-127/256"),
                _ => Response::new(404, ""),
            }
        });
        let result = crawl(
            &site,
            CrawlOptions {
                collect_sitemap: true,
                discover_sitemaps,
                ..crawl_options()
            },
        );
        let sitemap = result.sitemap;
        assert_eq!(sitemap.urls, [site.url("/listed")]);
        assert!(!sitemap.complete);
        assert!(
            sitemap
                .issues
                .iter()
                .any(|issue| issue["kind"] == "invalid-declaration"
                    && issue["recoveredUrl"] == site.url("/index.xml"))
        );
        for (kind, path) in [
            ("circular-index", "/index.xml"),
            ("invalid", "/bad.xml"),
            ("policy-blocked", "/denied.xml"),
            ("fetch-failed", "/offline.xml"),
            ("partial-response", "/partial.xml"),
        ] {
            assert!(
                sitemap
                    .gaps
                    .iter()
                    .any(|gap| gap["kind"] == kind && gap["url"] == site.url(path)),
                "{kind} {path}: {:?}",
                sitemap.gaps
            );
        }
        assert!(
            sitemap
                .gaps
                .iter()
                .any(|gap| gap["kind"] == "circular-index"
                    && gap["url"] == site.url("/loop.xml")
                    && gap["redirectTarget"] == site.url("/index-terminal.xml"))
        );
        assert_eq!(site.count("/index.xml"), 1);
        assert_eq!(site.count("/first-hop.xml"), 1);
        assert_eq!(site.count("/index-terminal.xml"), 1);
        assert_eq!(site.count("/loop.xml"), 1);
        assert_eq!(site.count("/healthy.xml"), 1);
        assert_eq!(site.count("/via-redirect.xml"), 1);
        assert_eq!(site.count("/sitemap.xml"), 0);
        assert_eq!(site.count("/denied.xml"), 0);
        assert_eq!(site.count("/bogus"), 0);
        assert_eq!(site.count("/partial.xml"), 1);
        assert_eq!(site.count("/partial-url"), 0);
        assert_eq!(site.count("/listed"), usize::from(discover_sitemaps));
    }
}

#[test]
fn fallback_sitemap_does_not_validate_a_missing_relative_declaration() {
    let site = Server::new(|r| match r.path.as_str() {
        "/sitemap.xml" => Response::new(
            200,
            format!(
                "<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'><url><loc>http://{}/</loc></url></urlset>",
                r.headers["host"]
            ),
        ),
        _ => Response::new(404, ""),
    });
    let result = sitemap::fetch_sitemap(
        &fetcher(&site),
        &site.url("/"),
        Some("Sitemap: /missing.xml"),
    )
    .unwrap();
    assert_eq!(result.urls, [site.url("/")]);
    assert!(!result.complete);
    assert_eq!(site.count("/missing.xml"), 1);
    assert_eq!(site.count("/sitemap.xml"), 1);
    assert_eq!(result.issues[0]["kind"], "invalid-declaration");
    assert_eq!(result.gaps[0]["status"], 404);
}

#[test]
fn unresolvable_sitemap_declaration_keeps_conventional_inventory_incomplete() {
    let site = Server::new(|r| match r.path.as_str() {
        "/sitemap.xml" => Response::new(
            200,
            format!(
                "<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'><url><loc>http://{}/</loc></url></urlset>",
                r.headers["host"]
            ),
        ),
        _ => Response::new(404, ""),
    });
    let result = sitemap::fetch_sitemap(
        &fetcher(&site),
        &site.url("/"),
        Some("Sitemap: //other.example/map.xml"),
    )
    .unwrap();
    assert_eq!(result.urls, [site.url("/")]);
    assert!(!result.complete);
    assert_eq!(result.issues[0]["kind"], "invalid-declaration");
    assert_eq!(result.gaps[0]["kind"], "unresolved-declaration");
    assert_eq!(site.count("/sitemap.xml"), 1);
    assert_eq!(site.requests.lock().unwrap().len(), 1);
}

#[test]
fn sitemap_declarations_replace_default_and_report_fetch_failures() {
    let site = Server::new(|_| Response::new(503, "").header("Retry-After", "0"));
    let declarations = format!("Sitemap: {}\n", site.url("/declared.xml"));
    let result =
        sitemap::fetch_sitemap(&fetcher(&site), &site.url("/"), Some(&declarations)).unwrap();
    assert_eq!(site.count("/declared.xml"), 1);
    assert_eq!(site.count("/sitemap.xml"), 0);
    assert_eq!(
        result.gaps,
        vec![
            serde_json::json!({"kind":"fetch-failed","url":site.url("/declared.xml"),"status":503})
        ]
    );
    assert!(!result.complete);
}
#[derive(Default)]
struct MemoryCache(Mutex<HashMap<String, u16>>);
impl StatusCache for MemoryCache {
    fn get(&self, url: &str) -> Option<u16> {
        self.0.lock().unwrap().get(url).copied()
    }
    fn set(&self, url: &str, status: u16) {
        self.0.lock().unwrap().insert(url.into(), status);
    }
}
#[test]
fn persisted_external_statuses_refresh_but_outages_are_run_only() {
    let site = Server::new(|r| match r.path.as_str() {
        "/gone" => Response::new(404, ""),
        "/busy" => Response::new(503, "").header("Retry-After", "0"),
        _ => Response::new(200, ""),
    });
    let cache = Arc::new(MemoryCache::default());
    let make = || {
        Fetcher::offline(&Url::parse("https://audited.example/").unwrap(), 1000)
            .with_network_mode("open", vec![])
            .with_status_cache(cache.clone())
            .with_options(TransportOptions {
                backoff_base_ms: 1,
                max_retry_after_ms: 1,
                ..Default::default()
            })
    };
    let f = make();
    assert_eq!(f.fetch_status(&site.url("/good")).unwrap().status, 200);
    assert_eq!(f.fetch_status(&site.url("/gone")).unwrap().status, 404);
    assert_eq!(f.fetch_status(&site.url("/busy")).unwrap().status, 503);
    assert!(!cache.0.lock().unwrap().contains_key(&site.url("/busy")));
    let before = site.requests.lock().unwrap().len();
    let next = make();
    assert_eq!(next.fetch_status(&site.url("/good")).unwrap().status, 200);
    assert_eq!(next.fetch_status(&site.url("/gone")).unwrap().status, 404);
    assert_eq!(site.requests.lock().unwrap().len(), before);
    let refresh = next.with_options(TransportOptions {
        refresh: true,
        ..Default::default()
    });
    assert_eq!(
        refresh.fetch_status(&site.url("/gone")).unwrap().status,
        404
    );
    assert_eq!(site.count("/gone"), 4);
}
#[test]
fn status_head_fallback_retries_and_verdict_match_executed_reference() {
    for case in network_oracle()["status"].as_array().unwrap() {
        let route = case["route"].clone();
        let site = Server::new(move |request| oracle_response(&route, request));
        let result = fetcher(&site).fetch_status(&site.url("/target")).unwrap();
        let mut actual = serde_json::json!({"status":result.status,"verdict":sonjoo::external::verdict(result.status,None)});
        if matches!(result.status, 429 | 503) {
            actual["rateLimited"] = serde_json::json!(true);
        }
        assert_eq!(actual, case["expected"], "{}", case["name"]);
        assert_eq!(
            request_sequence(&site),
            case["requests"],
            "{}",
            case["name"]
        );
    }
}
#[test]
fn forbidden_fetch_ports_match_executed_reference_before_dns_policy() {
    for case in network_oracle()["forbiddenPorts"].as_array().unwrap() {
        let url = format!("http://127.0.0.1:{}/", case["port"]);
        let f = Fetcher::offline(&Url::parse(&url).unwrap(), 1000)
            .with_network_mode(case["mode"].as_str().unwrap(), vec![]);
        let error = f.fetch_status(&url).unwrap_err().to_string();
        assert!(error.contains("bad port"), "{error}");
        assert_eq!(f.request_count(), 0);
        assert_eq!(
            serde_json::json!({"status":0,"verdict":"unknown","failure":"network"}),
            case["expected"]
        );
    }
    let site = Server::new(|_| Response::new(302, "").header("Location", "http://127.0.0.1:25/"));
    assert!(
        fetcher(&site)
            .fetch_status(&site.url("/redirect"))
            .unwrap_err()
            .to_string()
            .contains("bad port")
    );
    assert_eq!(site.count("/redirect"), 2);
}
#[test]
fn connection_refusal_keeps_reference_external_link_failure_classification() {
    use sonjoo::{context::Context, external};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target = format!("http://{}/", listener.local_addr().unwrap());
    drop(listener);
    let mut context = Context::from_html(
        "https://audited.example/",
        &format!("<a href='{target}'>Reference</a>"),
    );
    context.fetcher = context.fetcher.clone().with_network_mode("open", vec![]);
    let results = external::prepare(
        &[context],
        &serde_json::json!({}),
        false,
        Arc::new(AtomicBool::new(false)),
        None,
        |_| {},
    )
    .unwrap();
    let actual = &results["results"][&target];
    assert_eq!(
        serde_json::json!({"status":actual["status"],"verdict":actual["verdict"],"failure":actual["failure"]}),
        network_oracle()["failures"][0]["expected"]
    );
}
#[test]
fn crawl_robots_filters_depth_http_errors_and_rate_limits_match_executed_reference() {
    for case in network_oracle()["crawl"].as_array().unwrap() {
        let routes = case["routes"].clone();
        let site = Server::new(move |r| {
            oracle_response(routes.get(&r.path).unwrap_or(&serde_json::Value::Null), r)
        });
        let options = CrawlOptions {
            max_pages: 10,
            concurrency: 1,
            filter: serde_json::from_value(
                case["options"]
                    .get("urlFilter")
                    .cloned()
                    .unwrap_or(serde_json::json!({})),
            )
            .unwrap(),
            ..crawl_options()
        };
        let outcome = crawl(&site, options);
        let pages=outcome.records.iter().map(|p|serde_json::json!({"url":p["url"],"statusCode":p["statusCode"],"depth":p["depth"],"rateLimited":p["rateLimited"].as_bool().unwrap_or(false),"error":p.get("error").is_some()})).collect::<Vec<_>>();
        let actual = normalize_oracle(
            &serde_json::json!({"pages":pages,"report":outcome.report,"requests":request_sequence(&site)}),
            &site,
        );
        assert_eq!(actual, case["expected"], "{}", case["name"]);
    }
}
#[test]
fn crawl_snapshot_removes_cookie_secrets_and_resume_keeps_attribute_evidence() {
    let site = Server::new(|_| {
        Response::html("<title>Local</title>").header(
            "Set-Cookie",
            "session=do-not-persist-this; Path=/; Secure; HttpOnly; SameSite=Lax",
        )
    });
    let options = CrawlOptions {
        max_pages: 1,
        respect_robots: false,
        ..crawl_options()
    };
    let first = crawl(&site, options.clone());
    let expected = first.pages[0].cookies.clone();
    assert!(!first.snapshot.to_string().contains("do-not-persist-this"));
    assert!(
        first.snapshot["pages"][0]["headers"]
            .get("set-cookie")
            .is_none()
    );
    assert_eq!(
        first.snapshot["pages"][0]["cookies"],
        serde_json::json!(expected)
    );
    let resumed = crawl(
        &site,
        CrawlOptions {
            resume: Some(first.snapshot),
            ..options
        },
    );
    assert_eq!(resumed.pages[0].cookies, expected);
    assert_eq!(site.count("/"), 1);
}
#[test]
fn identity_body_keeps_exact_limits_and_prefix_across_chunks() {
    let payload = "0123456789".repeat(4096);
    let body = payload.clone();
    let site = Server::new(move |_| {
        Response::new(200, body.clone()).header("Content-Encoding", "Identity")
    });
    let f = fetcher(&site);
    let read = |limit, prefix| {
        f.request(
            &site.url("/body"),
            RequestOptions {
                max_bytes: limit,
                prefix_bytes: prefix,
                memoize: false,
                ..Default::default()
            },
        )
    };
    let full = read(payload.len(), None).unwrap();
    assert_eq!(full.bytes, payload.as_bytes());
    assert_eq!(full.html, payload);
    let prefix = read(payload.len(), Some(16_385)).unwrap();
    assert_eq!(prefix.html, payload[..16_385]);
    assert_eq!(prefix.content_length(), Some(payload.len() as u64));
    let error = read(payload.len() - 1, None).unwrap_err();
    assert!(error.to_string().contains("40959 byte safety limit"));
}

#[test]
fn compressed_prefix_reads_decoded_bytes_and_range_total_evidence() {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(b"Readable decoded prefix followed by the rest")
        .unwrap();
    let gzip = encoder.finish().unwrap();
    let site = Server::new(move |_| {
        Response::new(206, gzip.clone())
            .header("Content-Encoding", "gzip")
            .header("Content-Range", "bytes 0-6/9876")
    });
    let result = fetcher(&site)
        .request(
            &site.url("/asset"),
            RequestOptions {
                prefix_bytes: Some(8),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(result.bytes, b"Readable");
    assert_eq!(result.content_length(), Some(9876));
    assert_eq!(result.header("content-encoding"), Some("gzip"));
}
fn stalled_connection(body_started: bool, cancel_request: bool) {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/stall", listener.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut bytes = vec![];
        let mut buffer = [0; 1024];
        while !bytes.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buffer).unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&buffer[..n]);
        }
        if body_started {
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\none byte").unwrap();
        }
        tx.send(()).unwrap();
        assert_eq!(stream.read(&mut buffer).unwrap(), 0);
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&Url::parse(&url).unwrap(), 300000).with_cancel(cancel.clone());
    // A canceled request must release its socket even if the driver stays alive.
    let retained = f.clone();
    let worker = std::thread::spawn(move || {
        f.request(
            &url,
            RequestOptions {
                timeout_ms: Some(if cancel_request { 300000 } else { 100 }),
                retry_rate_limits: false,
                memoize: false,
                ..Default::default()
            },
        )
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let start = Instant::now();
    if cancel_request {
        cancel.store(true, Ordering::Relaxed);
    }
    let error = worker.join().unwrap().unwrap_err().to_string();
    assert!(
        error.contains(if cancel_request { "aborted" } else { "timeout" }),
        "{error}"
    );
    assert!(start.elapsed() < Duration::from_millis(500));
    server.join().unwrap();
    drop(retained);
}
#[test]
fn active_header_and_body_cancellation_closes_socket_without_waiting_for_timeout() {
    stalled_connection(false, true);
    stalled_connection(true, true);
}
#[test]
fn header_and_body_deadlines_close_stalled_connections() {
    stalled_connection(false, false);
    stalled_connection(true, false);
}
#[test]
fn sitemap_uses_fifty_megabyte_document_limit_instead_of_page_limit() {
    let xml = format!(
        "<urlset><url><loc>https://example.com/page</loc></url><!--{}--></urlset>",
        "x".repeat(11 * 1024 * 1024)
    );
    let site = Server::new(move |_| {
        Response::new(200, xml.clone()).header("Content-Type", "application/xml")
    });
    let result = sitemap::fetch_sitemap(&fetcher(&site), &site.url("/"), None).unwrap();
    assert!(result.complete);
    assert_eq!(result.urls, vec!["https://example.com/page"]);
    assert!(result.documents[0]["bytes"].as_u64().unwrap() > 10 * 1024 * 1024);
}
#[test]
fn repeated_sitemap_reads_preserve_the_decoded_size_limit_evidence() {
    let sitemap_body = include_bytes!("fixtures/rule_validation/sites/sitemap-over-limit.xml.gz");
    let site = Server::new(|_| {
        Response::new(200, sitemap_body.to_vec())
            .header("Content-Type", "application/xml")
            .header("Content-Encoding", "gzip")
    });
    let client = fetcher(&site);
    let expected = serde_json::json!({
        "kind": "too-large",
        "url": site.url("/sitemap.xml"),
        "bytesAtLeast": sitemap::MAX_SITEMAP_BYTES + 1,
    });
    for read in 1..=2 {
        let result = sitemap::fetch_sitemap(&client, &site.url("/"), None).unwrap();
        assert!(!result.complete);
        assert_eq!(result.gaps, vec![expected.clone()], "read {read}");
    }
    assert_eq!(site.count("/sitemap.xml"), 1);
}
#[test]
fn sitemap_url_limit_preserves_duplicates_and_reports_unread_roots() {
    let xml = format!(
        "<urlset>{}</urlset>",
        "<url><loc>https://example.com/repeated</loc></url>".repeat(50001)
    );
    let site = Server::new(move |_| Response::new(200, xml.clone()));
    let declarations = format!(
        "Sitemap: {}\nSitemap: {}\n",
        site.url("/first.xml"),
        site.url("/unread.xml")
    );
    let result =
        sitemap::fetch_sitemap(&fetcher(&site), &site.url("/"), Some(&declarations)).unwrap();
    assert_eq!(result.urls.len(), 50000);
    assert_eq!(result.entries.len(), 50000);
    assert_eq!(result.documents[0]["urlCount"], 50001);
    assert_eq!(result.url_sources.as_ref().unwrap().len(), 1);
    assert_eq!(
        result
            .gaps
            .iter()
            .filter(|g| g["kind"] == "truncated")
            .count(),
        1
    );
    assert!(
        result
            .gaps
            .iter()
            .any(|g| g["kind"] == "unread" && g["url"] == site.url("/unread.xml"))
    );
    assert_eq!(site.count("/unread.xml"), 0);
    assert!(!result.complete);
}
#[test]
fn url_filters_robots_sitemap_metadata_and_retry_dates_match_executed_reference() {
    use sonjoo::url_filter::UrlFilter;
    let oracle = network_oracle();
    for case in oracle["filters"].as_array().unwrap() {
        let filter =
            UrlFilter::new(serde_json::from_value(case["options"].clone()).unwrap()).unwrap();
        assert_eq!(
            filter.normalize_url(case["input"].as_str().unwrap()),
            case.get("crawlExpected")
                .unwrap_or(&case["expected"])
                .as_str()
                .unwrap(),
            "{case}"
        );
    }
    for case in oracle["robots"].as_array().unwrap() {
        let matcher = RobotsMatcher::new(case["content"].as_str().unwrap(), "SonjooBot/3.0");
        assert_eq!(
            matcher.crawl_delay_seconds,
            case["expected"]["delay"].as_f64(),
            "{case}"
        );
        for decision in case["expected"]["decisions"].as_array().unwrap() {
            let (allowed, pattern) = matcher.explain(&format!(
                "https://example.com{}",
                decision["path"].as_str().unwrap()
            ));
            assert_eq!(
                serde_json::json!({"allowed":allowed,"pattern":pattern}),
                serde_json::json!({"allowed":decision["allowed"],"pattern":decision["pattern"]})
            );
        }
    }
    for case in oracle["sitemapParsing"].as_array().unwrap() {
        assert_eq!(
            serde_json::json!(sitemap::parse_sitemap_entries(
                case["xml"].as_str().unwrap()
            )),
            case["expected"],
            "{case}"
        );
    }
    for case in oracle["retryAfter"].as_array().unwrap() {
        assert_eq!(
            parse_retry_after(case["value"].as_str(), case["now"].as_u64().unwrap()),
            case["expected"].as_u64(),
            "{case}"
        );
    }
}
#[test]
fn sitemap_documents_coverage_and_sources_match_executed_reference() {
    for case in network_oracle()["sitemaps"].as_array().unwrap() {
        let routes = case["routes"].clone();
        let base = Arc::new(Mutex::new(String::new()));
        let site = Server::new({
            let base = base.clone();
            move |r| {
                let mut response =
                    oracle_response(routes.get(&r.path).unwrap_or(&serde_json::Value::Null), r);
                response.body = String::from_utf8(response.body)
                    .unwrap()
                    .replace("BASE", &base.lock().unwrap())
                    .into_bytes();
                response
            }
        });
        *base.lock().unwrap() = site.base.clone();
        let robots = case["robots"].as_str().unwrap().replace("BASE", &site.base);
        let inventory =
            sitemap::fetch_sitemap(&fetcher(&site), &site.url("/"), Some(&robots)).unwrap();
        assert_eq!(
            normalize_oracle(&serde_json::to_value(inventory).unwrap(), &site),
            case["expected"],
            "{}",
            case["name"]
        );
        assert_eq!(
            request_sequence(&site),
            case["requests"],
            "{}",
            case["name"]
        );
    }
}
#[test]
fn private_entry_preflight_stops_after_five_reference_hops() {
    let site = Server::new(|r| {
        let hop = r.path.trim_start_matches('/').parse::<usize>().unwrap_or(0);
        Response::new(302, "").header("Location", &format!("/{}", hop + 1))
    });
    fetcher(&site).pin_entry_redirects(&site.url("/0")).unwrap();
    let requests = site.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert_eq!(
        requests
            .iter()
            .map(|(r, _)| r.path.as_str())
            .collect::<Vec<_>>(),
        vec!["/0", "/1", "/2", "/3", "/4"]
    );
}
#[test]
fn selected_rules_do_not_issue_disabled_network_probes() {
    use sonjoo::{
        config,
        engine::{AuditOptions, audit_configured},
    };
    for rule in [
        "core-title-present",
        "technical-soft-404",
        "crawl-schema-noindex-conflict",
        "social-og-title",
        "geo-content-structure",
    ] {
        let server = Server::new(|request| match request.path.as_str() {
            "/" => Response::html(
                "<html><head><title>Real useful page</title><link rel='canonical' href='/canonical-target'><link rel='amphtml' href='/amp-target'><meta property='og:title' content='Useful page'><meta property='og:image' content='/og-image'></head><body><h1>Useful page</h1><p>Useful informative content for visitors and search engines.</p><a href='/document.pdf'>PDF</a><a href='https://external.invalid.example/'>External reference</a></body></html>",
            ),
            "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /\n"),
            "/sitemap.xml" => Response::new(404, "Not found"),
            _ => Response::new(500, "Unexpected disabled probe"),
        });
        let options = AuditOptions {
            url: server.url("/"),
            timeout: 1000,
            measure_cwv: false,
            save: false,
            ..Default::default()
        };
        let cfg = config::merge_configs(
            &config::default_config(),
            &serde_json::json!({"rules":{"enable":[rule]},"crawler":{"backoff_base_ms":1}}),
        );
        let result =
            audit_configured(&options, &cfg, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        let found: Vec<_> = result["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|category| category["results"].as_array().unwrap())
            .map(|row| row["ruleId"].as_str().unwrap())
            .collect();
        assert_eq!(found, vec![rule]);
        let requests = server.requests.lock().unwrap();
        let paths: Vec<_> = requests
            .iter()
            .map(|(request, _)| request.path.as_str())
            .collect();
        assert_eq!(paths.len(), 4, "rule {rule}: {paths:?}");
        assert_eq!(paths.iter().filter(|path| **path == "/").count(), 2);
        assert_eq!(
            paths.iter().filter(|path| **path == "/robots.txt").count(),
            1
        );
        assert_eq!(
            paths.iter().filter(|path| **path == "/sitemap.xml").count(),
            1
        );
        assert!(
            paths
                .iter()
                .all(|path| ["/", "/robots.txt", "/sitemap.xml"].contains(path)),
            "rule {rule}: {paths:?}"
        );
    }
}
#[test]
fn configured_custom_checks_preserve_score_and_filtered_gates_fail_before_requests() {
    use sonjoo::{
        config,
        engine::{AuditOptions, audit_configured},
    };
    let server = Server::new(|request| match request.path.as_str() {
        "/" => Response::html(
            "<html><head><title>Useful page</title></head><body><h1>Shop</h1><span class='sku'>A1</span></body></html>",
        ),
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /\n"),
        _ => Response::new(404, "Not found"),
    });
    let options = AuditOptions {
        url: server.url("/"),
        timeout: 1000,
        measure_cwv: false,
        save: false,
        ..Default::default()
    };
    let plain_config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"rules":{"enable":["core-title-present"]}}),
    );
    let custom_config = config::merge_configs(
        &plain_config,
        &serde_json::json!({"custom":{"search":[{"name":"Old brand","text":"Shop","expect":"absent","severity":"fail","fail_ci":true}],"extract":[{"name":"SKU","selector":".sku"}]}}),
    );
    let plain = audit_configured(
        &options,
        &plain_config,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    let custom = audit_configured(
        &options,
        &custom_config,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(plain["overallScore"], custom["overallScore"]);
    assert_eq!(plain["categoryResults"], custom["categoryResults"]);
    assert_eq!(custom["extras"]["custom"]["searches"][0]["failing"], 1);
    assert_eq!(
        custom["extras"]["custom"]["extractions"][0]["pages"][0]["values"],
        serde_json::json!(["A1"])
    );
    assert_eq!(
        config::result_gate(&custom, &custom_config, Some(0.), None)["exitCode"],
        1
    );
    let before = server.requests.lock().unwrap().len();
    let impossible = config::merge_configs(
        &plain_config,
        &serde_json::json!({"rules":{"override":{"core-canonical-present":{"fail_ci":true}}}}),
    );
    let error = audit_configured(
        &options,
        &impossible,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap_err();
    assert!(error.to_string().contains("core-canonical-present"));
    assert_eq!(server.requests.lock().unwrap().len(), before);
}
#[test]
fn internal_link_probes_respect_robots_before_head_get_and_every_redirect() {
    use serde_json::json;
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let status = "links-broken-internal";
    let redirects = "links-redirect-chains";
    for rules in [vec![status], vec![redirects], vec![status, redirects]] {
        for enforce in [true, false] {
            let site = Server::new(|r| match r.path.as_str() {
                "/robots.txt" => Response::new(
                    200,
                    "User-agent: *\nDisallow: /blocked\nAllow: /blocked/open\n",
                ),
                "/" => Response::html(
                    "<a href='/blocked'>Private</a><a href='/go'>Redirect</a>
                     <a href='/probe' rel='nofollow'>Probe</a>
                     <a href='/blocked/open' rel='nofollow'>Public</a>
                     <a href='/fallback' rel='nofollow'>Public fallback</a>
                     <a href='/switch' rel='nofollow'>GET redirect</a>",
                ),
                "/go" if r.method == "HEAD" => Response::new(200, ""),
                "/go" => Response::new(301, "").header("Location", "/middle"),
                "/probe" => Response::new(301, "").header("Location", "/blocked/end"),
                "/middle" => Response::new(302, "").header("Location", "/blocked/end"),
                "/blocked" | "/fallback" | "/switch" if r.method == "HEAD" => {
                    Response::new(405, "")
                }
                "/switch" => Response::new(302, "").header("Location", "/blocked/get"),
                _ => Response::html("<title>OK</title>"),
            });
            let config = config::merge_configs(
                &config::default_config(),
                &json!({
                    "crawler":{"respect_robots":enforce,"delay_ms":0,"per_host_delay_ms":0},
                    "rules":{"enable":rules}
                }),
            );
            let opts = AuditOptions {
                url: site.url("/"),
                crawl: true,
                save: false,
                measure_cwv: false,
                discover_sitemaps: Some(false),
                ..Default::default()
            };
            let report = engine::audit_configured(&opts, &config, Arc::default(), |_| {}).unwrap();
            let methods = |path: &str| {
                site.requests
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(r, _)| r.path == path)
                    .map(|(r, _)| r.method.clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(methods("/blocked/open"), ["HEAD"]);
            if rules.contains(&status) {
                assert_eq!(methods("/fallback"), ["HEAD", "GET"]);
                assert_eq!(methods("/switch"), ["HEAD", "GET"]);
            }
            if !enforce {
                assert!(site.count("/blocked") > 0 && site.count("/blocked/end") > 0);
                if rules.contains(&status) {
                    assert_eq!(methods("/blocked/get"), ["GET"]);
                }
                continue;
            }
            for path in ["/blocked", "/blocked/end", "/blocked/get"] {
                assert_eq!(methods(path), Vec::<String>::new(), "{rules:?}: {path}");
            }
            // Never replace a denied crawl GET with a successful HEAD, or retry a denied HEAD with GET.
            assert_eq!(methods("/go"), ["GET"]);
            assert_eq!(methods("/middle"), ["GET"]);
            assert_eq!(methods("/probe"), ["HEAD"]);
            assert_eq!(
                report["extras"]["crawl"]["diagnostics"]["samples"]["robots"]["observed"],
                "disallowed"
            );
            for rule in &rules {
                let row = report["categoryResults"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|cat| cat["results"].as_array().unwrap())
                    .find(|row| {
                        row["ruleId"] == *rule && row["details"]["pageUrl"] == site.url("/")
                    })
                    .unwrap();
                assert_eq!(row["status"], "not-measured", "{row}");
                let details = &row["details"];
                let denied = if rules.contains(&status) { 4 } else { 3 };
                assert_eq!(details["robotsBlockedCount"], denied, "{row}");
                assert_eq!(details["totalChecked"], 6 - denied);
                let samples = &details[if *rule == status {
                    "destinationSamples"
                } else {
                    "robotsBlockedLinks"
                }];
                let hop = samples
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|s| s["href"] == site.url("/go"))
                    .unwrap();
                assert_eq!(hop["classification"], "robots-blocked");
                assert_eq!(hop["blockedDestination"], site.url("/blocked/end"));
                assert_eq!(hop["redirectChain"][1]["url"], site.url("/middle"));
            }
        }
    }
}

#[test]
fn link_checks_honor_normalized_exclusions_and_the_crawl_agent() {
    let other = Server::new(|_| Response::html("Other port"));
    let target = other.url("/private");
    let site = Server::new(move |r| match r.path.as_str() {
        "/robots.txt" => Response::new(
            200,
            "User-agent: *\nAllow: /\nUser-agent: AuditBot\nDisallow: /private$\n",
        ),
        "/" => Response::html(format!(
            "<a href='/private?utm_source=x'>Campaign</a><a href='{target}'>Other</a>"
        )),
        _ => Response::new(404, ""),
    });
    for rule in ["links-broken-internal", "links-redirect-chains"] {
        let report = phase_two_audit(&site, serde_json::json!({"user_agent":"AuditBot"}), rule);
        let row = report["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|cat| cat["results"].as_array().unwrap())
            .find(|row| row["ruleId"] == rule)
            .unwrap();
        assert_eq!(row["details"]["robotsBlockedCount"], 2, "{row}");
    }
    assert_eq!(
        site.count("/private?utm_source=x") + site.count("/private") + other.count("/private"),
        0
    );
}

#[test]
fn retried_link_uses_the_simulated_robots_policy() {
    let attempts = AtomicUsize::new(0);
    let site = Server::new(move |r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" => Response::html("<a rel='nofollow' href='/retry'>Retry</a><a href='/go'>Go</a>"),
        "/go" => Response::new(302, "").header("Location", "/private?utm_source=x"),
        "/retry" if attempts.fetch_add(1, Ordering::Relaxed) < 2 => {
            Response::new(429, "").header("Retry-After", "0")
        }
        "/retry" => Response::new(302, "").header("Location", "/private"),
        _ => Response::new(404, ""),
    });
    phase_two_audit(
        &site,
        serde_json::json!({
            "robots_simulation":{"origin":site.base,"authorized":true,"text":"User-agent: *\nDisallow: /private$"},
            "max_retry_after_ms":1
        }),
        "links-broken-internal",
    );
    assert_eq!(site.count("/private"), 0);
    assert_eq!(site.count("/go"), 1);
    assert_eq!(site.count("/private?utm_source=x"), 0);
    assert_eq!(site.count("/retry"), 3);
}

#[test]
fn robots_exclusions_are_one_unscored_issue_with_distinct_urls() {
    use sonjoo::reports;
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: Sonjoo\nDisallow: /private/\n"),
        "/" => Response::html(
            "<title>Root</title><a href='/private/a'>A</a><a href='/private/a'>Again</a><a href='/private/b'>B</a>",
        ),
        _ => Response::new(404, ""),
    });
    let result = phase_two_audit(&site, serde_json::json!({}), "core-title-present");
    assert_eq!(site.count("/private/a") + site.count("/private/b"), 0);
    assert_eq!(result["coverage"]["measured"], 1);
    let json: serde_json::Value =
        serde_json::from_str(&reports::render(&result, "json").unwrap()).unwrap();
    let queue = json["reportSummary"]["repairQueue"].as_array().unwrap();
    assert_eq!(queue.len(), 1, "{queue:?}");
    let issue = &queue[0];
    assert_eq!(issue["ruleId"], "crawl-robots-blocked");
    assert_eq!(issue["evidencePageUrl"], site.url("/private/a"));
    assert_eq!(issue["affectedUrls"], 2);
    assert_eq!(issue["status"], "warn");
    assert_eq!(issue["reviewState"], "needs-verification");
    assert_eq!(issue["scoringRole"], "diagnostic");
    assert!(issue["estimatedPoints"].is_null());
    assert_eq!(json["reportSummary"]["fixQueue"], serde_json::json!([]));
    for format in ["markdown", "console", "html"] {
        let output = reports::render(&result, format).unwrap();
        assert!(
            output.replace(r"\.", ".").contains("Blocked by robots.txt"),
            "{format}"
        );
    }
}

#[test]
fn simulated_robots_exclusions_do_not_report_a_live_issue() {
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" => Response::html("<title>Root</title><a href='/private'>Private</a>"),
        _ => Response::new(404, ""),
    });
    let result = phase_two_audit(
        &site,
        serde_json::json!({"robots_simulation":{"origin":site.base,"authorized":true,"text":"User-agent: *\nDisallow: /private"}}),
        "core-title-present",
    );
    assert_eq!(site.count("/private"), 0);
    assert_eq!(
        result["extras"]["crawl"]["diagnostics"]["samples"]["robots"]["observed"],
        "disallowed"
    );
    let json: serde_json::Value =
        serde_json::from_str(&sonjoo::reports::render(&result, "json").unwrap()).unwrap();
    assert_eq!(json["reportSummary"]["repairQueue"], serde_json::json!([]));
}

#[test]
fn fractional_timeout_keeps_robots_protection_and_capacity_rounding() {
    use sonjoo::{
        config,
        engine::{AuditOptions, audit_configured},
    };
    let server = Server::new(|request| match request.path.as_str() {
        "/" => Response::html(
            "<title>Root</title><a href='/blocked'>Blocked</a><a href='/allowed'>Allowed</a><a href='/third'>Third</a>",
        ),
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /blocked\n"),
        "/sitemap.xml" => Response::new(404, "Not found"),
        _ => Response::html("<title>Allowed child</title>"),
    });
    let config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"max_pages":2,"concurrency":1.5,"per_host_concurrency":1.5,"timeout_ms":1000.5,"delay_ms":0,"per_host_delay_ms":0},"rules":{"enable":["core-title-present"]}}),
    );
    let options = AuditOptions {
        url: server.url("/"),
        crawl: true,
        max_pages: 2,
        concurrency: 2,
        timeout: 1000,
        discover_sitemaps: Some(false),
        measure_cwv: false,
        save: false,
        ..Default::default()
    };
    let result =
        audit_configured(&options, &config, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
    assert_eq!(result["crawledPages"], 2);
    assert_eq!(server.count("/blocked"), 0);
    assert!(server.count("/robots.txt") > 0);
    assert_eq!(server.count("/allowed"), 1);
    assert_eq!(server.count("/third"), 0);
}

#[test]
fn fallback_backoff_respects_the_configured_cap_without_retry_after() {
    for cap in [0, 10] {
        let site = Server::new(|_| Response::new(503, ""));
        let f = fetcher(&site).with_options(TransportOptions {
            max_retry_after_ms: cap,
            backoff_base_ms: 30000,
            ..Default::default()
        });
        let status = f
            .fetch_status_with_deadline(
                &site.url("/busy"),
                Some(Instant::now() + Duration::from_millis(500)),
            )
            .unwrap()
            .status;
        assert_eq!(status, 503);
        assert_eq!(
            site.count("/busy"),
            8,
            "four HEAD/GET attempts with cap {cap}"
        );
    }
}

#[test]
fn explicit_request_headers_replace_defaults_instead_of_duplicating_them() {
    let server = Server::new(|r| {
        for key in ["accept", "accept-encoding", "range"] {
            assert_eq!(
                r.header_values
                    .iter()
                    .filter(|(name, _)| name == key)
                    .count(),
                1,
                "duplicate request header: {key}"
            );
        }
        assert_eq!(
            r.headers.get("accept").map(String::as_str),
            Some("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        );
        assert_eq!(
            r.headers.get("accept-encoding").map(String::as_str),
            Some("identity")
        );
        assert_eq!(
            r.headers.get("range").map(String::as_str),
            Some("bytes=0-15")
        );
        Response::html("<html>ok</html>")
    });
    fetcher(&server)
        .request(
            &server.url("/"),
            RequestOptions {
                headers: vec![
                    (
                        "Accept".into(),
                        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".into(),
                    ),
                    ("Accept-Encoding".into(), "identity".into()),
                    ("Range".into(), "bytes=8-9".into()),
                ],
                prefix_bytes: Some(16),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn interrupted_large_crawl_resumes_without_refetching_completed_pages() {
    use serde_json::json;
    use sonjoo::{
        config, crawl_store,
        engine::{self, AuditOptions},
    };

    const PAGE_COUNT: usize = 1105;
    let links = (1..PAGE_COUNT)
        .map(|i| format!("<a href='/page/{i}'>Page {i}</a>"))
        .collect::<String>();
    let site = Server::new(move |req| match req.path.as_str() {
        "/" => Response::html(format!(
            "<!doctype html><title>Site index</title><main>{links}</main>"
        )),
        "/robots.txt" => Response::new(200, "User-agent: *\n").header("Content-Type", "text/plain"),
        path if path.starts_with("/page/") => Response::html(format!(
            "<!doctype html><title>{path}</title><main>Completed document.</main>"
        )),
        _ => Response::new(404, ""),
    });
    let directory = std::env::temp_dir().join(format!("sonjoo-frontier-{}", sonjoo::storage::id()));
    let opts = AuditOptions {
        url: site.url("/"),
        crawl: true,
        max_pages: PAGE_COUNT,
        concurrency: 3,
        discover_sitemaps: Some(false),
        measure_cwv: false,
        ..Default::default()
    };
    let settings = config::merge_configs(
        &config::default_config(),
        &json!({
            "crawler":{"max_pages":PAGE_COUNT,"delay_ms":0,"per_host_delay_ms":0,"per_host_concurrency":3},
        }),
    );
    let journal = crawl_store::CrawlJournal::create(Some(&directory), &opts, &settings).unwrap();
    let id = journal.id().to_owned();
    assert!(crawl_store::CrawlJournal::resume(Some(&directory), &id).is_err());
    let cancel = Arc::new(AtomicBool::new(false));
    let stopped = engine::collect_pages_with_journal(
        &opts,
        &settings,
        cancel.clone(),
        Some(&journal),
        |update| {
            if update["crawl"]["crawled"].as_u64().unwrap_or_default() >= 22 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
    );
    let error = stopped.err().expect("the first crawl should stop");
    assert!(error.to_string().starts_with("aborted:"), "{error}");
    drop(journal);

    let database =
        rusqlite::Connection::open(directory.join(format!(".sonjoo/crawls/{id}.sqlite"))).unwrap();
    let mut query = database
        .prepare("SELECT url FROM completed ORDER BY rowid")
        .unwrap();
    let completed = query
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert!((22..PAGE_COUNT).contains(&completed.len()));
    let counts = completed
        .iter()
        .map(|url| {
            let path = Url::parse(url).unwrap().path().to_owned();
            let count = site.count(&path);
            (path, count)
        })
        .collect::<Vec<_>>();
    drop(query);
    drop(database);

    let journal = crawl_store::CrawlJournal::resume(Some(&directory), &id).unwrap();
    let (saved_opts, saved_config) = journal.profile().unwrap();
    let outcome = engine::collect_pages_with_journal(
        &saved_opts,
        &saved_config,
        Arc::new(AtomicBool::new(false)),
        Some(&journal),
        |_| {},
    )
    .unwrap();
    assert_eq!(outcome.pages.len(), PAGE_COUNT);
    assert_eq!(outcome.attempted, PAGE_COUNT);
    assert_eq!(outcome.failures, 0);
    assert_eq!(
        outcome
            .pages
            .iter()
            .map(|page| page.url.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        PAGE_COUNT
    );
    for (path, count) in counts {
        assert_eq!(site.count(&path), count, "refetched completed URL {path}");
    }
    let saved = crawl_store::save_journal_snapshot(
        &journal,
        &saved_opts,
        &outcome,
        &saved_config,
        Some(&directory),
    )
    .unwrap();
    assert_eq!(saved.file_stem().unwrap().to_str().unwrap(), id);
    drop(journal);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn journal_resume_preserves_retry_priority_and_does_not_restart_the_allowance() {
    use sonjoo::{config, crawl_store::CrawlJournal, engine};

    let site = Server::new(|request| match request.path.as_str() {
        "/" => Response::html("<a href='/busy'>Busy</a><a href='/later'>Later</a>"),
        "/busy" => Response::new(429, "").header("Retry-After", "0"),
        "/later" => Response::html("Later"),
        _ => Response::new(404, ""),
    });
    let mut settings = config::default_config();
    settings["crawler"]["delay_ms"] = 0.into();
    settings["crawler"]["per_host_delay_ms"] = 0.into();
    let options = engine::AuditOptions {
        url: site.url("/"),
        crawl: true,
        max_pages: 2,
        concurrency: 1,
        discover_sitemaps: Some(false),
        measure_cwv: false,
        ..Default::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let mut journal = CrawlJournal::create(Some(dir.path()), &options, &settings).unwrap();
    let id = journal.id().to_owned();
    for attempt in 1..=crawler::MAX_RATE_LIMIT_RETRIES {
        let cancel = Arc::new(AtomicBool::new(false));
        let result = engine::collect_journal_snapshot(
            &options,
            &settings,
            cancel.clone(),
            &journal,
            |event| {
                if event["crawlEvent"]["event"] == "waiting" {
                    cancel.store(true, Ordering::Release);
                }
            },
        );
        assert!(matches!(result, Err(error) if error.to_string().contains("cancel")));
        assert_eq!(site.count("/busy"), attempt);
        drop(journal);
        journal = CrawlJournal::resume(Some(dir.path()), &id).unwrap();
    }
    let run =
        engine::collect_journal_snapshot(&options, &settings, Arc::default(), &journal, |_| {})
            .unwrap();
    assert_eq!(run.collected.failures, 1);
    let limited = &run.collected.crawl_report["rateLimitedHosts"];
    assert_eq!(limited[0]["pages"], 1);
    assert_eq!(limited[0]["lastRetryAfterS"], 0);
    drop(journal);
    let journal = CrawlJournal::resume(Some(dir.path()), &id).unwrap();
    let replay =
        engine::collect_journal_snapshot(&options, &settings, Arc::default(), &journal, |_| {})
            .unwrap();
    assert_eq!(&replay.collected.crawl_report["rateLimitedHosts"], limited);
    assert_eq!(site.count("/"), 2); // Initial redirect pin and one committed fetch.
    assert_eq!(site.count("/busy"), 4);
    assert_eq!(site.count("/later"), 0);
}

#[test]
fn streamed_journal_projects_ordered_sources_depth_and_pending_pages_on_resume() {
    use sonjoo::{config, crawl_store, engine};
    let site = Server::new(|request| match request.path.as_str() {
        "/" => Response::html("<a href='/child'>Child</a>"),
        "/child" => Response::html("<link rel='canonical' href='/'><a href='/leaf'>Leaf</a>"),
        _ => Response::new(404, ""),
    });
    let config = config::default_config();
    let options = engine::AuditOptions {
        url: site.url("/"),
        crawl: true,
        max_pages: 2,
        concurrency: 1,
        discover_sitemaps: Some(false),
        measure_cwv: false,
        ..Default::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let journal = crawl_store::CrawlJournal::create(Some(dir.path()), &options, &config).unwrap();
    let id = journal.id().to_owned();
    for journal in [journal].into_iter().chain(std::iter::once_with(|| {
        crawl_store::CrawlJournal::resume(Some(dir.path()), &id).unwrap()
    })) {
        let run =
            engine::collect_journal_snapshot(&options, &config, Arc::default(), &journal, |_| {})
                .unwrap();
        let path = crawl_store::save_streamed_journal_snapshot(
            &journal,
            &options,
            run,
            &config,
            Some(dir.path()),
        )
        .unwrap();
        let value: serde_json::Value =
            serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap();
        assert_eq!(value["pages"].as_array().unwrap().len(), 2);
        assert_eq!(
            value["pageRecords"][0]["discoverySources"],
            serde_json::json!(["entry", "canonical"])
        );
        assert_eq!(
            value["_discoverySources"][site.url("/")],
            value["pageRecords"][0]["discoverySources"]
        );
        assert_eq!(value["_depthByUrl"][site.url("/leaf")], 2);
        assert_eq!(value["pageRecords"][1]["depth"], 1);
        assert_eq!(value["_frontier"], serde_json::json!([site.url("/leaf")]));
    }
    assert_eq!(site.count("/child"), 1);
}

#[test]
fn raw_snapshot_keeps_retry_state_when_a_deadline_interrupts_backoff() {
    let site = Server::new(|r| match r.path.as_str() {
        "/" => Response::html("<a href='/busy'>Busy</a><a href='/later'>Later</a>"),
        "/busy" => Response::new(503, "").header("Retry-After", "1"),
        _ => Response::new(404, ""),
    });
    let opts = CrawlOptions {
        max_pages: 2,
        concurrency: 1,
        respect_robots: false,
        max_retry_after_ms: 1000,
        backoff_base_ms: 1,
        deadline: Some(Instant::now() + Duration::from_millis(350)),
        ..crawl_options()
    };
    let first = crawl(&site, opts.clone());
    assert_eq!(first.snapshot["_retries"][0]["attempts"], 1);
    assert_eq!(site.count("/busy"), 1);
    let resumed = crawl(
        &site,
        CrawlOptions {
            deadline: None,
            resume: Some(first.snapshot),
            ..opts
        },
    );
    assert_eq!(resumed.errors.len(), 1);
    assert_eq!(site.count("/busy"), 4);
    assert_eq!(site.count("/later"), 0);
    assert!(resumed.snapshot.get("_retries").is_none());
}

#[test]
fn list_snapshot_recovers_only_seeds_and_keeps_origin_policy() {
    use sonjoo::{config, crawl_store, engine};
    let a = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" => Response::html("<a href='/unexpected'>child</a>"),
        _ => Response::new(404, ""),
    });
    let b = Server::new(|r| match r.path.as_str() {
        "/other" => Response::html("<title>Other</title>"),
        _ => Response::new(404, ""),
    });
    let config = config::default_config();
    let options = engine::AuditOptions {
        url: a.url("/"),
        crawl: true,
        seed_urls: vec![a.url("/"), b.url("/other")],
        max_pages: 2,
        concurrency: 1,
        measure_cwv: false,
        ..Default::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let journal = crawl_store::CrawlJournal::create(Some(dir.path()), &options, &config).unwrap();
    let id = journal.id().to_owned();
    for journal in [journal].into_iter().chain(std::iter::once_with(|| {
        crawl_store::CrawlJournal::resume(Some(dir.path()), &id).unwrap()
    })) {
        let run =
            engine::collect_journal_snapshot(&options, &config, Arc::default(), &journal, |_| {})
                .unwrap();
        let path = crawl_store::save_streamed_journal_snapshot(
            &journal,
            &options,
            run,
            &config,
            Some(dir.path()),
        )
        .unwrap();
        let value: serde_json::Value =
            serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap();
        let pages = value["pages"].as_array().unwrap();
        assert_eq!(pages.len(), 2);
        for (url, status) in [(a.url("/"), 200), (b.url("/other"), 404)] {
            let page = pages.iter().find(|p| p["url"] == url).unwrap();
            assert_eq!(page["robotsTxtStatus"], status);
            assert_eq!(
                value["_discoverySources"][url],
                serde_json::json!(["import"])
            );
        }
        assert!(value["_discoverySources"][a.url("/unexpected")].is_null());
    }
    assert_eq!(a.count("/"), 1);
    assert_eq!(b.count("/other"), 1);
}

#[test]
fn list_policy_eviction_keeps_origin_decisions_and_spooled_evidence() {
    use sonjoo::{config, engine};
    let allowed = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        _ => Response::html("<title>Allowed</title>"),
    });
    let restricted = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /private"),
        _ => Response::html("<title>Restricted</title>"),
    });
    let missing = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(404, "Not found"),
        _ => Response::html("<title>Third site</title>"),
    });
    let seeds = vec![
        allowed.url("/"),
        restricted.url("/public"),
        missing.url("/"),
        restricted.url("/private"),
    ];
    let opts = engine::AuditOptions {
        url: seeds[0].clone(),
        crawl: true,
        max_pages: seeds.len(),
        seed_urls: seeds,
        concurrency: 1,
        measure_cwv: false,
        ..Default::default()
    };
    let mut config = config::default_config();
    config["crawler"]["memory_budget_bytes"] = (512 * 1024 * 1024).into();
    config["crawler"]["delay_ms"] = 0.into();
    config["crawler"]["per_host_delay_ms"] = 0.into();
    let captured = engine::collect_spooled_audit(&opts, &config, Arc::default(), |_| {}).unwrap();
    assert_eq!(restricted.count("/private"), 0);
    assert_eq!(restricted.count("/robots.txt"), 1);
    assert_eq!(captured.page_count(), 3);
    let public = captured.page_at(1).unwrap();
    assert_eq!(public.url.as_str(), restricted.url("/public"));
    assert_eq!(
        public.robots_txt.as_deref(),
        Some("User-agent: *\nDisallow: /private")
    );
    let third = captured.page_at(2).unwrap();
    assert!(third.robots_txt.is_none());
    assert_eq!(third.url.as_str(), missing.url("/"));
}

#[test]
fn page_and_link_redirects_share_a_repair_for_the_same_chain() {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let site = Server::new(|r| match r.path.as_str() {
        "/" => Response::html("<a href='/old'>Archive</a>"),
        "/old" => Response::new(301, "").header("Location", "/via"),
        "/via" => Response::new(301, "").header("Location", "/current"),
        "/current" => Response::html("<title>Current</title>"),
        _ => Response::new(404, ""),
    });
    let config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"rules":{"enable":["links-redirect-chains","redirect-navigation-chain","redirect-type","redirect-broken"]}}),
    );
    let opts = AuditOptions {
        url: site.url("/"),
        crawl: true,
        discover_sitemaps: Some(false),
        save: false,
        measure_cwv: false,
        ..Default::default()
    };
    let audit = engine::audit_spooled(&opts, &config, Arc::default(), |_| {}).unwrap();
    let actions = audit.report_summary["repairQueue"].as_array().unwrap();
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(
        actions[0]["affectedRuleIds"],
        serde_json::json!(["links-redirect-chains", "redirect-navigation-chain"])
    );
    assert_eq!(
        actions[0]["recommendation"],
        format!(
            "Redirect {} directly to {} and update the affected links.",
            site.url("/old"),
            site.url("/current")
        )
    );
    assert_eq!(actions[0]["sharedCause"]["url"], site.url("/old"));
    assert_eq!(actions[0]["sharedCause"]["finalUrl"], site.url("/current"));
}

#[test]
fn llms_format_and_declared_links_are_reported_together_once() {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    for (heading, broken, enabled) in [
        (false, false, true),
        (true, true, true),
        (false, true, true),
        (true, false, true),
        (false, true, false),
    ] {
        let site = Server::new(move |r| match r.path.as_str() {
            "/" => Response::html("<title>Site</title>"),
            "/llms.txt" => Response::new(
                200,
                format!(
                    "\n{}Site\n- [A](/a)\n- [B](/b)\n",
                    if heading { "# " } else { "" }
                ),
            )
            .header("Content-Type", "text/plain"),
            "/a" | "/b" if !broken => Response::html("Ready"),
            _ => Response::new(404, ""),
        });
        let config = config::merge_configs(
            &config::default_config(),
            &serde_json::json!({"external_links":{"enabled":enabled,"cache_ttl_days":0},"rules":{"enable":["geo-llms-txt"]}}),
        );
        let opts = AuditOptions {
            url: site.url("/"),
            save: false,
            measure_cwv: false,
            ..Default::default()
        };
        let audit = engine::audit_spooled(&opts, &config, Arc::default(), |_| {}).unwrap();
        let evidence = audit.report_summary["focusEvidence"].as_array().unwrap();
        assert_eq!(evidence.len(), 1);
        let summary = &evidence[0];
        assert_eq!(summary["ruleId"], "geo-llms-txt");
        let row = &audit.rows(0).unwrap().next().unwrap().unwrap();
        assert_eq!(row["ruleId"], "geo-llms-txt");
        assert_eq!(
            row["status"],
            if !heading || broken && enabled {
                "warn"
            } else {
                "pass"
            }
        );
        let d = &row["details"];
        assert_eq!(d["direct"]["openingLine"], 2);
        assert_eq!(d["direct"]["url"], site.url("/llms.txt"));
        assert_eq!(d["brokenLinkCount"], if broken && enabled { 2 } else { 0 });
        assert_eq!(d["uncheckedLinkCount"], if enabled { 0 } else { 2 });
        for (i, target) in ["/a", "/b"].iter().enumerate() {
            let link = &d["declaredLinks"][i];
            assert_eq!(link["declared"], *target);
            assert_eq!(link["position"], i + 3);
            if enabled {
                assert_eq!(link["response"]["status"], if broken { 404 } else { 200 });
            } else {
                assert_eq!(link["state"], "unmeasured");
                assert_eq!(site.count(target), 0);
            }
        }
        assert_eq!(summary["message"], row["message"]);
        assert_eq!(row["advisory"], true);
        let message = row["message"].as_str().unwrap();
        assert_eq!(
            message.matches("Missing opening Markdown H1").count(),
            usize::from(!heading)
        );
        assert_eq!(message.contains("2 invalid or broken"), broken && enabled);
        assert_eq!(
            summary["details"].to_string().matches("HTTP 404").count(),
            if broken && enabled { 2 } else { 0 }
        );
    }
}

#[test]
fn machine_references_share_the_status_budget_and_retain_sources() {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let site = Server::new(|r| match r.path.as_str() {
        "/" => Response::html(
            r#"<script type="application/ld+json">{"@type":"Organization","sameAs":["/first#profile","/gone","javascript:bad"]}</script>"#,
        ),
        "/llms.txt" => Response::new(200, "# Docs\n- [Guide](/first)\n- [FAQ](/missing)\n")
            .header("Content-Type", "text/plain"),
        "/first" => Response::new(301, "").header("Location", "/middle"),
        "/middle" => Response::new(302, "").header("Location", "/end"),
        "/end" => Response::html("Ready"),
        "/gone" => Response::new(410, ""),
        _ => Response::new(404, ""),
    });
    let config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"external_links":{"enabled":true,"cache_ttl_days":0},"rules":{"enable":["geo-llms-txt","schema-entity-id"]}}),
    );
    let opts = AuditOptions {
        url: site.url("/"),
        save: false,
        measure_cwv: false,
        ..Default::default()
    };
    let result = engine::audit_configured(&opts, &config, Arc::default(), |_| {}).unwrap();
    let row = |id: &str| {
        result["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|cat| cat["results"].as_array().unwrap())
            .find(|r| r["ruleId"] == id)
            .unwrap()
    };
    let md = &row("geo-llms-txt")["details"]["declaredLinks"];
    assert_eq!(md[0]["source"], site.url("/llms.txt"), "{md}");
    assert_eq!(md[0]["position"], 2);
    assert_eq!(md[0]["response"]["redirectChain"][1]["location"], "/end");
    assert_eq!(md[1]["response"]["status"], 404);
    let links = &row("schema-entity-id")["details"]["sameAs"];
    assert_eq!(links[0]["property"], "sameAs");
    assert_eq!(links[0]["response"]["finalUrl"], site.url("/end"));
    assert_eq!(links[1]["response"]["status"], 410);
    assert_eq!(links[2]["state"], "invalid-url");
    assert_eq!(site.count("/first"), 1);
    let mut disabled = config.clone();
    disabled["external_links"]["enabled"] = false.into();
    engine::audit_configured(&opts, &disabled, Arc::default(), |_| {}).unwrap();
    assert_eq!(site.count("/first"), 1);
}

#[test]
fn high_page_budget_is_exact_and_variants_need_corroboration() {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let site = Server::new(|r| match r.path.as_str() {
        "/" => Response::html(
            "<a href='/a'>A</a><a href='/a/'>A</a><a href='/b'>B</a><a href='/b/'>B</a><a href='/block'>blocked</a>",
        ),
        "/a" | "/a/" => Response::html("<link rel='canonical' href='/a'><main>Identical</main>"),
        "/b" | "/b/" => Response::html(format!("<main>Different resource {}</main>", r.path)),
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /block"),
        _ => Response::new(404, ""),
    });
    let config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"max_pages":5000000,"delay_ms":0,"per_host_delay_ms":0},"rules":{"enable":["technical-trailing-slash"]}}),
    );
    let mut opts = AuditOptions {
        crawl: true,
        measure_cwv: false,
        save: false,
        discover_sitemaps: Some(false),
        ..AuditOptions::from_config(site.url("/"), &config).unwrap()
    };
    let mut events = vec![];
    let result =
        engine::audit_configured(&opts, &config, Arc::default(), |v| events.push(v)).unwrap();
    assert_eq!(result["run"]["maxPages"], 5_000_000);
    assert_eq!(result["crawledPages"], 5);
    assert!(
        events
            .iter()
            .any(|e| e["diagnostics"]["samples"]["robots"]["observed"] == "disallowed")
    );
    for (path, expected) in [("/a", true), ("/b", false)] {
        let row = result["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|cat| cat["results"].as_array().unwrap())
            .find(|row| row["details"]["pageUrl"] == site.url(path))
            .unwrap();
        assert_eq!(
            row["details"]["variant"]["potentialDuplicate"], expected,
            "{row}"
        );
    }
    opts.max_pages = 1;
    let capped = engine::audit_configured(&opts, &config, Arc::default(), |_| {}).unwrap();
    assert_eq!(
        capped["extras"]["crawl"]["diagnostics"]["stopReason"],
        "page-limit"
    );
}

#[test]
fn landing_pages_are_seeds_without_inventing_links() {
    use sonjoo::{config, engine};
    let fail = Arc::new(AtomicBool::new(false));
    let unavailable = fail.clone();
    let site = Server::new(move |r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /blocked"),
        "/" => Response::html("<title>Start</title><a class='skip' href='/parent'>Parent</a>"),
        "/parent" if unavailable.load(Ordering::Relaxed) => Response::new(500, "unavailable"),
        "/parent" => Response::html("<title>Parent</title><a href='/later'>Later</a>"),
        "/alone" | "/later" => Response::html("<title>Landing</title>"),
        _ => Response::new(404, ""),
    });
    let config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"delay_ms":0,"per_host_delay_ms":0},
            "rules":{"enable":["core-title-present"]}}),
    );
    let audit = |max_pages, settings| {
        engine::audit_configured(
            &engine::AuditOptions {
                url: site.url("/"),
                crawl: true,
                measure_cwv: false,
                discover_sitemaps: Some(false),
                concurrency: 1,
                max_pages,
                landing_pages: [
                    (site.url("/alone"), vec!["ga4".into(), "gsc".into()]),
                    (site.url("/later"), vec!["gsc".into()]),
                    (site.url("/blocked"), vec!["ga4".into()]),
                ]
                .into(),
                ..Default::default()
            },
            settings,
            Arc::default(),
            |_| {},
        )
        .unwrap()
    };
    let report = audit(10, &config);
    let rows = report["extras"]["crawlIndex"]["rows"].as_array().unwrap();
    let row = |path| rows.iter().find(|r| r["url"] == site.url(path)).unwrap();
    let sources = &report["coverage"]["discovery"]["bySource"];
    assert_eq!(sources["ga4"]["eligible"], 1);
    assert_eq!(sources["gsc"]["measured"], 2);
    assert_eq!(site.count("/alone"), 1);
    assert_eq!(site.count("/blocked"), 0);
    assert_eq!(row("/alone")["sources"], serde_json::json!(["ga4", "gsc"]));
    assert_eq!(row("/alone")["inlinkCount"], 0);
    assert_eq!(row("/alone")["orphanCandidate"], true);
    assert_eq!(row("/later")["inlinkCount"], 1);
    assert_eq!(row("/later")["orphanCandidate"], false);
    assert_eq!(row("/blocked")["orphanCandidate"], false);
    assert_eq!(row("/alone")["linkCoverage"], "complete");
    let mut filtered = config.clone();
    filtered["crawler"]["exclude_link_selectors"] = serde_json::json!([".skip"]);
    let scoped = audit(10, &filtered);
    let later = scoped["extras"]["crawlIndex"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["url"] == site.url("/later"))
        .unwrap();
    assert_eq!(later["linkCoverage"], "incomplete");
    assert!(later["orphanCandidate"].is_null());
    for limit in [2, 10] {
        fail.store(limit == 10, Ordering::Relaxed);
        let limited = audit(limit, &config);
        let rows = limited["extras"]["crawlIndex"]["rows"].as_array().unwrap();
        assert!(rows.iter().all(|r| r["orphanCandidate"] != true));
        let alone = rows
            .iter()
            .find(|r| r["url"] == site.url("/alone"))
            .unwrap();
        assert_eq!(alone["linkCoverage"], "incomplete");
        assert!(alone["orphanCandidate"].is_null());
    }
    assert!(
        engine::AuditOptions {
            url: site.url("/"),
            crawl: true,
            landing_pages: [("https://other.example/".into(), vec!["ga4".into()])].into(),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}

#[test]
fn explicit_sitemap_limits_collection_and_keeps_unmeasured_members_unknown() {
    use sonjoo::{config, engine};
    let site = Server::new(|r| {
        let origin = format!("http://{}", r.headers["host"]);
        match r.path.as_str() {
            "/robots.txt" => Response::new(
                200,
                format!("User-agent: *\nDisallow: /blocked\nSitemap: {origin}/automatic.xml"),
            ),
            "/requested.xml" => Response::new(
                200,
                format!(
                    "<sitemapindex><sitemap><loc>{origin}/pages.xml</loc></sitemap></sitemapindex>"
                ),
            ),
            "/pages.xml" => {
                let entries = [
                    "/ok",
                    "/missing",
                    "/redirect",
                    "/blocked",
                    "/hidden",
                    "/ok",
                    "/asset.pdf",
                ]
                .map(|p| format!("<url><loc>{origin}{p}</loc></url>"))
                .concat();
                Response::new(200, format!("<urlset>{entries}</urlset>"))
            }
            "/redirect" => Response::new(301, "").header("Location", "/ok"),
            "/missing" => Response::new(410, "gone"),
            "/hidden" => Response::html("<meta name='robots' content='noindex'>"),
            "/photo.png" => Response::new(200, "image").header("Content-Type", "image/png"),
            _ => Response::html(
                "<title>Page</title><a href='/off-list'>Skip</a><img src='/photo.png'>",
            )
            .header("Last-Modified", "Wed, 21 Oct 2015 07:28:00 GMT"),
        }
    });
    // Exclude independent link probes so any off-list request signals crawl expansion.
    let config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"delay_ms":0,"per_host_delay_ms":0},
            "rules":{"enable":["core-title-present","images-broken","links-orphan-pages"]}}),
    );
    let audit = |max_pages| {
        engine::audit_configured(
            &engine::AuditOptions {
                crawl: true,
                sitemap_only: true,
                url: site.url("/requested.xml"),
                categories: vec!["core".into(), "images".into(), "links".into()],
                max_pages,
                measure_cwv: false,
                ..Default::default()
            },
            &config,
            Arc::default(),
            |_| {},
        )
        .unwrap()
    };
    let report = audit(10);
    assert!(
        !report["coverage"]["pages"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(site.url("/off-list")))
    );
    let orphan = report["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["results"].as_array().unwrap())
        .find(|r| r["ruleId"] == "links-orphan-pages")
        .unwrap();
    assert_eq!(orphan["status"], "not-measured");
    let summary = &report["extras"]["crawl"]["sitemapAudit"];
    for state in [
        "missing",
        "redirected",
        "nonIndexable",
        "unknown",
        "indexable",
    ] {
        assert_eq!(summary[state], 1, "{summary}");
    }
    assert_eq!(
        report["coverage"]["discovery"]["sitemap"]["outOfScopeEntries"],
        1
    );
    let index = &report["extras"]["crawlIndex"];
    assert_eq!(index["scope"]["mode"], "sitemap");
    let rows = index["rows"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["orphanCandidate"] != true));
    let verified = rows
        .iter()
        .filter(|r| r["sitemapEvidence"].is_object())
        .collect::<Vec<_>>();
    assert_eq!(verified.len(), 1);
    let evidence = &verified[0]["sitemapEvidence"];
    assert_eq!(evidence["lastmod"], "2015-10-21T07:28:00Z");
    assert_eq!(evidence["images"][0], site.url("/photo.png"));
    let capped = audit(1);
    assert_eq!(capped["coverage"]["discovery"]["unmeasured"], 3);
    assert_eq!(capped["extras"]["crawl"]["sitemapAudit"]["unknown"], 4);
    for path in [
        "/off-list",
        "/automatic.xml",
        "/sitemap.xml",
        "/blocked",
        "/asset.pdf",
    ] {
        assert_eq!(site.count(path), 0, "{path}");
    }
}

fn appearance(html: &str) -> serde_json::Value {
    let markup = html.to_owned();
    let site = Server::new(move |r| {
        if r.path == "/" {
            Response::html(markup.as_str())
        } else {
            Response::new(404, "")
        }
    });
    let config = sonjoo::config::merge_configs(
        &sonjoo::config::default_config(),
        &serde_json::json!({"rules":{"enable":["schema-present"]}}),
    );
    let report = sonjoo::engine::audit_configured(
        &sonjoo::engine::AuditOptions {
            url: site.url("/"),
            measure_cwv: false,
            categories: vec!["schema".into()],
            ..Default::default()
        },
        &config,
        Arc::default(),
        |_| {},
    )
    .unwrap();
    report["categoryResults"][0]["results"][0].clone()
}

#[test]
fn appearance_separates_json_syntax_terms_and_feature_requirements() {
    let report = appearance(
        r#"<script type="application/ld+json">{</script>
        <script type="application/ld+json">{"@context":"https://schema.org","@graph":[
          {"@type":"Article","headlin":"Typo"},
          {"@type":"Product","name":"Pen","offers":{"@type":"Offer","price":"0"}},
          {"@type":"Product","name":"Book","offers":{}},
          {"@type":"VideoObject","name":"Title","thumbnailUrl":"broken","uploadDate":"never"},
          {"@type":"UnknownEntity"},
          {"@context":"https://other.invalid","@type":"Article"}
        ]}</script>"#,
    );
    assert_eq!(report["status"], "pass");
    let d = &report["details"]["structuredData"];
    assert_eq!(d["schemaOrg"], "30.1");
    assert_eq!(d["syntax"]["jsonParsed"], 1);
    assert_eq!(d["syntax"]["jsonErrors"], 1);
    assert_eq!(d["searchAppearance"], "not-observed");
    let rows = d["entities"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0]["knownType"], true);
    assert_eq!(rows[0]["unknownProperties"], serde_json::json!(["headlin"]));
    assert_eq!(rows[0]["search"]["requiredIssues"], serde_json::json!([]));
    assert_eq!(rows[0]["search"]["missingRecommended"][0], "headline");
    assert_eq!(
        rows[1]["search"]["eligibility"],
        "meets-checked-requirements"
    );
    assert_eq!(rows[3]["search"]["eligibility"], "missing-or-invalid");
    assert_eq!(
        rows[4]["search"]["requiredIssues"],
        serde_json::json!(["thumbnailUrl", "uploadDate"])
    );
    assert_eq!(rows[5]["knownType"], false);
    assert_eq!(rows[5]["search"]["eligibility"], "unsupported");
    assert!(!d["unsupported"].as_array().unwrap().is_empty());
}

#[test]
fn appearance_respects_nested_markup_and_breadcrumb_last_item() {
    let report = appearance(
        r#"<div itemscope itemtype="https://schema.org/Product">
        <div itemprop="offers" itemscope itemtype="https://schema.org/Offer">
          <span itemprop="name">Nested name</span><meta itemprop="price" content="4">
        </div></div>
        <div vocab="https://schema.org/" typeof="BreadcrumbList">
          <span property="itemListElement" typeof="ListItem"><a property="item" href="https://example.com/"><b property="name">Home</b></a><meta property="position" content="1"></span>
          <span property="itemListElement" typeof="ListItem"><span property="name">Here</span><meta property="position" content="2"></span>
        </div>"#,
    );
    assert_eq!(report["status"], "warn");
    let rows = &report["details"]["structuredData"]["entities"];
    assert_eq!(rows[0]["format"], "Microdata");
    assert_eq!(
        rows[0]["search"]["requiredIssues"],
        serde_json::json!(["name"])
    );
    assert_eq!(rows[2]["format"], "RDFa");
    assert_eq!(
        rows[2]["search"]["eligibility"],
        "meets-checked-requirements"
    );
}

#[test]
fn product_alternatives_must_be_supported_and_cannot_borrow_a_foreign_offer() {
    for (field, valid) in [
        (
            serde_json::json!({"offers":{"@type":"Offer","@context":"https://other.invalid","price":23}}),
            false,
        ),
        (
            serde_json::json!({"offers":{"@type":"AggregateOffer","lowPrice":42}}),
            false,
        ),
        (
            serde_json::json!({"offers":{"@type":"AggregateOffer","lowPrice":42,"priceCurrency":"USD"}}),
            true,
        ),
        (
            serde_json::json!({"aggregateRating":{"@type":"AggregateRating","ratingValue":4.3,"reviewCount":8}}),
            true,
        ),
        (
            serde_json::json!({"review":{"@type":"Review","author":{"name":"Sam"},"reviewRating":{"ratingValue":5}}}),
            true,
        ),
    ] {
        let mut product =
            serde_json::json!({"@context":"https://schema.org","@type":"Product","name":"Pen"});
        product
            .as_object_mut()
            .unwrap()
            .extend(field.as_object().unwrap().clone());
        let report = appearance(&format!(
            "<script type='application/ld+json'>{product}</script>"
        ));
        let search = &report["details"]["structuredData"]["entities"][0]["search"];
        assert_eq!(
            search["eligibility"] == "meets-checked-requirements",
            valid,
            "{product}"
        );
    }
}

#[test]
fn appearance_checks_recipe_and_profile_in_all_three_formats() {
    let report = appearance(
        r#"<script type="application/ld+json">{"@context":"https://schema.org","@graph":[
          {"@type":"Recipe","name":"Tea","image":"https://example.com/t","nutrition":{"calories":"3"},"recipeYield":"4 servings"},
          {"@type":"ProfilePage","mainEntity":{"@type":"Person","name":"Jo"}}
        ]}</script>
        <div itemscope itemtype="https://schema.org/Recipe">
          <span itemprop="name">Tea</span><img itemprop="image" src="https://example.com/t">
        </div>
        <div itemscope itemtype="https://schema.org/ProfilePage">
          <div itemprop="mainEntity" itemscope itemtype="https://schema.org/Person">
            <span itemprop="name">Jo</span>
          </div>
        </div>
        <div vocab="https://schema.org" typeof="Recipe">
          <span property="name">Tea</span><img property="image" src="https://example.com/t">
        </div>
        <div vocab="https://schema.org" typeof="ProfilePage">
          <div property="mainEntity" typeof="Person"><span property="name">Jo</span></div>
        </div>"#,
    );
    let rows = report["details"]["structuredData"]["entities"]
        .as_array()
        .unwrap();
    for format in ["JSON-LD", "Microdata", "RDFa"] {
        for kind in ["Recipe", "ProfilePage"] {
            let row = rows
                .iter()
                .find(|r| r["format"] == format && r["type"] == kind)
                .unwrap();
            assert_eq!(row["search"]["eligibility"], "meets-checked-requirements");
            assert_eq!(row["advisory"][0]["range"], "supported");
        }
    }
}

#[test]
fn appearance_resolves_local_types_and_separates_advice_from_missing_fields() {
    let report = appearance(
        r##"<script type="application/ld+json">{"@context":"https://schema.org","@graph":[
          {"@type":"ProfilePage","mainEntity":{"@id":"#shop"}},
          {"@type":"ProfilePage","mainEntity":{"@id":"#missing"}},
          {"@type":"ProfilePage","mainEntity":{"@type":"Product","name":"Pen"}},
          {"@type":"Recipe","name":"Tea","image":42,"nutrition":{"calories":"2 kcal"}},
          {"@type":["Thing","NewsArticle"],"author":[{"@id":"#shop"},{"@type":"Person"}]},
          {"@id":"#shop","@type":"Store","name":"Store","headline":5}
        ]}</script>"##,
    );
    let details = &report["details"]["structuredData"];
    assert_eq!(details["coverageVersion"], 2);
    let rows = details["entities"].as_array().unwrap();
    assert_eq!(
        rows[0]["search"]["eligibility"],
        "meets-checked-requirements"
    );
    assert_eq!(rows[1]["search"]["eligibility"], "incomplete");
    assert_eq!(rows[1]["advisory"][0]["range"], "unresolved");
    assert_eq!(rows[2]["search"]["eligibility"], "missing-or-invalid");
    let recipe = rows.iter().find(|r| r["type"] == "Recipe").unwrap();
    assert_eq!(
        recipe["search"]["requiredIssues"],
        serde_json::json!(["image", "recipeYield"])
    );
    let article = rows.iter().find(|r| r["type"] == "Thing").unwrap();
    assert_eq!(article["advisory"][0]["domain"], "supported");
    assert_eq!(article["advisory"][0]["range"], "supported");
    assert_eq!(article["advisory"][1]["path"], "author[1]");
    assert_eq!(article["advisory"][1]["range"], "supported");
    let shop = rows.iter().find(|r| r["id"] == "#shop").unwrap();
    assert_eq!(shop["advisory"][0]["domain"], "outside supported domains");
    assert_eq!(shop["advisory"][0]["range"], "outside supported ranges");
    let authors = [r#"{"@type":"Person"}"#; 33].join(",");
    let limited = appearance(&format!(
        r#"<script type="application/ld+json">{{"@context":"https://schema.org","@type":"Article","author":[{authors}]}}</script>"#
    ));
    assert_eq!(limited["details"]["structuredData"]["truncated"], true);
}

#[test]
fn appearance_tracks_only_references_that_affect_the_requirement() {
    let report = appearance(
        r##"<script type="application/ld+json">{"@context":"https://schema.org","@graph":[
          {"@type":"Recipe","name":"Tea","image":"https://example.com/t","nutrition":{"@id":"#missing"}},
          {"@type":"Recipe","name":"Tea","author":{"@id":"#missing"}},
          {"@type":"BreadcrumbList","itemListElement":[{"@id":"#first"},{"@id":"#last"}]},
          {"@id":"#first","@type":"ListItem","position":1,"name":"Home","item":"https://example.com"},
          {"@id":"#last","@type":"ListItem","position":2,"name":"Tea"},
          {"@type":"Recipe","name":"Soup","image":"https://example.com/s",
            "nutrition":{"@context":"https://other.invalid","calories":"2"}},
          {"@type":"Product","name":"Pen","offers":{"@type":"Offer",
            "priceSpecification":{"@context":"https://other.invalid","price":"4"}}},
          {"@type":"Product","name":"Pen","offers":{"@type":"Offer","price":"5",
            "priceSpecification":{"@context":"https://other.invalid","priceCurrency":"USD"}}}
        ]}</script>"##,
    );
    let rows = &report["details"]["structuredData"]["entities"];
    assert_eq!(rows[0]["search"]["eligibility"], "incomplete");
    assert_eq!(rows[0]["search"]["unresolved"][0], "nutrition.calories");
    assert_eq!(rows[1]["search"]["eligibility"], "missing-or-invalid");
    assert_eq!(
        rows[2]["search"]["eligibility"],
        "meets-checked-requirements"
    );

    assert_eq!(rows[5]["search"]["eligibility"], "incomplete");
    assert_eq!(rows[6]["search"]["eligibility"], "incomplete");
    let product = &rows[8]["search"];
    assert_eq!(product["eligibility"], "meets-checked-requirements");
    assert!(
        product["missingRecommended"]
            .as_array()
            .unwrap()
            .iter()
            .any(|key| key == "offers.priceCurrency")
    );

    let mut graph = vec![serde_json::json!({"@type":"ProfilePage","mainEntity":{"@id":"#0"}})];
    for i in 0..128 {
        graph.push(serde_json::json!({"@id":format!("#{i}"),"@type":"Person","name":"Jo"}));
    }
    graph.push(serde_json::json!({"@id":"#0","@type":"Product"}));
    let data = serde_json::json!({"@context":"https://schema.org","@graph":graph});
    let report = appearance(&format!(
        r#"<script type="application/ld+json">{data}</script>"#
    ));
    assert_eq!(
        report["details"]["structuredData"]["entities"][0]["search"]["eligibility"],
        "incomplete"
    );
}

#[test]
fn canonical_reuses_only_an_exact_direct_public_get() {
    use sonjoo::{context::Context, rules::group1};

    let site = Server::new(|req| {
        let page = Response::html(format!("<link rel=canonical href='{}'>", req.path));
        match req.path.as_str() {
            "/private" => page.header("Cache-Control", "private"),
            "/variant" => page.header("Vary", "Accept"),
            "/case" => Response::html("<link rel=canonical href='/Case'>"),
            "/Case" => Response::new(404, ""),
            _ => page,
        }
    });
    for path in ["/public", "/private", "/variant", "/case"] {
        let f = fetcher(&site);
        let page = f.fetch(&site.url(path)).unwrap();
        let c = Context::from_page(page, f);
        let results = group1::run_filtered(&c, &["crawl".into()]);
        let rule = results
            .iter()
            .find(|r| r["ruleId"] == "crawl-canonical-redirect")
            .unwrap();
        assert_eq!(rule["details"]["chainLength"], 0);
        assert_eq!(
            rule["details"]["statusCode"],
            if path == "/case" { 404 } else { 200 }
        );
        assert_eq!(
            rule["status"],
            if path == "/case" { "fail" } else { "pass" }
        );
    }
    assert_eq!(site.count("/public"), 1);
    assert_eq!(site.count("/private"), 2);
    assert_eq!(site.count("/variant"), 2);
    assert_eq!(site.count("/Case"), 1);
}

#[test]
fn canonical_declarations_are_independent_of_http_redirects() {
    use serde_json::json;
    use sonjoo::{context::Context, rules::group1};

    let site = Server::new(|req| match req.path.as_str() {
        "/old" => Response::new(301, "").header("Location", "/about"),
        "/about" => Response::html("<link rel=canonical href='/old'>"),
        "/middle" => Response::html("<link rel=canonical href='/direct'>"),
        _ => Response::html("<link rel=canonical href='/direct'>"),
    });
    for target in ["/old", "/direct", "/middle"] {
        let declared = site.url(target);
        let mut c = Context::from_html(
            &site.url("/about"),
            &format!("<link rel=canonical href='{target}'>"),
        );
        c.fetcher = fetcher(&site);
        let peer = c.fetch_url(&declared).unwrap();
        c.site_pages = Arc::new(vec![
            json!({"url":declared, "statusCode":peer.status, "redirectChain":peer.redirect_chain, "html":peer.html}),
            json!({"url":site.url("/direct"), "html":"<title>Direct</title>"}),
        ]);
        let results = group1::run_filtered(&c, &["crawl".into()]);
        let rule = |id: &str| results.iter().find(|r| r["ruleId"] == id).unwrap();
        let redirect = rule("crawl-canonical-redirect");
        let chain = rule("crawl-canonical-chain");
        assert_eq!(chain["details"]["canonical"], declared);
        assert_eq!(redirect["details"]["canonical"], declared);
        assert_eq!(rule("crawl-canonical-loop")["status"], "pass");
        if target == "/old" {
            assert_eq!(redirect["status"], "warn");
            let d = &redirect["details"];
            assert_eq!(d["statusCode"], 301);
            assert_eq!(d["chainLength"], 1);
            assert_eq!(d["finalUrl"], site.url("/about"));
            assert!(
                d["recommendation"]
                    .as_str()
                    .unwrap()
                    .contains(&site.url("/about"))
            );
        } else {
            assert_eq!(redirect["status"], "pass");
            assert_eq!(redirect["details"]["redirects"], false);
        }
        if target == "/middle" {
            assert_eq!(chain["status"], "warn");
            assert_eq!(chain["details"]["targetCanonical"], site.url("/direct"));
        } else {
            assert_eq!(chain["status"], "pass");
            assert_eq!(
                chain["message"],
                "No further canonical declaration was observed"
            );
        }
    }
}

#[test]
fn phase_two_link_occurrences_are_independent_of_order() {
    for reverse in [true, false] {
        let site = Server::new(move |r| match r.path.as_str() {
            "/robots.txt" => Response::new(404, ""),
            "/" => {
                let nav = "<nav><a href='/skip'>Skip</a><a href='/keep'>Also</a></nav>";
                let main = "<main><a href='/keep'>Read</a></main>";
                Response::html(if reverse {
                    format!("{nav}{main}")
                } else {
                    format!("{main}{nav}")
                })
            }
            _ => Response::html("Leaf"),
        });
        let result = crawl(
            &site,
            CrawlOptions {
                filter: UrlFilterOptions {
                    exclude_link_selectors: vec!["nav".into()],
                    ..Default::default()
                },
                ..crawl_options()
            },
        );
        assert_eq!(site.count("/skip"), 0);
        assert_eq!(site.count("/keep"), 1);
        assert_eq!(result.pages.len(), 2);
    }
}

#[test]
fn phase_two_unlinked_variants_preserve_scope_and_robots() {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let site = Server::new(|r| {
        match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /blocked/$"),
        "/" => Response::html(
            "<a href='/faq'>FAQ</a><a href='/blocked'>Blocked</a><a href='/other'>Other</a><a href='/redirect'>Redirect</a><a href='/challenge'>Challenge</a>",
        ),
        "/challenge" | "/challenge/" => Response::html(
            "<main>The same verification screen appears on both variants and should never count as a duplicate article.</main>",
        ).header("cf-mitigated", "challenge"),
        "/faq" | "/faq/" => Response::html(
            "<main>This primary text is shared by the two forms and is long enough to constitute substantial evidence.</main>",
        ),
        "/blocked/" => panic!("Disallowed variant requested"),
        "/redirect/" => Response::new(301, "").header("Location", "/redirect"),
        _ => Response::html(format!("<main>Distinct article for {}</main>", r.path)),
    }
    });
    let mut config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"check_slash_variants":true,"delay_ms":0,"per_host_delay_ms":0},"rules":{"enable":["technical-trailing-slash"]}}),
    );
    config["_runtime"]["network"] = serde_json::json!({"mode":"strict","allowedOrigins":[site.base],"allowHosts":[Url::parse(&site.base).unwrap().authority()]});
    let opts = AuditOptions {
        crawl: true,
        measure_cwv: false,
        save: false,
        discover_sitemaps: Some(false),
        ..AuditOptions::from_config(site.url("/"), &config).unwrap()
    };
    let result = engine::audit_configured(&opts, &config, Arc::default(), |_| {}).unwrap();
    let pairs = result["extras"]["slashVariants"].as_array().unwrap();
    for (path, state) in [
        ("/faq", "likely-duplicate"),
        ("/challenge", "unverified"),
        ("/blocked", "unverified"),
        ("/other", "different-content"),
        ("/redirect", "redirect-consolidation"),
    ] {
        assert!(pairs.iter().any(|pair|pair["withoutSlash"]["url"]==site.url(path) && pair["state"]==state),"{pairs:?}");
    }
    assert_eq!(site.count("/blocked/"), 0);
    assert_eq!(site.count("/faq/"), 1);
}

#[test]
fn phase_two_selected_agent_uses_visitor_baseline_and_reports_challenge() {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" if r
            .headers
            .get("user-agent")
            .is_some_and(|s| s.contains("Applebot")) =>
        {
            Response::html("<main>Verify you are human<div class=g-recaptcha></div></main>")
        }
        _ => Response::html("<main>Ordinary article</main>"),
    });
    let mut config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":{"compare_crawler_responses":true,"comparison_agents":["Applebot"],"delay_ms":0,"per_host_delay_ms":0},"rules":{"enable":["technical-trailing-slash"]}}),
    );
    config["_runtime"]["network"] = serde_json::json!({"mode":"strict","allowedOrigins":[site.base],"allowHosts":[Url::parse(&site.base).unwrap().authority()]});
    let opts = AuditOptions {
        crawl: true,
        measure_cwv: false,
        save: false,
        discover_sitemaps: Some(false),
        ..AuditOptions::from_config(site.url("/"), &config).unwrap()
    };
    let result = engine::audit_configured(&opts, &config, Arc::default(), |_| {}).unwrap();
    let sample = &result["extras"]["crawlerResponseComparison"]["pages"][0];
    assert_eq!(sample["browser"]["status"], 200, "{sample}");
    let rows = sample["crawlers"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["challengeScope"], "crawler-only", "{sample}");
    assert!(rows[0]["observed"]["hops"][0]["observedAt"].is_string());
    assert!(rows[0]["primaryTextDifference"].is_null());
}

fn phase_two_audit(site: &Server, crawler: serde_json::Value, rule: &str) -> serde_json::Value {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let mut config = config::merge_configs(
        &config::default_config(),
        &serde_json::json!({"crawler":crawler, "rules":{"enable":[rule]}}),
    );
    config["_runtime"]["network"] = serde_json::json!({"mode":"strict","allowedOrigins":[site.base],"allowHosts":[Url::parse(&site.base).unwrap().authority()]});
    let opts = AuditOptions {
        crawl: true,
        measure_cwv: false,
        save: false,
        discover_sitemaps: Some(false),
        ..AuditOptions::from_config(site.url("/"), &config).unwrap()
    };
    engine::audit_configured(&opts, &config, Arc::default(), |_| {}).unwrap()
}

fn fragment_row<'a>(result: &'a serde_json::Value, site: &Server) -> &'a serde_json::Value {
    result["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|cat| cat["results"].as_array().unwrap())
        .find(|r| {
            r["ruleId"] == "links-broken-fragment" && r["details"]["pageUrl"] == site.url("/")
        })
        .unwrap()
}

#[test]
fn fragment_links_follow_the_document_base_and_use_the_final_html_once() {
    let site = Server::new(|r| match r.path.as_str() {
        "/" => Response::html(
            "<base href='/docs/'><a href='old#ok'>Ok</a><a href='old#missing'>Missing</a>",
        ),
        "/docs/old" => Response::new(301, "").header("Location", "/docs/help"),
        "/docs/help" => Response::html("<h2 id='ok'>Ok</h2>"),
        _ => Response::new(404, ""),
    });
    let result = phase_two_audit(
        &site,
        serde_json::json!({"max_pages":5,"per_host_delay_ms":0,"delay_ms":0}),
        "links-broken-fragment",
    );
    let d = &fragment_row(&result, &site)["details"];
    assert_eq!(d["fragmentLinksChecked"], 2, "{d}");
    assert_eq!(d["brokenCount"], 1);
    assert_eq!(d["brokenLinks"][0]["originalHref"], "old#missing");
    assert_eq!(d["brokenLinks"][0]["destination"], site.url("/docs/help"));
    assert_eq!(site.count("/old"), 0);
    assert_eq!(site.count("/docs/old"), 1);
    assert_eq!(site.count("/docs/help"), 1);
}

#[test]
fn fragment_links_do_not_probe_blocked_unfetched_or_non_html_pages() {
    for budget in [1, 5] {
        let site = Server::new(|r| match r.path.as_str() {
            "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /hidden\n"),
            "/" => Response::html("<a href='/hidden#x'>Blocked</a><a href='/data#x'>Data</a>"),
            "/data" => Response::new(200, "plain text").header("Content-Type", "text/plain"),
            _ => Response::new(404, ""),
        });
        let result = phase_two_audit(
            &site,
            serde_json::json!({"max_pages":budget,"per_host_delay_ms":0,"delay_ms":0}),
            "links-broken-fragment",
        );
        let row = fragment_row(&result, &site);
        assert_eq!(row["status"], "not-measured", "{row}");
        assert_eq!(row["details"]["uncheckedCount"], 2);
        assert_eq!(row["details"]["fragmentLinksChecked"], 0);
        assert_eq!(site.count("/hidden"), 0);
        assert_eq!(site.count("/data"), usize::from(budget > 1));
    }
}

#[test]
fn phase_two_simulation_keeps_probes_within_the_worker_policy() {
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" => Response::html("<a href='/faq'>FAQ</a>"),
        _ => Response::html("<main>Answer</main>"),
    });
    let outcome = phase_two_audit(
        &site,
        serde_json::json!({
            "robots_simulation":{"origin":site.base,"authorized":true,"text":"User-agent: *\nDisallow: /faq/$"},
            "check_slash_variants":true,"compare_crawler_responses":true,"comparison_agents":["Applebot"],
            "delay_ms":0,"per_host_delay_ms":0
        }),
        "technical-trailing-slash",
    );
    assert_eq!(site.count("/faq/"), 0);
    assert_eq!(site.count("/faq"), 1);
    assert_eq!(
        outcome["extras"]["slashVariants"][0]["withSlash"]["reason"],
        "robots-simulation"
    );
    assert_eq!(
        outcome["extras"]["crawlerResponseComparison"]["skippedReason"],
        "robots-simulation"
    );
}

#[test]
fn phase_two_retry_after_on_a_redirect_stops_followups() {
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" if r
            .headers
            .get("user-agent")
            .is_some_and(|s| s.contains("Applebot")) =>
        {
            Response::new(302, "")
                .header("Location", "/later")
                .header("Retry-After", "30")
        }
        _ => Response::html("<main>Answer</main>"),
    });
    let outcome = phase_two_audit(
        &site,
        serde_json::json!({
            "compare_crawler_responses":true,"comparison_agents":["Applebot"],"delay_ms":0,"per_host_delay_ms":0
        }),
        "technical-trailing-slash",
    );
    let comparison = &outcome["extras"]["crawlerResponseComparison"];
    assert_eq!(comparison["skippedReason"], "host-rate-limited");
    assert_eq!(
        comparison["pages"][0]["crawlers"][0]["observed"]["hops"][0]["status"],
        302
    );
    assert_eq!(site.count("/later"), 0);
}

#[test]
#[ignore = "requires SONJOO_AMP_VALIDATOR and Node"]
fn phase_two_standalone_amp_survives_mixed_crawl_aggregation() {
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" => Response::html("<a href='/amp'>Story</a>"),
        _ => Response::html("<html amp><body>Invalid</body></html>"),
    });
    let outcome = phase_two_audit(
        &site,
        serde_json::json!({"delay_ms":0,"per_host_delay_ms":0}),
        "technical-amp-pairing",
    );
    let samples = &outcome["extras"]["ampValidation"];
    assert_eq!(samples["total"], 1, "{samples}");
    assert_eq!(samples["samples"][0]["status"], "FAIL");
    assert_eq!(samples["samples"][0]["url"], site.url("/amp"));
    assert!(samples["samples"][0]["diagnostics"][0]["line"].is_number());
}

#[test]
fn phase_two_content_and_http_deltas_are_specific_to_profile_and_path() {
    let site = Server::new(|r| {
        let agent = r
            .headers
            .get("user-agent")
            .map(String::as_str)
            .unwrap_or_default();
        match r.path.as_str() {
            "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
            "/" => Response::html("<main><a href='/services'>Services</a></main>"),
            "/services" if agent.contains("PerplexityBot") => Response::new(403, ""),
            "/services" if agent.contains("ClaudeBot") => {
                Response::new(302, "").header("Location", "/unavailable")
            }
            "/unavailable" => Response::new(503, ""),
            "/services" if agent.contains("Googlebot") => {
                Response::html("<main><h1>Plans</h1><p>$12</p><p>Extra keywords</p></main>")
            }
            "/services" if agent.contains("OAI-SearchBot") => {
                Response::html("<main><h1>Plans</h1></main>")
            }
            _ => Response::html(
                "<main><h2>Plans</h2><p>$12</p><time datetime='x'>Today</time></main>",
            ),
        }
    });
    let outcome = phase_two_audit(
        &site,
        serde_json::json!({
            "compare_crawler_responses":true,"comparison_agents":["PerplexityBot","ClaudeBot","Googlebot","OAI-SearchBot"],
            "delay_ms":0,"per_host_delay_ms":0
        }),
        "technical-trailing-slash",
    );
    let pages = &outcome["extras"]["crawlerResponseComparison"]["pages"];
    assert_eq!(pages[0]["url"], site.url("/"));
    assert!(
        pages[0]["crawlers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["differentHttpPath"] == false && row["primaryTextDifference"] == false)
    );
    assert_eq!(pages[1]["url"], site.url("/services"));
    let profile = |name| {
        pages[1]["crawlers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["crawler"].as_str() == Some(name))
            .unwrap()
    };
    assert_eq!(profile("PerplexityBot")["observed"]["status"], 403);
    let redirect = profile("ClaudeBot");
    assert_eq!(redirect["observed"]["hops"][0]["status"], 302);
    assert_eq!(redirect["observed"]["status"], 503);
    assert_eq!(redirect["observed"]["finalUrl"], site.url("/unavailable"));
    assert_eq!(redirect["contentState"], "redirect");
    assert_eq!(
        profile("Googlebot")["primaryTextChanges"]["addedExamples"],
        serde_json::json!(["Extra keywords"])
    );
    assert_eq!(
        profile("OAI-SearchBot")["primaryTextChanges"]["removedExamples"],
        serde_json::json!(["$12"])
    );
}

#[test]
fn phase_two_stored_exclusions_follow_captured_filters() {
    use sonjoo::{
        config,
        engine::{self, AuditOptions},
    };
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(404, ""),
        "/" => Response::html(
            "<nav><a href='/skip'>Skip</a></nav><footer><a href='/keep'>Keep</a></footer>",
        ),
        _ => Response::html("Leaf"),
    });
    let mut settings = config::default_config();
    settings["crawler"]["exclude_link_selectors"] = serde_json::json!(["nav"]);
    settings["rules"]["enable"] = serde_json::json!(["technical-trailing-slash"]);
    let opts = AuditOptions {
        url: site.url("/"),
        crawl: true,
        measure_cwv: false,
        discover_sitemaps: Some(false),
        ..Default::default()
    };
    let collected =
        engine::collect_pages_configured(&opts, &settings, Arc::default(), |_| {}).unwrap();
    settings["_runtime"]["storedAnalysis"] = true.into();
    settings["crawler"]["exclude_link_selectors"] = serde_json::json!(["footer"]);
    let result =
        engine::analyze_contexts_configured(&opts, &settings, collected, Arc::default(), |_| {})
            .unwrap();
    let evidence = &result["extras"]["linkExclusions"];
    assert_eq!(evidence["selectors"], serde_json::json!(["nav"]));
    assert_eq!(evidence["occurrences"], 1);
    assert_eq!(evidence["examples"][0]["target"], site.url("/skip"));
    assert_eq!(site.count("/skip"), 0);
}

#[test]
fn phase_two_exhausted_crawl_blocks_diagnostic_requests() {
    let site = Server::new(|r| match r.path.as_str() {
        "/robots.txt" => Response::new(200, "User-agent: *\nAllow: /"),
        "/" => Response::html("<a href='/faq'>FAQ</a><a href='/busy'>Busy</a>"),
        "/busy" => Response::new(429, "").header("Retry-After", "0"),
        _ => Response::html("FAQ"),
    });
    let result = phase_two_audit(
        &site,
        serde_json::json!({
            "check_slash_variants":true,"compare_crawler_responses":true,"comparison_agents":["Applebot"],
            "delay_ms":0,"per_host_delay_ms":0,"max_retry_after_ms":0,"concurrency":1
        }),
        "technical-trailing-slash",
    );
    let comparison = &result["extras"]["crawlerResponseComparison"];
    assert_eq!(comparison["skippedReason"], "host-rate-limited");
    assert_eq!(comparison["pages"], serde_json::json!([]));
    assert_eq!(
        result["extras"]["slashVariants"][0]["withSlash"]["reason"],
        "host-rate-limited"
    );
    assert_eq!(site.count("/faq/"), 0);
    assert_eq!(site.count("/faq"), 1);
}
