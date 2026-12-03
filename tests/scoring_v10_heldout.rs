//! Held-out checks of scoring behavior through the Rust Library entry point.
use serde_json::{json, Value};
use sonjoo::{
    config::default_config,
    context::Context,
    engine::{analyze_contexts_configured, AuditOptions, Collected},
    storage::Store,
};
use std::sync::Arc;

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

fn audit(pages: Vec<Context>, crawl: bool, version: u64, advisory: bool) -> Value {
    let opts = AuditOptions {
        url: ARTICLE.into(),
        crawl,
        ..AuditOptions::default()
    };
    let collected = Collected {
        attempted: pages.len(),
        pages,
        ..Collected::default()
    };
    let mut config = default_config();
    config["_runtime"]["scoringVersion"] = json!(version);
    config["rules"]["enable"] = json!([
        "core-title-present",
        "core-canonical-present",
        "core-canonical-valid",
        "core-canonical-conflicting",
        "core-canonical-multiple",
        "crawl-canonical-to-noindex",
        "core-robots-meta",
        "technical-server-error",
    ]);
    if advisory {
        config["rules"]["enable"]
            .as_array_mut()
            .unwrap()
            .push(json!("geo-content-structure"));
    }
    let report =
        analyze_contexts_configured(&opts, &config, collected, Arc::default(), |_| {}).unwrap();
    assert_eq!(report["run"]["scoringVersion"], version);
    report
}

#[test]
fn repaired_article_outranks_titleless_and_intended_blocked_pages() {
    let healthy = audit(vec![article(ARTICLE, true, "")], false, 10, false);
    let missing_title = audit(vec![article(ARTICLE, false, "")], false, 10, false);
    let mut blocked_page = article(ARTICLE, true, "");
    blocked_page.robots_txt = Some("User-agent: Googlebot\nDisallow: /guides/".into());
    let blocked = audit(vec![blocked_page], false, 10, true);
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
        10,
        false,
    );
    assert_eq!(score(&conflicting_noindex), 0.);
}

#[test]
fn optional_clean_canonical_and_advisory_evidence_cannot_mask_title_defect() {
    let canonical = format!("<link rel='canonical' href='{ARTICLE}'>");
    for title in [true, false] {
        let absent = audit(vec![article(ARTICLE, title, "")], false, 10, false);
        let present = audit(vec![article(ARTICLE, title, &canonical)], false, 10, false);
        let advisory = audit(vec![article(ARTICLE, title, &canonical)], false, 10, true);
        assert_eq!(present["overallScore"], absent["overallScore"]);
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
fn contradictory_html_canonicals_reduce_measured_health() {
    let clean = "<link rel='canonical' href='/guides/winter'>";
    let contradictory = "<link rel='canonical' href='/guides/winter'>\
                         <link rel='canonical' href='/guides/spring'>";
    let healthy = audit(vec![article(ARTICLE, true, clean)], false, 10, false);
    let conflicting = audit(
        vec![article(ARTICLE, true, contradictory)],
        false,
        10,
        false,
    );
    assert_eq!(healthy["overallScore"], 100);
    assert!(conflicting["overallScore"].as_f64().unwrap() < 100.);
    assert_eq!(conflicting["scoreReliability"]["state"], "measured");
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
    let reference = audit(vec![article(ARTICLE, true, "")], true, 10, false);
    let with_util = audit(vec![article(ARTICLE, true, ""), form], true, 10, false);
    assert_eq!(with_util["overallScore"], reference["overallScore"]);
    assert_eq!(with_util["scoreReliability"]["notApplicablePages"], 1);

    let mut no_robots = article(OTHER_ARTICLE, true, "");
    no_robots.robots_txt = None;
    let with_unmeasured = audit(vec![article(ARTICLE, true, ""), no_robots], true, 10, false);
    assert!(with_unmeasured["overallScore"].is_null());
    let reliability = &with_unmeasured["scoreReliability"];
    assert_eq!(reliability["unmeasuredPages"], 1);
    assert_eq!(reliability["state"], "incomplete");
    assert_eq!(reliability["lowerBound"], 50.);
    assert_eq!(reliability["upperBound"], 100.);
}

#[test]
fn equivalent_page_order_and_populations_leave_the_normalized_score_equal() {
    let first = || article(ARTICLE, true, "");
    let second = || article(OTHER_ARTICLE, false, "");
    let reference = audit(vec![first(), second()], true, 10, false);
    let reordered = audit(vec![second(), first()], true, 10, false);
    let duplicate_pop = audit(vec![first(), second(), first(), second()], true, 10, false);
    assert!(reference["overallScore"].is_number());
    assert_eq!(reference["overallScore"], reordered["overallScore"]);
    assert_eq!(reference["overallScore"], duplicate_pop["overallScore"]);
}

#[test]
fn captured_cross_url_canonical_failure_stays_visible_as_evidence() {
    let runs = [false, true].map(|noindex| {
        let canonical = format!("<link rel='canonical' href='{OTHER_ARTICLE}'>");
        let source = article(ARTICLE, true, &canonical);
        let directive = if noindex {
            "<meta name='robots' content='noindex'>"
        } else {
            ""
        };
        let mut target = article(OTHER_ARTICLE, true, directive);
        target.sitemap_urls = Arc::new(vec![ARTICLE.into()]);
        let report = audit(vec![source, target], true, 10, false);
        let evidence = report["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|category| category["results"].as_array().unwrap())
            .find(|row| {
                row["ruleId"] == "crawl-canonical-to-noindex"
                    && row["details"]["pageUrl"] == ARTICLE
            })
            .unwrap();
        assert_eq!(evidence["status"], if noindex { "fail" } else { "pass" });
        assert_eq!(evidence["details"]["canonical"], OTHER_ARTICLE);
        report["overallScore"].clone()
    });
    println!("Captured usable canonical target vs noindex target scores {runs:?}");
}

#[test]
fn v9_archive_preserves_literal_scores_and_evidence_against_v10() {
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
    let v10 = audit(vec![article(ARTICLE, true, "")], false, 10, false);
    let current = store.save(&v10, "cli").unwrap();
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
fn a_verified_zero_remains_measured_in_saved_history() {
    let mut blocked_page = article(ARTICLE, true, "");
    blocked_page.robots_txt = Some("User-agent: *\nDisallow: /guides/".into());
    let blocked = audit(vec![blocked_page], false, 10, false);
    assert_eq!(blocked["overallScore"], 0);
    let store_dir = tempfile::tempdir().unwrap();
    let store = Store::at(store_dir.path().join("audits.db")).unwrap();
    let id = store.save(&blocked, "cli").unwrap();
    assert_eq!(store.detail(&id).unwrap()["audit"]["overallScore"], 0);
    let history = store.trend("example.test", 5).unwrap();
    assert_eq!(history[0]["score"], 0);
    assert_eq!(history[0]["scoringVersion"], 10);
}
