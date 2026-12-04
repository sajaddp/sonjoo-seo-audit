//! Scoring and archived-model compatibility checks through the Rust Library entry point.
#[allow(dead_code)]
mod network_support;

use network_support::{Response, Server};
use serde_json::{json, Value};
use sonjoo::{
    config::default_config,
    context::Context,
    engine::{analyze_contexts_configured, AuditOptions, Collected},
    storage::Store,
};
use std::sync::{
    atomic::{AtomicU16, Ordering},
    Arc,
};

const ARTICLE: &str = "https://example.test/guides/winter";
const OTHER_ARTICLE: &str = "https://example.test/guides/spring";
const SIGN_IN: &str = "https://example.test/account/sign-in";

fn article(url: &str, title: bool, head: &str) -> Context {
    let title = if title {
        "<title>Farmers market opening dates</title>"
    } else {
        ""
    };
    let mut page = Context::from_html(
        url,
        &format!(
            "<!doctype html><html lang='en'><head>{title}{head}</head><body><main>\
             <article><h1>Farmers market opening dates</h1><p>The winter market opens \
             on the first Saturday in December. Stalls are open from eight in the \
             morning until two in the afternoon.</p></article></main></body></html>"
        ),
    );
    page.robots_txt = Some("User-agent: *\nDisallow:".into());
    page.sitemap_urls = Arc::new(vec![ARTICLE.into(), OTHER_ARTICLE.into()]);
    page
}

fn heldout_config(advisory: bool) -> Value {
    let mut config = default_config();
    config["rules"]["enable"] = json!([
        "core-title-present",
        "core-canonical-present",
        "core-canonical-valid",
        "core-canonical-conflicting",
        "core-canonical-multiple",
        "core-robots-meta",
        "technical-server-error",
    ]);
    if advisory {
        config["rules"]["enable"]
            .as_array_mut()
            .unwrap()
            .push(json!("geo-content-structure"));
    }
    config
}

fn audit(pages: Vec<Context>, crawl: bool, advisory: bool) -> Value {
    audit_with(ARTICLE, pages, crawl, &heldout_config(advisory))
}

fn audit_with(entry: &str, pages: Vec<Context>, crawl: bool, config: &Value) -> Value {
    let opts = AuditOptions {
        url: entry.into(),
        crawl,
        measure_cwv: pages.iter().any(|page| page.rendered_html.is_some()),
        ..AuditOptions::default()
    };
    let collected = Collected {
        attempted: pages.len(),
        pages,
        ..Collected::default()
    };
    let report =
        analyze_contexts_configured(&opts, config, collected, Arc::default(), |_| {}).unwrap();
    assert_eq!(report["run"]["scoringVersion"], 11);
    report
}

fn page_rule<'a>(report: &'a Value, rule: &str, url: &str) -> &'a Value {
    report["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|category| category["results"].as_array().unwrap())
        .find(|row| row["ruleId"] == rule && row["details"]["pageUrl"] == url)
        .unwrap_or_else(|| panic!("missing evidence for {rule} on {url}"))
}

#[test]
fn repaired_article_outranks_titleless_and_intended_blocked_pages() {
    let healthy = audit(vec![article(ARTICLE, true, "")], false, false);
    let missing_title = audit(vec![article(ARTICLE, false, "")], false, false);
    let mut blocked_page = article(ARTICLE, true, "");
    blocked_page.robots_txt = Some("User-agent: Googlebot\nDisallow: /guides/".into());
    let blocked = audit(vec![blocked_page], false, true);
    let score = |report: &Value| report["overallScore"].as_f64().unwrap();
    assert_eq!(score(&healthy), 100.);
    assert!(score(&healthy) > score(&missing_title));
    assert_eq!(score(&blocked), 0.);
    assert!(score(&missing_title) >= score(&blocked));

    let conflicting_noindex = audit(
        vec![article(
            ARTICLE,
            true,
            "<meta name='robots' content='noindex'>",
        )],
        false,
        false,
    );
    assert_eq!(score(&conflicting_noindex), 0.);
}

#[test]
fn optional_clean_canonical_and_advisory_evidence_cannot_mask_title_defect() {
    let canonical = format!("<link rel='canonical' href='{ARTICLE}'>");
    for title in [true, false] {
        let absent = audit(vec![article(ARTICLE, title, "")], false, false);
        let present = audit(vec![article(ARTICLE, title, &canonical)], false, false);
        let advisory = audit(vec![article(ARTICLE, title, &canonical)], false, true);
        // An absent optional canonical contributes no points in model 11. When
        // authored correctly it contributes its measured criterion (weight 4),
        // separately from the equally weighted title.
        assert_eq!(absent["overallScore"], if title { 100 } else { 0 });
        assert_eq!(present["overallScore"], if title { 100 } else { 50 });
        assert_eq!(advisory["overallScore"], present["overallScore"]);
        assert_eq!(
            advisory["categoryResults"]
                .as_array()
                .unwrap()
                .iter()
                .find(|category| category["categoryId"] == "geo")
                .unwrap()["score"],
            Value::Null
        );
    }
}

#[test]
fn diagnostic_only_selection_reports_no_scoring_scope() {
    let mut config = heldout_config(false);
    config["rules"]["enable"] = json!(["content-word-count", "geo-content-structure"]);
    let report = audit_with(ARTICLE, vec![article(ARTICLE, true, "")], false, &config);
    assert!(report["overallScore"].is_null());
    assert_eq!(report["run"]["scoringRulesSelected"], false);
    assert_eq!(
        page_rule(&report, "content-word-count", ARTICLE)["scoringRole"],
        "diagnostic"
    );
    assert_eq!(
        page_rule(&report, "geo-content-structure", ARTICLE)["scoringRole"],
        "advisory"
    );
}

#[test]
fn contradictory_html_canonicals_reduce_measured_health() {
    let clean = "<link rel='canonical' href='/guides/winter'>";
    let contradictory = "<link rel='canonical' href='/guides/winter'>\
                         <link rel='canonical' href='/guides/spring'>";
    let healthy = audit(vec![article(ARTICLE, true, clean)], false, false);
    let conflicting = audit(vec![article(ARTICLE, true, contradictory)], false, false);
    assert_eq!(healthy["overallScore"], 100);
    assert!(conflicting["overallScore"].as_f64().unwrap() < 100.);
    assert_eq!(conflicting["scoreReliability"]["state"], "incomplete");
    assert_eq!(
        conflicting["scoreReliability"]["restrictedRuleSelection"],
        true
    );
}

#[test]
fn intentional_noindex_utility_and_missing_essential_evidence_are_distinct() {
    let mut form = Context::from_html(
        SIGN_IN,
        "<html><head><title>Sign in</title><meta name='robots' content='noindex'>\
         </head><body><main><h1>Sign in</h1><form><label for='password'>Password</label>\
         <input id='password' type='password'></form></main></body></html>",
    );
    form.robots_txt = Some("User-agent: *\nDisallow:".into());
    form.sitemap_urls = Arc::new(vec![ARTICLE.into()]);
    let reference = audit(vec![article(ARTICLE, true, "")], true, false);
    let with_util = audit(vec![article(ARTICLE, true, ""), form], true, false);
    assert_eq!(with_util["overallScore"], reference["overallScore"]);
    assert_eq!(with_util["scoreReliability"]["notApplicablePages"], 1);

    let mut no_robots = article(OTHER_ARTICLE, true, "");
    no_robots.robots_txt = None;
    let with_unmeasured = audit(vec![article(ARTICLE, true, ""), no_robots], true, false);
    let reliability = &with_unmeasured["scoreReliability"];
    assert_eq!(reliability["unmeasuredPages"], 1);
    assert_eq!(reliability["state"], "incomplete");
    assert!(
        reliability["lowerBound"].as_f64().unwrap() < reliability["upperBound"].as_f64().unwrap()
    );
}

#[test]
fn observed_public_http_failure_and_temporary_unavailability_are_distinct() {
    let runs = [
        (500, "application/json"),
        (404, "text/plain"),
        (429, "application/json"),
    ]
    .map(|(status, mime)| {
        let mut page = article(ARTICLE, true, "");
        page.status = status;
        page.headers.insert("content-type".into(), mime.into());
        audit(vec![page], false, false)
    });
    for known in &runs[..2] {
        assert_eq!(known["scoreReliability"]["blockedPages"], 1);
        assert_eq!(known["scoreReliability"]["blockedBy"]["httpStatus"], 1);
    }
    assert_eq!(runs[2]["scoreReliability"]["blockedPages"], 0);
    assert_eq!(runs[2]["scoreReliability"]["unmeasuredPages"], 1);
    assert!(runs[2]["overallScore"].is_null());
}

#[test]
fn rendered_noindex_on_a_sitemap_url_counts_as_observed_access_evidence() {
    let mut config = heldout_config(false);
    config["rules"]["enable"]
        .as_array_mut()
        .unwrap()
        .push(json!("js-noindex-mismatch"));
    let reports = [false, true].map(|noindex| {
        let mut page = article(ARTICLE, true, "");
        page.rendered_html = Some(if noindex {
            page.html
                .replace("</head>", "<meta name='robots' content='noindex'></head>")
        } else {
            page.html.clone()
        });
        audit_with(ARTICLE, vec![page], false, &config)
    });
    assert_eq!(reports[0]["overallScore"], 100);
    assert_eq!(reports[1]["overallScore"], 0);
    assert_eq!(reports[1]["scoreReliability"]["blockedBy"]["noindex"], 1);
    assert_eq!(
        page_rule(&reports[1], "js-noindex-mismatch", ARTICLE)["status"],
        "fail"
    );
}

#[test]
fn equivalent_page_order_and_populations_leave_the_normalized_score_equal() {
    let first = || article(ARTICLE, true, "");
    let second = || article(OTHER_ARTICLE, false, "");
    let reference = audit(vec![first(), second()], true, false);
    let reordered = audit(vec![second(), first()], true, false);
    let duplicate_pop = audit(vec![first(), second(), first(), second()], true, false);
    assert!(reference["overallScore"].is_number());
    assert_eq!(reference["overallScore"], reordered["overallScore"]);
    assert_eq!(reference["overallScore"], duplicate_pop["overallScore"]);
}

#[test]
fn captured_cross_url_canonical_failure_reduces_measured_health() {
    let runs = [false, true].map(|noindex| {
        let canonical = format!("<link rel='canonical' href='{OTHER_ARTICLE}'>");
        let directive = if noindex {
            "<meta name='robots' content='noindex'>"
        } else {
            ""
        };
        // The target provides cross-page evidence but is outside the scored population
        // in both runs. Changing its directive cannot alter the score via page eligibility.
        let target = article(OTHER_ARTICLE, true, directive);
        let mut source = article(ARTICLE, true, &canonical);
        source.site_pages = Arc::new(vec![
            json!({"url":ARTICLE,"statusCode":200,"html":source.html}),
            json!({"url":OTHER_ARTICLE,"statusCode":200,"html":target.html}),
        ]);
        let mut config = heldout_config(false);
        config["_runtime"]["storedAnalysis"] = json!(true);
        config["rules"]["enable"]
            .as_array_mut()
            .unwrap()
            .push(json!("crawl-canonical-to-noindex"));
        let report = audit_with(ARTICLE, vec![source], true, &config);
        let evidence = page_rule(&report, "crawl-canonical-to-noindex", ARTICLE);
        assert_eq!(evidence["status"], if noindex { "fail" } else { "pass" });
        assert_eq!(evidence["details"]["canonical"], OTHER_ARTICLE);
        assert_eq!(report["scoreReliability"]["measuredPages"], 1);
        assert_eq!(report["scoreReliability"]["blockedPages"], 0);
        report["overallScore"].as_f64().unwrap()
    });
    assert!(
        runs[1] < runs[0],
        "usable and noindex target scores {runs:?}"
    );
    println!("Canonical target usable/noindex: {} / {}", runs[0], runs[1]);
}

#[test]
fn navigation_fixture_separates_verified_breakage_from_missing_evidence() {
    let target_status = Arc::new(AtomicU16::new(200));
    let serving_status = Arc::clone(&target_status);
    let server = Server::new(move |request| match request.path.as_str() {
        "/hours" => {
            let status = serving_status.load(Ordering::Relaxed);
            let response = Response::new(status, "Market hours");
            if status == 429 {
                response.header("Retry-After", "0")
            } else {
                response
            }
        }
        _ => Response::new(404, "Unknown fixture path"),
    });
    let entry = server.url("/guides/winter");
    let mut config = heldout_config(false);
    config["_runtime"]["network"]["allowedOrigins"] = json!([server.base]);
    config["external_links"]["enabled"] = json!(false);
    config["rules"]["enable"]
        .as_array_mut()
        .unwrap()
        .push(json!("links-broken-internal"));

    let run = |status, link: bool, title: bool| {
        target_status.store(status, Ordering::Relaxed);
        let link = if link {
            "<a href='/hours'>Read this week's market hours</a>"
        } else {
            ""
        };
        let title = if title {
            "<title>Winter market guide</title>"
        } else {
            ""
        };
        let mut source = Context::from_html(
            &entry,
            &format!(
                "<html><head>{title}</head><body>\
                 <main><h1>Winter market guide</h1><p>The winter market opens every \
                 Saturday with locally grown seasonal produce.</p>{link}</main></body></html>"
            ),
        );
        source.robots_txt = Some("User-agent: *\nDisallow:".into());
        audit_with(&entry, vec![source], true, &config)
    };

    let absent = run(200, false, true);
    assert_eq!(server.count("/hours"), 0);
    let healthy = run(200, true, true);
    assert_eq!(healthy["overallScore"], absent["overallScore"]);
    assert_eq!(
        page_rule(&healthy, "links-broken-internal", &entry)["status"],
        "pass"
    );
    assert!(server.count("/hours") > 0);

    let broken = run(404, true, true);
    let report = page_rule(&broken, "links-broken-internal", &entry);
    assert_eq!(report["status"], "fail");
    assert_eq!(report["details"]["brokenLinks"][0]["statusCode"], 404);
    assert!(broken["overallScore"].as_f64().unwrap() < healthy["overallScore"].as_f64().unwrap());
    assert_eq!(broken["scoreReliability"]["measuredPages"], 1);
    assert_eq!(broken["scoreReliability"]["blockedPages"], 0);

    let titleless = run(200, true, false);
    let compounded = run(404, true, false);
    let score = |report: &Value| report["overallScore"].as_f64().unwrap();
    assert!(score(&titleless) < score(&healthy));
    assert!(score(&compounded) < score(&broken).min(score(&titleless)));
    println!(
        "Navigation healthy/broken/titleless/combined: {} / {} / {} / {}",
        score(&healthy),
        score(&broken),
        score(&titleless),
        score(&compounded)
    );

    let unavailable = run(429, true, true);
    let report = page_rule(&unavailable, "links-broken-internal", &entry);
    assert_eq!(report["status"], "not-measured");
    assert!(report["details"]["brokenLinks"].is_null());
    assert_eq!(unavailable["scoreReliability"]["blockedPages"], 0);
    assert_eq!(unavailable["scoreReliability"]["state"], "incomplete");
    let store_dir = tempfile::tempdir().unwrap();
    let store = Store::at(store_dir.path().join("audits.db")).unwrap();
    let baseline = store.save(&healthy, "cli").unwrap();
    let current = store.save(&unavailable, "cli").unwrap();
    assert!(store.compare(&current, Some(&baseline)).unwrap()["scoreDelta"].is_null());
}

#[test]
fn v9_archive_preserves_literal_scores_and_evidence_against_v11() {
    let v9 = json!({
        "url": ARTICLE,
        "timestamp": "2026-01-30T12:00:00.000Z",
        "overallScore": 82,
        "crawledPages": 1,
        "run": {"scoringVersion": 9, "crawl": false},
        "categoryResults": [{
            "categoryId": "core", "score": 82, "warnCount": 1,
            "results": [{
                "ruleId": "core-description-length",
                "status": "warn", "score": 50, "weight": 1,
                "message": "Historical description length advisory",
                "details": {"pageUrl": ARTICLE, "length": 91}
            }]
        }]
    });
    let store_dir = tempfile::tempdir().unwrap();
    let store = Store::at(store_dir.path().join("audits.db")).unwrap();
    let old = store.save(&v9, "cli").unwrap();
    let v11 = audit(vec![article(ARTICLE, true, "")], false, false);
    let current = store.save(&v11, "cli").unwrap();
    let comparison = store.compare(&current, Some(&old)).unwrap();
    assert_eq!(comparison["scoringModelChanged"], true);
    assert!(comparison["scoreDelta"].is_null());
    assert!(!comparison["categoryDeltas"].as_array().unwrap().is_empty());
    for category in comparison["categoryDeltas"].as_array().unwrap() {
        assert!(category["delta"].is_null());
    }
    let loaded = store.raw(&old).unwrap();
    assert_eq!(v9, loaded);
    assert_eq!(store.detail(&old).unwrap()["audit"]["overallScore"], 82);
}

#[test]
fn earlier_experimental_v10_has_no_numeric_delta_against_weighted_v10() {
    let active = json!({
        "url": ARTICLE, "timestamp":"2026-03-21T12:00:00.000Z",
        "overallScore":82,"crawledPages":1,
        "run":{"scoringVersion":10,"crawl":false},
        "scoreReliability":{"state":"measured","notApplicablePages":0},
        "scoringCategoryWeights":{"core":1},
        "categoryResults":[{"categoryId":"core","score":82,"passCount":1,"results":[]}],
    });
    let mut previous = active.clone();
    previous
        .as_object_mut()
        .unwrap()
        .shift_remove("scoringCategoryWeights");
    previous["overallScore"] = json!(64);
    previous["timestamp"] = json!("2026-03-20T12:00:00.000Z");
    let store_dir = tempfile::tempdir().unwrap();
    let store = Store::at(store_dir.path().join("audits.db")).unwrap();
    let old = store.save(&previous, "cli").unwrap();
    let current = store.save(&active, "cli").unwrap();
    let comparison = store.compare(&current, Some(&old)).unwrap();
    assert_eq!(comparison["previous"]["scoringVersion"], 10);
    assert_eq!(comparison["current"]["scoringVersion"], 10);
    assert_eq!(comparison["scoringModelChanged"], true);
    assert!(comparison["scoreDelta"].is_null());
    assert_eq!(store.raw(&old).unwrap(), previous);
    assert_eq!(store.detail(&old).unwrap()["audit"]["overallScore"], 64);
    assert_eq!(
        store.domains().unwrap()[0]["sparkline"],
        json!([active["overallScore"]])
    );
}

#[test]
fn a_verified_zero_remains_measured_in_saved_history() {
    let blocked = json!({
        "url": ARTICLE, "timestamp":"2026-03-22T12:00:00.000Z",
        "overallScore":0,"crawledPages":1,
        "run":{"scoringVersion":10,"crawl":false},
        "scoreReliability":{"state":"measured","notApplicablePages":0,"blockedPages":1},
        "scoringCategoryWeights":{"core":1},
        "categoryResults":[{"categoryId":"core","score":0,"failCount":1,"results":[]}],
    });
    let store_dir = tempfile::tempdir().unwrap();
    let store = Store::at(store_dir.path().join("audits.db")).unwrap();
    let id = store.save(&blocked, "cli").unwrap();
    assert_eq!(store.detail(&id).unwrap()["audit"]["overallScore"], 0);
    let history = store.trend("example.test", 5).unwrap();
    assert_eq!(history[0]["score"], 0);
    assert_eq!(history[0]["scoringVersion"], 10);
}
