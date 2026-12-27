//! Chromium integration tests. Run explicitly with `--test browser_live -- --ignored`.
use serde_json::json;
use sonjoo::{
    browser::{BrowserOptions, BrowserSession, render},
    context::Fetcher,
};
use std::{
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn fixture() -> (Fixture, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/browser_sites.py");
    let child = Command::new("python3")
        .arg(script)
        .args(["--port", &port.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let f = Fixture(child);
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return (f, port);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("fixture server did not start")
}
fn save(name: &str, url: &str, r: &sonjoo::browser::BrowserResult) {
    if let Some(path) = std::env::var_os(name) {
        std::fs::write(path,serde_json::to_vec_pretty(&json!({"url":url,"html":r.html,"mobileHtml":r.mobile_html,"cwv":r.cwv,"probes":r.probes,"assets":r.assets,"coverage":r.coverage,"diagnostics":r.diagnostics})).unwrap()).unwrap();
    }
}
#[test]
#[ignore = "requires a Chromium executable"]
fn single_page_navigation_bounds_slow_resources_after_http_success() {
    let (_fixture, port) = fixture();
    let options = sonjoo::engine::AuditOptions {
        url: format!("http://127.0.0.1:{port}/slow-navigation"),
        timeout: 2000,
        measure_cwv: true,
        categories: vec!["js".into()],
        ..Default::default()
    };
    let mut started = None;
    let mut navigation = None;
    let mut timeout = None;
    sonjoo::engine::audit(&options, Arc::new(AtomicBool::new(false)), |update| {
        match update["activity"].as_str() {
            Some("Starting Chromium…") => started = Some(Instant::now()),
            Some("Loading the page and its resources in Chromium…") => {
                navigation = Some(Instant::now())
            }
            _ => {}
        }
        let details = &update["diagnostics"];
        if details["samples"]["browser"]["observed"]["timeoutPhase"] == "navigation" {
            assert_eq!(details["httpStatus"], 200);
            timeout = Some(Instant::now());
        }
    })
    .unwrap();
    let navigation = navigation.expect("Chromium navigation progress");
    assert!(started.unwrap() <= navigation);
    // Allow a second for cleanup, but not another full resource fetch.
    let elapsed = timeout.expect("navigation timeout after HTTP 200") - navigation;
    assert!(
        (Duration::from_secs(2)..Duration::from_secs(3)).contains(&elapsed),
        "{elapsed:?}"
    );
}

#[test]
#[ignore = "requires a Chromium executable"]
fn configured_rendering_blocks_resources_and_checks_readiness() {
    let (_fixture, port) = fixture();
    let url = url::Url::parse(&format!("http://127.0.0.1:{port}/render-controls")).unwrap();
    let audit = sonjoo::engine::AuditOptions {
        url: url.to_string(),
        crawl: true,
        discover_sitemaps: Some(false),
        max_pages: 1,
        measure_cwv: true,
        categories: vec!["js".into()],
        ..Default::default()
    };
    let mut config = sonjoo::config::default_config();
    config["crawler"]["rendering"] = json!({
        "timeout_ms": 10000,
        "ready_selector": "[data-ready]",
        "settle_ms": 150,
        "block_resources": ["image"]
    });
    let collected = sonjoo::engine::collect_pages_configured(
        &audit,
        &config,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    let [page] = collected.pages.as_slice() else {
        panic!("one page should be collected");
    };
    let rendered = page.rendered_html.as_deref().unwrap_or_else(|| {
        panic!(
            "Expected a complete render, got {:?}",
            page.render_diagnostics
        )
    });
    assert!(rendered.contains("Asynchronous content received"));
    assert!(rendered.contains("data-ready=\"true\""));
    assert!(rendered.contains("data-settled=\"true\""));
    assert!(page.cwv.is_none());
    assert!(page.coverage.is_none());
    let diagnostics = page.render_diagnostics.as_ref().unwrap();
    assert_eq!(diagnostics["captureState"], "complete");
    assert_eq!(diagnostics["readinessObserved"], true);
    assert_eq!(diagnostics["blockedRequestCount"], 1);
    assert_eq!(diagnostics["blockedRequests"][0]["resourceType"], "image");
    assert_eq!(
        diagnostics["blockedRequests"][0]["url"],
        url.join("/profile-blocked-image").unwrap().as_str()
    );
    let failed = diagnostics["failedRequests"].as_array().unwrap();
    assert!(failed.iter().any(|row| row["statusCode"] == 404
        && row["url"] == url.join("/profile-failed").unwrap().as_str()));
    assert!(
        failed
            .iter()
            .all(|row| row["url"] != diagnostics["blockedRequests"][0]["url"])
    );
    let target = url.join("/hits").unwrap();
    let hits = Fetcher::new(&target, 2000)
        .fetch(target.as_str())
        .unwrap()
        .html;
    assert!(!hits.contains("/profile-blocked-image"));
    assert_eq!(
        collected.crawl_snapshot.as_ref().unwrap()["renderingProfile"],
        diagnostics["renderingProfile"]
    );
    config["rules"]["enable"] = json!(["js-console-errors", "js-failed-requests"]);
    let report = sonjoo::engine::analyze_contexts_configured(
        &audit,
        &config,
        collected,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    let results = report["categoryResults"][0]["results"].as_array().unwrap();
    let rule = |id| results.iter().find(|row| row["ruleId"] == id).unwrap();
    let errors = rule("js-console-errors");
    assert_eq!(errors["status"], "fail");
    assert!(
        errors["details"]["pageErrors"][0]
            .as_str()
            .unwrap()
            .contains("fixture image load error")
    );
    assert_eq!(errors["scoringRole"], "unmeasured");
    assert!(errors["score"].is_null());
    assert_eq!(rule("js-failed-requests")["score"], 0);

    // Keep the same startup and navigation budget so this tests the missing selector.
    config["crawler"]["rendering"]["ready_selector"] = json!("#never-rendered");
    let collected = sonjoo::engine::collect_pages_configured(
        &audit,
        &config,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    let page = &collected.pages[0];
    assert!(page.rendered_html.is_none());
    assert!(page.cwv.is_none());
    let diagnostics = page.render_diagnostics.as_ref().unwrap();
    assert_eq!(diagnostics["captureState"], "timeout");
    let error = diagnostics["renderError"].as_str().unwrap();
    assert!(error.contains("readiness selector"), "{diagnostics}");
    assert_eq!(diagnostics["timeoutPhase"], "readiness");
    assert_eq!(diagnostics["blockedRequestCount"], 1);
}

#[test]
#[ignore = "requires a Chromium executable"]
fn crawl_deadline_bounds_in_flight_render_readiness() {
    let (_fixture, port) = fixture();
    let options = sonjoo::engine::AuditOptions {
        url: format!("http://127.0.0.1:{port}/render-controls"),
        crawl: true,
        discover_sitemaps: Some(false),
        max_pages: 1,
        max_duration: Some(6),
        measure_cwv: true,
        ..Default::default()
    };
    let mut config = sonjoo::config::default_config();
    config["crawler"]["rendering"] = json!({
        "timeout_ms": 20000,
        "ready_selector": "#never-rendered"
    });
    let start = Instant::now();
    let collected = sonjoo::engine::collect_pages_configured(
        &options,
        &config,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert!(start.elapsed() < Duration::from_secs(12));
    let [page] = collected.pages.as_slice() else {
        panic!("the HTTP page should be retained");
    };
    assert!(page.html.contains("Starting"));
    assert!(page.rendered_html.is_none());
    let diagnostics = page.render_diagnostics.as_ref().unwrap();
    assert_eq!(diagnostics["captureState"], "timeout");
    let error = diagnostics["renderError"].as_str().unwrap();
    assert!(error.contains("readiness selector"), "{diagnostics}");
    assert_eq!(diagnostics["timeoutPhase"], "readiness");
}
#[test]
#[ignore = "requires a Chromium executable"]
fn mobile_version_matches_navigation_script_and_subresource() {
    let (_fixture, port) = fixture();
    let url = url::Url::parse(&format!("http://127.0.0.1:{port}/version")).unwrap();
    let desktop = "CustomDesktop/1";
    let result = render(
        url.as_str(),
        &Fetcher::new(&url, 5000),
        &BrowserOptions {
            mobile: true,
            user_agent: Some(desktop.into()),
            ..BrowserOptions::default()
        },
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    let major = result.diagnostics["mobileBrowserMajor"].as_u64().unwrap();
    let mobile = result.mobile_html.unwrap();
    let ua = format!(
        "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 Chrome/{major}.0.0.0 Mobile Safari/537.36 Sonjoo/{}",
        env!("CARGO_PKG_VERSION")
    );
    assert!(mobile.contains(&format!("<h1>mobile-{major}</h1>")));
    assert!(result.html.contains("<h1>desktop</h1>"));
    for key in ["agent", "script", "resource"] {
        assert!(
            mobile.contains(&format!(r#"data-{key}="{ua}""#)),
            "{mobile}"
        );
        assert!(
            result.html.contains(&format!(r#"data-{key}="{desktop}""#)),
            "{}",
            result.html
        );
    }
}

#[test]
#[ignore = "requires a Chromium executable"]
fn actual_javascript_mobile_metrics_axe_and_coverage() {
    let (_f, p) = fixture();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/browser")).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&u, 3000).with_cancel(cancel.clone());
    let r = render(
        u.as_str(),
        &f,
        &BrowserOptions {
            timeout_ms: 5000,
            mobile: true,
            simulate_interaction: true,
            ..BrowserOptions::default()
        },
        cancel,
    )
    .unwrap();
    assert_eq!(r.status_code, 200);
    assert!(r.html.contains("Rendered JavaScript content"));
    assert!(r.html.contains("data-post=\"POST initialized\""));
    assert!(r.html.contains("data-worker=\"worker-running\""));
    assert!(r.html.contains("Desktop fixture"));
    assert!(r.mobile_html.as_ref().unwrap().contains("Mobile fixture"));
    for m in ["fcp", "lcp", "cls", "ttfb", "inp"] {
        assert!(r.cwv[m].is_number(), "{m}: {}", r.cwv);
    }
    assert_eq!(r.cwv["inpSynthetic"], true);
    let axe = &r.probes["axe"];
    let image = axe["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["id"] == "image-alt")
        .expect("missing alt evidence");
    assert_eq!(image["nodes"], 1);
    assert_eq!(image["targets"], json!(["img"]));
    assert!(
        axe["passes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == "html-has-lang")
    );
    assert!(axe["incomplete"].is_array());
    assert!(axe["inapplicable"].is_array());
    assert!(
        r.coverage.as_ref().unwrap()["css"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["url"].as_str().unwrap().ends_with("/style.css")
                && a["totalBytes"].as_u64().unwrap() > 0)
    );
    assert!(!r.probes["imageSizing"].as_array().unwrap().is_empty());
    assert!(
        r.coverage.as_ref().unwrap()["js"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["url"].as_str().unwrap().ends_with("/script.js"))
    );
    save("SONJOO_BROWSER_CAPTURE", u.as_str(), &r);
}
#[test]
#[ignore = "requires a Chromium executable"]
fn browser_cannot_escape_rust_guard_using_workers_frames_or_websockets() {
    let (_f, p) = fixture();
    let sentinel = TcpListener::bind("127.0.0.1:0").unwrap();
    sentinel.set_nonblocking(true).unwrap();
    let s = sentinel.local_addr().unwrap().port();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/attack?sentinel={s}")).unwrap();
    for transport in [
        Fetcher::new(&u, 1000),
        Fetcher::new(&u, 1000).with_network_mode("strict", vec![format!("127.0.0.1:{p}")]),
    ] {
        let c = Arc::new(AtomicBool::new(false));
        let f = transport.with_cancel(c.clone());
        let r = render(
            u.as_str(),
            &f,
            &BrowserOptions {
                timeout_ms: 5000,
                ..BrowserOptions::default()
            },
            c,
        )
        .unwrap();
        assert!(r.html.contains("Network isolation"));
        assert!(
            sentinel.accept().is_err(),
            "Private sentinel was reached by browser or Rust"
        );
        assert!(
            r.diagnostics["failedRequests"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["url"]
                    .as_str()
                    .is_some_and(|u| u.contains(&s.to_string())))
        );
    }
}
#[test]
#[ignore = "requires a Chromium executable"]
fn cancellation_kills_browser_and_returns_promptly() {
    let (_f, p) = fixture();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/slow")).unwrap();
    let c = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&u, 3000).with_cancel(c.clone());
    let stop = c.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Relaxed);
    });
    let start = Instant::now();
    let r = render(u.as_str(), &f, &BrowserOptions::default(), c);
    t.join().unwrap();
    assert!(r.unwrap_err().to_string().contains("aborted"));
    assert!(start.elapsed() < Duration::from_secs(5));
}
#[test]
#[ignore = "requires a Chromium executable"]
fn settling_keeps_paint_metrics_and_late_dom_only_changes() {
    let (_fixture, port) = fixture();
    let url = url::Url::parse(&format!("http://127.0.0.1:{port}/unchanged")).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let fetcher = Fetcher::new(&url, 5000).with_cancel(cancel.clone());
    let options = BrowserOptions::default();
    let browser = BrowserSession::new(&options, cancel.clone()).unwrap();
    let page = browser
        .render(url.as_str(), &fetcher, &options, cancel.clone())
        .unwrap();
    assert!(page.html.contains("Stable"));
    for metric in ["fcp", "lcp"] {
        assert!(page.cwv[metric].is_number(), "{}", page.cwv);
    }
    let late = browser
        .render(
            url.join("/late-dom").unwrap().as_str(),
            &fetcher,
            &options,
            cancel,
        )
        .unwrap();
    assert!(late.html.contains("Final result"), "{}", late.html);
}

#[test]
#[ignore = "requires a Chromium executable"]
fn three_parallel_pages_keep_contexts_isolated() {
    let (_f, p) = fixture();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/browser")).unwrap();
    let c = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&u, 5000).with_cancel(c.clone());
    let o = BrowserOptions {
        timeout_ms: 5000,
        ..BrowserOptions::default()
    };
    let browser = BrowserSession::new(&o, c.clone()).unwrap();
    let results = std::thread::scope(|scope| {
        let handles = (0..3)
            .map(|_| {
                let browser = &browser;
                let f = &f;
                let o = &o;
                let c = c.clone();
                let u = &u;
                scope.spawn(move || browser.render(u.as_str(), f, o, c))
            })
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    for r in results {
        let r = r.unwrap();
        assert!(r.html.contains("data-post=\"POST initialized\""));
        assert!(r.probes["axe"]["violations"].is_array());
        assert_eq!(
            r.assets
                .iter()
                .filter(|a| a["url"].as_str().unwrap().ends_with("/script.js"))
                .count(),
            1
        );
    }
}
#[test]
#[ignore = "requires a Chromium executable"]
fn redirected_assets_and_javascript_errors_match_observed_responses() {
    let (_f, p) = fixture();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/diagnostics")).unwrap();
    let c = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&u, 3000).with_cancel(c.clone());
    let r = render(
        u.as_str(),
        &f,
        &BrowserOptions {
            timeout_ms: 5000,
            mobile: true,
            simulate_interaction: true,
            ..BrowserOptions::default()
        },
        c,
    )
    .unwrap();
    let asset = r
        .assets
        .iter()
        .find(|a| a["url"].as_str().unwrap().ends_with("/resource-final.js"))
        .unwrap();
    assert_eq!(asset["redirectChain"].as_array().unwrap().len(), 1);
    assert_eq!(asset["redirectChain"][0]["statusCode"], 302);
    assert!(r.assets.iter().any(|a| a["statusCode"] == 302));
    assert!(
        r.diagnostics["pageErrors"]
            .as_array()
            .unwrap()
            .contains(&json!("fixture boom"))
    );
    assert!(
        r.diagnostics["failedRequests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["statusCode"] == 404)
    );
    save("SONJOO_BROWSER_REDIRECT_CAPTURE", u.as_str(), &r);
}
#[test]
#[ignore = "requires a Chromium executable"]
fn mobile_parity_rejects_browser_generated_documents() {
    let (_fixture, port) = fixture();
    let base = url::Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
    let options = BrowserOptions {
        mobile: true,
        ..Default::default()
    };
    let browser = BrowserSession::new(&options, Arc::default()).unwrap();
    let fetcher = Fetcher::new(&base, 5000);
    for path in ["desktop-json", "mobile-json", "mobile-empty"] {
        let url = base.join(path).unwrap();
        let result = browser
            .render(url.as_str(), &fetcher, &options, Arc::default())
            .unwrap();
        assert_eq!(result.status_code, 200);
        assert!(result.mobile_html.is_none(), "{path}");
        if path == "desktop-json" {
            assert_eq!(result.diagnostics["mobileCaptureState"], "ineligible");
        } else {
            assert!(result.html.contains("Desktop"));
            assert_eq!(result.diagnostics["mobileCaptureState"], "unusable");
        }
    }
}

#[test]
#[ignore = "requires a Chromium executable"]
fn mobile_failure_preserves_desktop_measurements() {
    let (_f, p) = fixture();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/mobile-failure")).unwrap();
    let c = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&u, 1000).with_cancel(c.clone());
    let r = render(
        u.as_str(),
        &f,
        &BrowserOptions {
            timeout_ms: 2000,
            mobile: true,
            ..BrowserOptions::default()
        },
        c,
    )
    .unwrap();
    assert!(r.html.contains("Desktop evidence remains available"));
    assert!(r.cwv["fcp"].is_number());
    assert!(r.probes["axe"]["violations"].is_array());
    assert!(r.mobile_html.is_none());
    assert!(r.diagnostics["mobileRenderError"].is_string());
}
#[test]
#[ignore = "requires a Chromium executable"]
fn redirect_and_multiple_response_cookies_initialize_the_page() {
    let (_f, p) = fixture();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/cookie-redirect")).unwrap();
    let c = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&u, 3000).with_cancel(c.clone());
    let r = render(
        u.as_str(),
        &f,
        &BrowserOptions {
            mobile: true,
            simulate_interaction: true,
            ..BrowserOptions::default()
        },
        c,
    )
    .unwrap();
    assert!(r.html.contains("Cookie authenticated initialization"));
    assert!(
        r.mobile_html
            .as_ref()
            .unwrap()
            .contains("Cookie authenticated initialization")
    );
    assert_eq!(
        r.assets
            .iter()
            .find(|a| a["url"].as_str().unwrap().ends_with("/cookie-boot"))
            .unwrap()["resourceType"],
        "fetch"
    );
    save("SONJOO_BROWSER_COOKIE_CAPTURE", u.as_str(), &r);
}
#[test]
#[ignore = "requires a Chromium executable"]
fn slow_render_is_inside_crawler_deadline_and_scheduler_slot() {
    use sonjoo::crawler::{CrawlOptions, crawl_with_renderer};
    let (_f, p) = fixture();
    let u = url::Url::parse(&format!("http://127.0.0.1:{p}/crawl-render")).unwrap();
    let c = Arc::new(AtomicBool::new(false));
    let f = Fetcher::new(&u, 3000).with_cancel(c.clone());
    let o = BrowserOptions::default();
    let browser = BrowserSession::new(&o, c.clone()).unwrap();
    let renderer = |url: &str, fetcher: &Fetcher| browser.render(url, fetcher, &o, c.clone());
    let r = crawl_with_renderer(
        u.as_str(),
        &CrawlOptions {
            max_pages: 3,
            concurrency: 1,
            respect_robots: false,
            deadline: Some(Instant::now() + Duration::from_secs(1)),
            ..CrawlOptions::default()
        },
        f,
        c.clone(),
        Some(&renderer),
        |_| {},
    )
    .unwrap();
    assert_eq!(r.pages.len(), 1);
    assert!(r.pages[0].rendered_html.is_some());
    assert_eq!(r.report["stoppedByDeadline"], true);
    assert_eq!(r.report["notFetched"].as_array().unwrap().len(), 2);
}

#[test]
#[ignore = "requires a Chromium executable"]
fn lcp_hints_use_the_observed_cover_instead_of_an_earlier_avatar() {
    use sonjoo::{context::Context, rules::group3};
    let (_fixture, port) = fixture();
    let url = url::Url::parse(&format!("http://127.0.0.1:{port}/lcp-cover")).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let fetcher = Fetcher::new(&url, 5000).with_cancel(cancel.clone());
    let rendered = render(url.as_str(), &fetcher, &BrowserOptions::default(), cancel).unwrap();
    let mut context = Context::from_html(url.as_str(), &rendered.html);
    let rule = |context: &Context| {
        group3::run_filtered(context, &["perf".into()])
            .into_iter()
            .find(|row| row["ruleId"] == "perf-lcp-hints")
            .unwrap()
    };
    let estimated = rule(&context);
    assert_eq!(estimated["advisory"], true);
    assert_eq!(estimated["details"]["source"], "html-estimate");
    context.cwv = Some(rendered.cwv);
    let observed = rule(&context);
    assert_eq!(
        observed["details"]["source"], "browser-observed",
        "{observed}"
    );
    assert_eq!(
        observed["details"]["candidate"]["src"],
        url.join("/article-cover.png").unwrap().as_str(),
        "{observed}"
    );
    assert_eq!(observed["status"], "pass", "{observed}");
}

#[test]
#[ignore = "requires a Chromium executable"]
fn frame_comparison_needs_a_bounded_matching_response() {
    let (_fixture, port) = fixture();
    let url = url::Url::parse(&format!("http://127.0.0.1:{port}/frame-evidence")).unwrap();
    let f =
        Fetcher::offline(&url, 3000).with_network_mode("strict", vec![format!("127.0.0.1:{port}")]);
    let result = render(url.as_str(), &f, &BrowserOptions::default(), Arc::default()).unwrap();
    let rows = &result.diagnostics["frameEvidence"]["frames"];
    let pair = &rows[0]["comparison"];
    assert_eq!(pair["provenance"], "response-and-rendered", "{rows}");
    assert_eq!(pair["responseTextSample"], "Initial");
    assert_eq!(pair["renderedTextSample"], "Updated");
    assert_eq!(pair["samplesEqual"], false);
    for i in [1, 2] {
        assert_eq!(rows[i]["provenance"], "rendered-only");
        assert!(rows[i].get("comparison").is_none());
    }
    assert_eq!(rows[3]["comparison"]["samplesEqual"], true);
    assert_eq!(rows[4]["provenance"], "unmeasured");
    assert!(rows[4].get("comparison").is_none());
}

#[test]
#[ignore = "requires a Chromium executable"]
fn mobile_coverage_across_forty_pages() {
    use sonjoo::engine::{AuditOptions, audit_configured};
    let (_fixture, port) = fixture();
    let mut config = sonjoo::config::default_config();
    config["crawler"]["rendering"] = json!({"settle_ms": 0});
    config["crawler"]["per_host_delay_ms"] = json!(0);
    config["crawler"]["delay_ms"] = json!(0);
    for (budget, expected) in [
        (None, 0),
        (Some("25"), 25),
        (Some("30"), 30),
        (Some("all"), 40),
    ] {
        let options = AuditOptions {
            url: format!("http://127.0.0.1:{port}/parity/1"),
            crawl: true,
            max_pages: 40,
            concurrency: 4,
            measure_cwv: true,
            discover_sitemaps: Some(false),
            mobile: budget.is_some(),
            mobile_budget: budget
                .filter(|s| *s != "25")
                .map(|s| s.parse().unwrap())
                .unwrap_or_default(),
            categories: vec!["mobile".into()],
            save: false,
            ..Default::default()
        };
        let report = if expected == 30 {
            use sonjoo::{crawl_store::CrawlJournal, engine};
            let dir = tempfile::tempdir().unwrap();
            let root = Some(dir.path());
            let job = CrawlJournal::create(root, &options, &config).unwrap();
            let id = job.id().to_owned();
            let cancel = Arc::new(AtomicBool::new(false));
            let partial = engine::collect_pages_with_journal(
                &options,
                &config,
                cancel.clone(),
                Some(&job),
                |event| {
                    if event["crawl"]["crawled"] == 26 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                },
            );
            assert!(cancel.load(Ordering::Relaxed) && partial.is_err());
            drop(job);
            let job = CrawlJournal::resume(root, &id).unwrap();
            let (saved, config) = job.profile().unwrap();
            let collected = engine::collect_pages_with_journal(
                &saved,
                &config,
                Arc::default(),
                Some(&job),
                |_| {},
            )
            .unwrap();
            engine::analyze_contexts_configured(&saved, &config, collected, Arc::default(), |_| {})
                .unwrap()
        } else {
            audit_configured(&options, &config, Arc::default(), |_| {}).unwrap()
        };
        let coverage = &report["coverage"]["mobile"];
        eprintln!("{budget:?}: {coverage}");
        assert_eq!(coverage["eligible"], 40);
        assert_eq!(coverage["attempted"], expected);
        assert_eq!(coverage["failed"], i32::from(options.mobile));
        assert_eq!(coverage["usable"], expected - i32::from(options.mobile));
        assert_eq!(coverage["skipped"], 40 - expected);
        assert_eq!(
            coverage["skippedByReason"][if options.mobile { "budget" } else { "disabled" }],
            40 - expected
        );
        let canonical: Vec<_> = report["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|category| category["results"].as_array().unwrap())
            .filter(|row| row["ruleId"] == "mobile-parity-canonical")
            .collect();
        assert_eq!(canonical.len(), 40);
        let status = |path: &str| {
            canonical
                .iter()
                .find(|row| row["details"]["pageUrl"].as_str().unwrap().ends_with(path))
                .unwrap()["status"]
                .as_str()
                .unwrap()
        };
        assert_eq!(status("/parity/3"), "not-measured");
        assert_eq!(
            status("/parity/28"),
            if expected >= 28 {
                "fail"
            } else {
                "not-measured"
            }
        );
        assert_eq!(
            canonical
                .iter()
                .filter(|row| row["status"] == "fail")
                .count(),
            usize::from(expected >= 28)
        );
    }
}
