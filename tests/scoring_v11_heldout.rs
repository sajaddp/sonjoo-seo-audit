//! Independent scoring checks with deterministic, pre-captured documents.
#[allow(dead_code)]
mod network_support;

use network_support::{Response, Server};
use serde_json::{Value, json};
use sonjoo::{
    config::{default_config, result_gate},
    context::Context,
    engine::{AuditOptions, Collected, analyze_contexts_configured, audit_configured},
    reports::{self, agent::read_summary},
    storage::Store,
};
use std::sync::Arc;

const ENTRY: &str = "https://example.test/";
const HOURS: &str = "https://example.test/hours";
const SIGN_IN: &str = "https://example.test/account/sign-in";

const CORE_SECURITY: &[&str] = &[
    "core-title-present",
    "core-description-present",
    "security-x-content-type-options",
    "security-x-frame-options",
];

fn page(url: &str, description: bool, head: &str, body: &str) -> Context {
    let description = if description {
        "<meta name='description' content='Evening ferry departure times and last boarding details'>"
    } else {
        ""
    };
    document(
        url,
        &format!(
            "<!doctype html><html lang='en'><head><title>Evening ferry schedule</title>\
             {description}{head}</head><body><main>{body}</main></body></html>"
        ),
    )
}

fn document(url: &str, html: &str) -> Context {
    let mut context = Context::from_html(url, html);
    context.robots_txt = Some("User-agent: *\nDisallow:".into());
    context
        .headers
        .insert("content-type".into(), "text/html".into());
    context
        .headers
        .insert("x-content-type-options".into(), "nosniff".into());
    context
        .headers
        .insert("x-frame-options".into(), "DENY".into());
    context
}

fn audit(pages: Vec<Context>, rules: &[&str], render: bool) -> (Value, Value) {
    let mut config = default_config();
    config["rules"]["enable"] = json!(rules);
    (analyze(ENTRY, pages, render, &config), config)
}

fn analyze(entry: &str, pages: Vec<Context>, render: bool, config: &Value) -> Value {
    let options = AuditOptions {
        url: entry.into(),
        crawl: pages.len() > 1,
        measure_cwv: render,
        ..AuditOptions::default()
    };
    let collected = Collected {
        attempted: pages.len(),
        pages,
        ..Collected::default()
    };
    let report =
        analyze_contexts_configured(&options, config, collected, Arc::default(), |_| {}).unwrap();
    assert_eq!(report["run"]["scoringVersion"], 11);
    report
}

fn category<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["categoryId"] == id)
        .unwrap()
}

fn row<'a>(report: &'a Value, category_id: &str, rule: &str, url: &str) -> &'a Value {
    category(report, category_id)["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["ruleId"] == rule && row["details"]["pageUrl"] == url)
        .unwrap()
}

fn near(observed: &Value, expected: f64) {
    let measured = observed
        .as_f64()
        .unwrap_or_else(|| panic!("expected number, got {observed}"));
    assert!(
        (measured - expected).abs() < 1e-10,
        "expected {expected}, got {measured}"
    );
}

#[test]
fn capped_crawl_discloses_the_frontier_and_keeps_captured_evidence_usable() {
    let server = Server::new(|request| {
        let path = request.path.as_str();
        if path == "/robots.txt" {
            return Response::new(200, "User-agent: *\nAllow: /\n")
                .header("Content-Type", "text/plain");
        }
        let page = if path == "/" {
            0
        } else if let Some(page) = path.strip_prefix("/article/").and_then(|n| n.parse().ok()) {
            page
        } else {
            return Response::new(404, "Missing");
        };
        let robots = if page == 1 {
            "<meta name='robots' content='noindex'>"
        } else {
            ""
        };
        let links = if page == 0 {
            (1..=13)
                .map(|id| format!("<a href='/article/{id}'>Article {id}</a>"))
                .collect()
        } else {
            "<a href='/'>Home</a>".to_owned()
        };
        Response::html(format!(
            "<!doctype html><html lang='en'><head><meta charset='utf-8'>\
             <title>Reference page {page}</title><meta name='description' content='Reference page {page}'>\
             <meta name='viewport' content='width=device-width, initial-scale=1'>{robots}</head>\
             <body><main><h1>Reference page {page}</h1>{links}</main></body></html>"
        ))
        .header("X-Content-Type-Options", "nosniff")
        .header("X-Frame-Options", "DENY")
    });
    let mut config = default_config();
    config["crawler"]["delay_ms"] = json!(0);
    config["crawler"]["per_host_delay_ms"] = json!(0);
    config["external_links"]["enabled"] = json!(false);
    let report = audit_configured(
        &AuditOptions {
            url: server.url("/"),
            crawl: true,
            max_pages: 10,
            measure_cwv: false,
            discover_sitemaps: Some(false),
            concurrency: 1,
            ..Default::default()
        },
        &config,
        Arc::default(),
        |_| {},
    )
    .unwrap();
    assert_eq!(report["completionState"], "completed");
    assert_eq!(report["coverage"]["attempted"], 10);
    assert_eq!(report["coverage"]["measured"], 10);
    assert_eq!(report["ruleCoverage"]["selectedRules"], 402);
    let categories = report["categoryResults"].as_array().unwrap();
    assert_eq!(categories.len(), 20);
    assert_eq!(
        categories
            .iter()
            .map(|cat| cat["results"].as_array().unwrap().len())
            .sum::<usize>(),
        10 * 402
    );
    let reliability = &report["scoreReliability"];
    assert_eq!(reliability["crawlScopeLimited"], true);
    assert_eq!(reliability["unknownApplicabilityPages"], 1);
    assert_eq!(reliability["state"], "incomplete");
    assert_ne!(report["scoreHeadlineAvailable"], false);
    let score = report["overallScoreExact"].as_f64().unwrap();
    assert!(
        (reliability["lowerBound"].as_f64().unwrap()..=reliability["upperBound"].as_f64().unwrap())
            .contains(&score)
    );
    assert_eq!(result_gate(&report, &config, Some(1.), None)["exitCode"], 1);
    for format in ["console", "markdown", "html"] {
        assert!(
            reports::render(&report, format)
                .unwrap()
                .contains("Coverage is limited to the recorded crawl"),
            "{format}"
        );
    }
    let xml = reports::render(&report, "llm").unwrap();
    assert!(xml.contains(" crawlScopeLimited=\"true\""));
    assert!(xml.contains(" coverage=\"Partial\""));
    let payload = serde_json::to_vec(&report).unwrap();
    let compact = read_summary(payload.as_slice()).unwrap();
    assert_eq!(compact["crawlScopeLimited"], true);
    assert_eq!(compact["scoreState"], "provisional");
    assert!(compact["score"].is_null());
    near(&compact["provisionalScore"], score);
    assert_eq!(compact["schemaVersion"], 3);
}

fn make_arithmetic_fixture(entry_description: bool, hours_description: bool) -> Vec<Context> {
    let mut entry = page(
        ENTRY,
        entry_description,
        "",
        "<h1>Evening ferry schedule</h1>",
    );
    entry.headers.insert(
        "x-frame-options".into(),
        "ALLOW-FROM https://example.test".into(),
    );
    let mut hours = page(HOURS, hours_description, "", "<h1>Boarding hours</h1>");
    hours.headers.remove("x-content-type-options");
    vec![entry, hours]
}

#[test]
fn compact_page_progress_preserves_report_and_verbose_events() {
    let run = |compact| {
        let mut config = default_config();
        config["rules"]["enable"] = json!(CORE_SECURITY);
        config["_runtime"]["cliProgress"] = json!(true);
        if compact {
            config["_runtime"]["compactPageProgress"] = json!(true);
        }
        let pages = make_arithmetic_fixture(false, true);
        let collected = Collected {
            attempted: pages.len(),
            pages,
            ..Collected::default()
        };
        let opts = AuditOptions {
            url: ENTRY.into(),
            crawl: true,
            ..AuditOptions::default()
        };
        let mut events = Vec::new();
        let mut report =
            analyze_contexts_configured(&opts, &config, collected, Arc::default(), |event| {
                events.push(event);
            })
            .unwrap();
        report.as_object_mut().unwrap().remove("timestamp");
        report["gate"] = result_gate(&report, &config, Some(70.0), None);
        (report, events)
    };
    let (full_report, full_events) = run(false);
    let (compact_report, compact_events) = run(true);
    assert_eq!(compact_report, full_report);
    let snapshots = |events: &[Value]| {
        events
            .iter()
            .filter(|event| {
                event["phase"] == "auditing"
                    && event["pages"]["completed"].as_u64().unwrap_or(0) > 0
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    let full = snapshots(&full_events);
    let compact = snapshots(&compact_events);
    assert_eq!(full.len(), 2);
    assert_eq!(compact.len(), full.len());
    for (mut rich, mut thin) in full.into_iter().zip(compact) {
        assert!(rich["categories"][0]["outcomes"].is_object());
        assert_eq!(
            rich["recentRules"].as_array().unwrap().len(),
            CORE_SECURITY.len()
        );
        assert!(rich["lastPageAt"].is_string());
        assert!(thin["lastPageAt"].is_string());
        thin.as_object_mut().unwrap().remove("lastPageAt");
        let fields = rich.as_object_mut().unwrap();
        for field in ["categories", "recentRules"] {
            assert!(thin.get(field).is_none());
            fields.remove(field);
        }
        fields.remove("lastPageAt");
        assert_eq!(thin, rich);
    }
    let verbose = |events: Vec<Value>| {
        events
            .into_iter()
            .filter(|event| event["event"].is_string())
            .collect::<Vec<_>>()
    };
    let full_verbose = verbose(full_events);
    assert_eq!(
        full_verbose
            .iter()
            .filter(|event| event["event"] == "rule-complete")
            .count(),
        8
    );
    assert_eq!(verbose(compact_events), full_verbose);
}

#[test]
fn two_stage_arithmetic_penalizes_prevalence_and_rewards_a_verified_repair() {
    let (observed, config) = audit(make_arithmetic_fixture(false, true), CORE_SECURITY, false);
    // Core averages a perfect title (weight 7) and a half-complete description
    // (weight 3), giving 85. Security averages 75 (framing) and 50 (MIME).
    // The category weights 14 and 3 give (85×14 + 62.5×3)/17 overall.
    near(&category(&observed, "core")["scoreExact"], 85.0);
    near(&category(&observed, "security")["scoreExact"], 62.5);
    near(&observed["overallScoreExact"], 1377.5 / 17.0);
    assert_eq!(observed["overallScore"], 81);
    let warning = row(&observed, "security", "security-x-frame-options", ENTRY);
    assert_eq!(warning["status"], "warn");
    assert_eq!(warning["score"], 50);
    assert_eq!(observed["scoreReliability"]["state"], "incomplete");
    assert_eq!(
        result_gate(&observed, &config, Some(70.0), None)["exitCode"],
        1
    );

    let (repaired, _) = audit(make_arithmetic_fixture(true, true), CORE_SECURITY, false);
    let (more_missing, _) = audit(make_arithmetic_fixture(false, false), CORE_SECURITY, false);
    near(&repaired["overallScoreExact"], 1587.5 / 17.0);
    near(&more_missing["overallScoreExact"], 1167.5 / 17.0);
    let gain = repaired["overallScoreExact"].as_f64().unwrap()
        - observed["overallScoreExact"].as_f64().unwrap();
    near(&json!(gain), 210.0 / 17.0);
}

#[test]
fn one_site_criteria_keep_their_weight_when_page_count_grows() {
    let server = Server::new(|request| {
        if request.path == "/robots.txt" {
            Response::new(200, "Disallow: /staff/\n").header("Content-Type", "text/plain")
        } else {
            Response::new(404, "No fixture resource")
        }
    });
    let entry = server.url("/");
    let mut config = default_config();
    config["_runtime"]["network"]["allowedOrigins"] = json!([server.base]);
    config["rules"]["enable"] = json!(["technical-robots-txt-valid", "technical-bad-content-type"]);
    let documents = |count| {
        (0..count)
            .map(|index| {
                let url = if index == 0 {
                    entry.clone()
                } else {
                    server.url(&format!("/stops/{index}"))
                };
                let mut context = page(&url, true, "", "<h1>Ferry stop</h1>");
                // This policy is malformed once per origin. Every HTML page
                // in the fixture has a correctly declared media type.
                context.robots_txt = Some("Disallow: /staff/".into());
                context
            })
            .collect()
    };
    let one = analyze(&entry, documents(1), false, &config);
    let nine = analyze(&entry, documents(9), false, &config);
    assert_eq!(
        server.count("/robots.txt"),
        0,
        "reuse captured robots policy"
    );
    for report in [&one, &nine] {
        // Document type is weight 7 and robots syntax is weight 3.
        near(&category(report, "technical")["scoreExact"], 70.0);
        near(&report["overallScoreExact"], 70.0);
    }
}

#[test]
fn conflicting_canonical_rules_share_one_penalty() {
    let two_canonicals = "<link rel='canonical' href='https://example.test/'>\
        <link rel='canonical' href='https://example.test/hours'>";
    let mut entry = page(ENTRY, true, two_canonicals, "<h1>Timetable</h1>");
    entry.headers.insert(
        "link".into(),
        "<https://example.test/reference>; rel=canonical".into(),
    );
    let rules = [
        "core-title-present",
        "core-canonical-valid",
        "core-canonical-multiple",
        "core-canonical-conflicting",
    ];
    let (conflicting, _) = audit(vec![entry], &rules, false);
    for id in ["core-canonical-multiple", "core-canonical-conflicting"] {
        assert_eq!(row(&conflicting, "core", id, ENTRY)["status"], "fail");
    }
    // Both failures are visible. Only the canonical criterion's weight 7 is
    // charged, alongside the healthy title criterion's weight 7.
    near(&conflicting["overallScoreExact"], 50.0);
    let (absent, _) = audit(
        vec![page(ENTRY, true, "", "<h1>Timetable</h1>")],
        &rules,
        false,
    );
    near(&absent["overallScoreExact"], 100.0);
    assert!(row(&absent, "core", "core-canonical-valid", ENTRY)["score"].is_null());
}

#[test]
fn requested_entry_without_sitemap_can_be_blocked_and_other_intent_can_be_unknown() {
    let noindex = "<meta name='robots' content='noindex'>";
    let rules = [
        "core-title-present",
        "core-description-present",
        "core-robots-meta",
    ];
    let (blocked, _) = audit(
        vec![page(ENTRY, true, noindex, "<h1>Timetable</h1>")],
        &rules,
        false,
    );
    assert_eq!(blocked["scoreReliability"]["blockedBy"]["noindex"], 1);
    assert!(
        blocked["overallScoreExact"]
            .as_f64()
            .is_some_and(|score| score <= 49.0)
    );
    let guard = &blocked["scoreCap"]["caps"][0];
    assert_eq!(guard["ceiling"], 49);
    assert!(guard["id"].as_str().is_some_and(|id| !id.is_empty()));
    let text = reports::render(&blocked, "llm").unwrap();
    let root = text.split_once('>').unwrap().0;
    assert!(root.contains(" health=\"Critical\""), "{root}");
    assert!(text.contains("<blocker>The intended public entry page declares noindex.</blocker>"));
    assert!(!text.contains(" ceiling=\""));

    let (selected_without_access_rule, _) = audit(
        vec![page(ENTRY, true, noindex, "<h1>Timetable</h1>")],
        &["core-title-present"],
        false,
    );
    assert_eq!(
        selected_without_access_rule["scoreReliability"]["blockedBy"]["noindex"],
        1
    );
    assert_eq!(
        selected_without_access_rule["scoreCap"]["caps"][0]["ceiling"],
        49
    );

    let (unknown, _) = audit(
        vec![
            page(ENTRY, true, "", "<h1>Timetable</h1>"),
            page(HOURS, true, noindex, "<h1>Operating hours</h1>"),
        ],
        &rules,
        false,
    );
    assert_eq!(unknown["scoreReliability"]["unknownApplicabilityPages"], 1);
    assert_eq!(unknown["scoreReliability"]["blockedPages"], 0);
    assert_ne!(unknown["scoreReliability"]["state"], "measured");
    let text = reports::render(&unknown, "llm").unwrap();
    let root = text.split_once('>').unwrap().0;
    assert!(root.contains(" coverage=\"Partial\""), "{root}");
    assert!(!root.contains(" health=\"Healthy\""), "{root}");
    assert!(!root.contains(" grade=\""), "{root}");

    let (intentional, _) = audit(
        vec![
            page(ENTRY, true, "", "<h1>Timetable</h1>"),
            page(
                SIGN_IN,
                true,
                noindex,
                "<h1>Sign in</h1><form action='/account/sign-in' method='post'><label>\
                 Password <input name='password' type='password'></label><button>Sign in</button></form>",
            ),
        ],
        &rules,
        false,
    );
    assert_eq!(intentional["scoreReliability"]["notApplicablePages"], 1);
    assert_eq!(intentional["scoreReliability"]["blockedPages"], 0);
    near(&intentional["overallScoreExact"], 100.0);
}

#[test]
fn blocking_a_readable_public_page_does_not_remove_its_verified_defects() {
    let run = |noindex| {
        let robots = if noindex {
            "<meta name='robots' content='noindex'>"
        } else {
            ""
        };
        let mut defective = document(
            HOURS,
            &format!(
                "<!doctype html><html lang='en'><head>{robots}<script type='application/ld+json'>\
                 {{invalid-json}}</script></head><body><main><h1>Boarding hours</h1></main></body></html>"
            ),
        );
        defective.headers.remove("x-content-type-options");
        defective.sitemap_urls = Arc::new(vec![HOURS.into()]);
        audit(
            vec![page(ENTRY, true, "", "<h1>Timetable</h1>"), defective],
            &[
                "core-title-present",
                "core-robots-meta",
                "security-x-content-type-options",
                "schema-valid",
            ],
            false,
        )
        .0
    };
    let before = run(false);
    let blocked = run(true);
    // Schema is eligible and received zero, so its weight 4 remains in 21.
    let measured_quality = (50.0 * 14.0 + 50.0 * 3.0) / 21.0;
    near(&before["overallScoreExact"], measured_quality);
    assert_eq!(blocked["scoreReliability"]["blockedBy"]["noindex"], 1);
    // Removing the defective page's measured evidence would inflate the score
    // to the prevalence ceiling of 50. Keeping it retains measured quality.
    near(&blocked["scoreCap"]["caps"][0]["ceiling"], 50.0);
    near(&blocked["overallScoreExact"], measured_quality);
}

#[test]
fn requested_browser_measurement_and_diagnostic_scope_cannot_clear_numeric_gate() {
    let mut entry = page(ENTRY, true, "", "<h1>Timetable</h1>");
    entry.render_diagnostics = Some(json!({"renderError":"Deterministic capture failure"}));
    let (missing, config) = audit(vec![entry], &["js-rendered-title"], true);
    assert_eq!(missing["scoreReliability"]["state"], "unavailable");
    assert!(missing["overallScoreExact"].is_null());
    assert_eq!(
        result_gate(&missing, &config, Some(70.0), None)["exitCode"],
        1
    );

    let (partial, config) = audit(
        vec![page(ENTRY, true, "", "<h1>Timetable</h1>")],
        &["core-description-present", "js-rendered-title"],
        true,
    );
    assert_eq!(partial["scoreReliability"]["state"], "incomplete");
    near(&partial["overallScoreExact"], 100.0);
    assert!(row(&partial, "js", "js-rendered-title", ENTRY)["score"].is_null());
    let llm = reports::render(&partial, "llm").unwrap();
    let root = llm.split_once('>').unwrap().0;
    assert!(root.contains("coverage=\"Partial\""), "{root}");
    assert!(
        !root.contains(" score=") && !root.contains(" grade="),
        "{root}"
    );
    assert_eq!(
        result_gate(&partial, &config, Some(70.0), None)["exitCode"],
        1
    );

    let (diagnostic, config) = audit(
        vec![page(
            ENTRY,
            true,
            "",
            "<h1>Trip time calculator</h1><button>Calculate</button>",
        )],
        &["content-word-count"],
        false,
    );
    assert_eq!(
        row(&diagnostic, "content", "content-word-count", ENTRY)["scoringRole"],
        "diagnostic"
    );
    assert!(diagnostic["overallScore"].is_null());
    assert_eq!(
        result_gate(&diagnostic, &config, Some(70.0), None)["exitCode"],
        1
    );
}

#[test]
fn browser_error_document_cannot_verify_a_title_or_establish_noindex() {
    let mut entry = page(ENTRY, true, "", "<h1>Timetable</h1>");
    entry.rendered_html = Some(
        "<!doctype html><html><head><title>Page unavailable</title>\
         <meta name='robots' content='noindex'></head><body>Unavailable</body></html>"
            .into(),
    );
    entry.render_diagnostics = Some(json!({"documentStatus":404,"documentUrl":ENTRY}));
    let (report, _) = audit(
        vec![entry],
        &[
            "core-title-present",
            "core-robots-meta",
            "js-rendered-title",
            "js-noindex-mismatch",
        ],
        true,
    );
    let source = row(&report, "core", "core-title-present", ENTRY);
    assert_eq!(source["score"], 100);
    assert!(row(&report, "js", "js-rendered-title", ENTRY)["score"].is_null());
    assert_eq!(report["scoreReliability"]["state"], "incomplete");
    assert_eq!(report["scoreReliability"]["blockedPages"], 0);
    assert!(report["scoreCap"].is_null());
}

#[test]
fn numeric_gate_uses_unrounded_evidence() {
    let config = default_config();
    let adjusted = json!({
        "overallScore":70, "overallScoreExact":69.99,
        "scoreReliability":{"state":"measured"},
        "run":{"scoringVersion":11,"scoringRulesSelected":true},
    });
    assert_eq!(
        result_gate(&adjusted, &config, Some(70.0), None)["exitCode"],
        1
    );
}

#[test]
fn historical_v10_values_and_findings_survive_the_model_boundary() {
    let prior = json!({
        "url":ENTRY,"timestamp":"2026-01-30T12:00:00.000Z","overallScore":100,"crawledPages":1,
        "completionState":"completed", "coverage":{"pages":[ENTRY],"detail":"per-page","measured":1},
        "run":{"scoringVersion":10,"crawl":false},
        "scoreReliability":{"state":"incomplete","measuredPages":1,"notApplicablePages":0},
        "scoringCategoryWeights":{"core":1},
        "categoryResults":[{"categoryId":"core","score":100,"passCount":1,"results":[
            {"ruleId":"core-title-present","status":"pass","score":100,"weight":2,
                "scoringRole":"measured","message":"Recorded title","details":{"pageUrl":ENTRY,"title":"Ferry timetable"}},
            {"ruleId":"core-description-present","status":"fail","score":null,"weight":0,
                "scoringRole":"diagnostic","message":"Recorded missing description","details":{"pageUrl":ENTRY,"found":false}}
        ]}],
    });
    let (current, _) = audit(
        vec![page(ENTRY, false, "", "<h1>Timetable</h1>")],
        CORE_SECURITY,
        false,
    );
    let directory = tempfile::tempdir().unwrap();
    let store = Store::at(directory.path().join("audits.db")).unwrap();
    let prior_id = store.save(&prior, "cli").unwrap();

    let mut later_v10 = prior.clone();
    later_v10["timestamp"] = json!("2026-01-31T12:00:00.000Z");
    later_v10["overallScore"] = json!(75);
    later_v10["categoryResults"][0]["score"] = json!(75);
    later_v10["scoreReliability"]["state"] = json!("measured");
    let later_id = store.save(&later_v10, "cli").unwrap();
    let historical_comparison = store.compare(&later_id, Some(&prior_id)).unwrap();
    assert_eq!(historical_comparison["scoringModelChanged"], false);
    assert!(historical_comparison["scoreDelta"].is_null());
    assert!(historical_comparison["categoryDeltas"][0]["delta"].is_null());

    let current_id = store.save(&current, "cli").unwrap();
    assert_eq!(store.raw(&prior_id).unwrap(), prior);
    let comparison = store.compare(&current_id, Some(&prior_id)).unwrap();
    assert_eq!(comparison["previous"]["scoringVersion"], 10);
    assert_eq!(comparison["current"]["scoringVersion"], 11);
    assert_eq!(comparison["scoringModelChanged"], true);
    assert!(comparison["scoreDelta"].is_null());
    assert!(
        comparison["categoryDeltas"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["delta"].is_null())
    );
}

#[test]
fn browser_coverage_is_independent_of_tls_and_survives_reopening() {
    for (url, tls) in [
        ("http://example.test/", "not-applicable"),
        (ENTRY, "could-not-verify"),
    ] {
        let rules = &["js-rendered-title", "security-ssl-expiry"];
        let home = || page(url, true, "", "<h1>Home</h1>");
        let (disabled, _) = audit(vec![home()], rules, false);
        assert_eq!(disabled["coverage"]["browser"]["state"], "disabled");
        let rendered = || {
            let mut entry = home();
            entry.rendered_html = Some(entry.html.clone());
            entry
        };
        let (complete, _) = audit(vec![rendered()], rules, true);
        assert_eq!(complete["coverage"]["browser"]["state"], "complete");
        assert!(complete["coverage"]["browser"]["notice"].is_null());
        let mut gone = page(&format!("{url}removed"), true, "", "<h1>Gone</h1>");
        gone.status = 410;
        gone.rendered_html = Some(gone.html.clone());
        let (errors, _) = audit(vec![rendered(), gone], rules, true);
        let notice = errors["coverage"]["browser"]["notice"].as_str().unwrap();
        assert!(notice.contains("non-2xx") && !notice.contains("retry"));
        let mut failed = page(&format!("{url}other"), true, "", "<h1>Other</h1>");
        failed.render_diagnostics =
            Some(json!({"captureState":"timeout","renderError":"timeout: fixture"}));
        let (partial, _) = audit(vec![rendered(), failed], rules, true);
        let browser = &partial["coverage"]["browser"];
        assert_eq!(browser["state"], "partial");
        assert_eq!(browser["attempted"], 2);
        assert_eq!(browser["measured"], 1);
        assert_eq!(
            row(&partial, "security", "security-ssl-expiry", url)["reason"],
            tls
        );
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().join("audits.db")).unwrap();
        let id = store.save(&partial, "cli").unwrap();
        assert_eq!(
            store.detail(&id).unwrap()["result"]["coverage"]["browser"],
            *browser
        );
        for format in ["console", "markdown", "html"] {
            assert!(
                reports::render(&store.raw(&id).unwrap(), format)
                    .unwrap()
                    .contains("Usable browser evidence for 1 of 2 pages"),
                "{format}"
            );
        }
    }
}

#[test]
fn unavailable_chromium_keeps_cli_json_clean_and_gate_reason_separate() {
    let site = Server::new(|_| Response::html("<title>Fixture</title><h1>Home</h1>"));
    let dir = tempfile::tempdir().unwrap();
    for format in ["json", "console"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_sonjoo"))
            .current_dir(dir.path())
            .env("SONJOO_HOME", dir.path())
            .env("SONJOO_CHROMIUM", dir.path().join("missing"))
            .args([
                "audit",
                &site.url("/"),
                "--categories",
                "js",
                "--render",
                "--no-save",
                "--format",
                format,
                "--fail-under",
                "100",
            ])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains("Exit 1:"), "{stderr}");
        if format == "json" {
            let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(doc["coverage"]["browser"]["state"], "unavailable");
            assert_eq!(doc["coverage"]["browser"]["measured"], 0);
            assert!(stderr.contains(doc["gate"]["reason"].as_str().unwrap()));
        } else {
            let console = String::from_utf8(output.stdout).unwrap();
            assert!(
                console.contains("Chromium could not start")
                    && console.contains("sonjoo self doctor"),
                "{console}"
            );
        }
    }
}

#[test]
fn homepage_slug_is_neutral_even_with_a_query() {
    for path in ["/", "/?p=123", "/roof-repair"] {
        let url = format!("https://example.test{path}");
        let (report, _) = audit(
            vec![document(&url, "<title>Repairs</title>")],
            &["url-slug-keywords"],
            false,
        );
        let finding = row(&report, "url", "url-slug-keywords", &url);
        assert_eq!(finding["status"], "pass");
        assert_eq!(finding["scoringRole"], "diagnostic");
        assert!(finding["score"].is_null());
        let descriptive = path == "/roof-repair";
        assert_eq!(finding["details"]["hasDescriptiveSlug"], descriptive);
        if descriptive {
            assert_eq!(finding["details"]["slugSegments"], json!(["roof-repair"]));
            assert_eq!(
                finding["message"],
                "URL contains descriptive keywords: roof-repair"
            );
        } else {
            assert_eq!(finding["details"]["slugSegments"], json!([]));
            assert_eq!(
                finding["message"],
                "The homepage does not need a descriptive slug"
            );
        }
    }
}

#[test]
fn diagnostic_reviews_keep_the_original_evidence_and_score() {
    let pages = || {
        let mut private = page(
            SIGN_IN,
            true,
            "<meta name=robots content=noindex>",
            "Sign in",
        );
        private.sitemap_urls = Arc::new(vec![SIGN_IN.to_owned()]);
        vec![
            document(
                ENTRY,
                "<html lang=en><title>404 | Brand</title><main><h1>Not found</h1><p>This page does not exist.</p></main></html>",
            ),
            private,
            document(
                HOURS,
                "<html lang=en><title>Page not found</title><h1>Opening hours</h1></html>",
            ),
        ]
    };
    let rules = [
        "core-title-present",
        "technical-soft-404",
        "crawl-noindex-in-sitemap",
    ];
    let (report, mut config) = audit(pages(), &rules, false);
    let report: Value = serde_json::from_str(&reports::render(&report, "json").unwrap()).unwrap();
    let queue = report["reportSummary"]["repairQueue"].as_array().unwrap();
    assert_eq!(queue.len(), 2, "{queue:?}");
    for (category, id, url, step) in [
        ("technical", rules[1], ENTRY, "Open the page"),
        (
            "crawl",
            rules[2],
            SIGN_IN,
            "Should this URL appear in search?",
        ),
    ] {
        let original = row(&report, category, id, url);
        let item = queue.iter().find(|item| item["ruleId"] == id).unwrap();
        assert_eq!(original["status"], "fail");
        assert_eq!(item["reviewState"], "needs-verification");
        assert_eq!(item["scoringRole"], "diagnostic");
        assert_eq!(item["affectedUrls"], 1);
        assert_eq!(item["evidencePageUrl"], url);
        assert_eq!(item["evidence"], original["message"]);
        assert!(item["estimatedPoints"].is_null());
        assert!(item["recommendation"].as_str().unwrap().contains(step));
        for format in ["console", "html", "markdown"] {
            let text = reports::render(&report, format).unwrap();
            assert!(
                text.contains("Needs verification") && text.contains(step),
                "{format}"
            );
        }
    }
    assert_eq!(
        row(&report, "technical", rules[1], HOURS)["status"],
        "not-measured"
    );
    assert_eq!(report["reportSummary"]["fixQueue"], json!([]));
    config["rules"]["override"][rules[1]] = json!({"priority":"ignore"});
    let ignored = analyze(ENTRY, pages(), false, &config);
    let ignored: Value = serde_json::from_str(&reports::render(&ignored, "json").unwrap()).unwrap();
    assert_eq!(
        ignored["reportSummary"]["repairQueue"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(ignored["overallScoreExact"], report["overallScoreExact"]);
    assert_eq!(
        audit(pages(), &rules[..1], false).0["overallScoreExact"],
        report["overallScoreExact"]
    );
}

#[test]
fn public_blockers_outrank_widespread_headers_without_changing_scores() {
    let rules = [
        "core-robots-meta",
        "technical-empty-html",
        "security-x-frame-options",
        "security-x-content-type-options",
        "security-hsts",
    ];
    let pages = || {
        let noindex = "<meta name=robots content=noindex>";
        let mut empty = document(HOURS, "");
        empty.sitemap_urls = Arc::new(vec![HOURS.to_owned()]);
        let mut pages = vec![
            page(ENTRY, true, noindex, "Timetable"),
            empty,
            page(SIGN_IN, true, noindex, "Sign in"),
        ];
        for i in 1..=5 {
            let mut p = page(&format!("{ENTRY}article/{i}"), true, "", "Timetable");
            p.headers.remove("x-frame-options");
            p.headers.remove("x-content-type-options");
            p.headers
                .insert("strict-transport-security".into(), "max-age=100".into());
            pages.push(p);
        }
        pages
    };
    let (report, mut config) = audit(pages(), &rules, false);
    let structured = |r: &Value| -> Value {
        serde_json::from_str(&reports::render(r, "json").unwrap()).unwrap()
    };
    let data = structured(&report);
    let queue = data["reportSummary"]["repairQueue"].as_array().unwrap();
    assert_eq!(queue.len(), 5, "{queue:?}");
    for (index, id, url) in [(0, rules[1], HOURS), (1, rules[0], ENTRY)] {
        assert_eq!(queue[index]["ruleId"], id, "{queue:?}");
        assert_eq!(queue[index]["affectedUrls"], 1);
        assert_eq!(queue[index]["evidencePageUrl"], url);
        assert!(queue[index]["priorityReason"].is_string());
        assert!(queue[index]["estimatedPoints"].is_null());
    }
    assert!(
        queue[2..]
            .iter()
            .all(|r| r["affectedUrls"].as_u64().unwrap() >= 5)
    );
    assert_eq!(queue[3]["ruleId"], rules[3]);
    assert_eq!(queue[4]["ruleId"], rules[2]);
    let text = reports::render(&report, "console").unwrap();
    for (index, item) in queue.iter().enumerate() {
        assert!(text.contains(&format!(
            "{}. {}",
            index + 1,
            item["ruleName"].as_str().unwrap()
        )));
    }
    config["rules"]["override"] = json!({(rules[0]):{"priority":"ignore"},(rules[1]):{"priority":"low"},(rules[2]):{"priority":"high"}});
    let custom = structured(&analyze(ENTRY, pages(), false, &config));
    let reordered = custom["reportSummary"]["repairQueue"].as_array().unwrap();
    assert_eq!(reordered.len(), 4);
    assert_eq!(reordered[0]["ruleId"], rules[2]);
    assert_eq!(reordered[3]["ruleId"], rules[1]);
    assert_eq!(custom["overallScoreExact"], report["overallScoreExact"]);
    assert_eq!(custom["scoreReliability"], report["scoreReliability"]);
}

#[test]
fn cli_score_threshold_is_opt_in_and_uses_the_exact_measured_score() {
    // Two fully observed pages with missing titles and inaccessible images and tables.
    let site = Server::new(|request| match request.path.as_str() {
        "/robots.txt" => {
            Response::new(200, "User-agent: *\nAllow: /\n").header("Content-Type", "text/plain")
        }
        "/sitemap.xml" => {
            let host = &request.headers["host"];
            Response::new(200, format!(r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>http://{host}/test</loc></url><url><loc>http://{host}/second</loc></url></urlset>"#))
                .header("Content-Type", "application/xml")
        }
        path => Response::html(format!(
            r#"<!doctype html><html lang="en"><body><main>
            <img src="/i" width="1" height="1"><table><tr><td>Item</td><td>Total</td></tr><tr><td>Guide</td><td>12</td></tr></table>
            <a href="/second">next</a><a href="/test">first</a><p>{}</p></main></body></html>"#,
            format!(
                "Guide to our teaching materials for parents schools students and colleagues {path}"
            )
            .repeat(40)
        )),
    });
    let dir = tempfile::tempdir().unwrap();
    let audit = |args: &[&str], code| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_sonjoo"))
            .current_dir(dir.path())
            .env("SONJOO_HOME", dir.path())
            .args([
                "audit",
                &site.url("/test"),
                "--crawl",
                "--max-pages",
                "2",
                "--no-render",
                "--no-save",
                "--format",
                "json",
            ])
            .args(args)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(code), "{stderr}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["scoreReliability"]["state"], "measured");
        let gate = &report["gate"];
        assert_eq!(gate["exitCode"], code);
        assert_eq!(gate["score"], report["overallScoreExact"]);
        assert_eq!(gate["failUnder"], report["run"]["ciPolicy"]["fail_under"]);
        if code == 1 {
            assert!(stderr.contains(gate["reason"].as_str().unwrap()));
        }
        gate.clone()
    };
    let default = audit(&[], 0);
    assert_eq!(default["failUnder"], 0);
    assert_eq!(default["scoreGateApplied"], false);
    let score = default["score"].as_f64().unwrap();
    assert!(score > 0. && score < 70.);
    let config = dir.path().join("sonjoo.toml");
    std::fs::write(&config, format!("[ci]\nfail_under = {score}")).unwrap();
    assert_eq!(audit(&[], 0)["failUnder"], score);
    assert_eq!(audit(&["--fail-under", "70"], 1)["failUnder"], 70);
    std::fs::write(config, format!("[ci]\nfail_under = {}", score + 0.001)).unwrap();
    assert_eq!(audit(&[], 1)["score"], score);
    assert_eq!(audit(&["--fail-under", "0"], 0)["scoreGateApplied"], false);
}
