//! Regressions ported from upstream content/shipped-text, schema/entity-graph,
//! social/share-image, eeat and geo tests at the pinned reference commit.
use seo_audit_with_rust::{context::Context, rules::group2};
use serde_json::{json, Value};
fn result(html: &str, id: &str) -> Value {
    group2::run(&Context::from_html("https://example.com/page", html))
        .into_iter()
        .find(|v| v["ruleId"] == id)
        .unwrap_or_else(|| panic!("Missing {id}"))
}
#[test]
fn every_owned_rule_is_present_and_unique() {
    let out = group2::run(&Context::from_html(
        "https://example.com/page",
        "<html><head></head><body></body></html>",
    ));
    let mut ids = std::collections::HashSet::new();
    for r in &out {
        assert!(ids.insert(r["ruleId"].as_str().unwrap()));
    }
    assert_eq!(out.len(), 89);
}
#[test]
fn og_uses_property_before_name_and_warns_bad_attribute() {
    let bad = result(
        "<meta name='og:title' content='Example'>",
        "social-og-title",
    );
    assert_eq!(bad["status"], "warn");
    assert_eq!(bad["details"]["attribute"], "name");
    let good = result(
        "<meta property='og:title' content='Example'><meta name='og:title' content='Other'>",
        "social-og-title",
    );
    assert_eq!(good["status"], "pass");
    assert_eq!(good["details"]["ogTitle"], "Example");
}
#[test]
fn social_absence_is_not_image_failure() {
    assert_eq!(
        result("", "social-og-image-reachable")["reason"],
        "not-applicable"
    );
    assert_eq!(result("", "social-og-image-size")["status"], "not-measured");
}
#[test]
fn graph_requires_two_pages() {
    let out=result("<script type='application/ld+json'>{\"@type\":\"Organization\",\"name\":\"Acme\"}</script>","schema-entity-dangling");
    assert_eq!(out["status"], "not-measured");
    assert_eq!(out["reason"], "needs-crawl");
}
#[test]
fn rdfa_requires_type_not_og_property() {
    assert_eq!(
        result(
            "<meta property='og:title' content='Only OG'>",
            "schema-present"
        )["status"],
        "fail"
    );
    assert_eq!(
        result(
            "<div typeof='BreadcrumbList'><meta property='itemListElement' content='x'></div>",
            "schema-present"
        )["status"],
        "warn"
    );
}
#[test]
fn structured_data_requires_fields_and_nested_author() {
    let h="<script type='application/ld+json'>{\"@type\":\"Article\",\"headline\":\"Hello\",\"author\":{\"@type\":\"Person\",\"name\":\"Jane\"}}</script>";
    let r = result(h, "schema-article");
    assert_eq!(r["status"], "fail");
    assert!(r["message"].as_str().unwrap().contains("datePublished"));
    assert_eq!(result("", "schema-valid")["reason"], "not-applicable");
}
#[test]
fn template_and_encoding_checks_ignore_code() {
    assert_eq!(
        result("<p>{{ unfinished }}</p>", "content-placeholder-text")["status"],
        "fail"
    );
    assert_eq!(
        result("<code>{{ example }}</code>", "content-placeholder-text")["status"],
        "pass"
    );
    assert_eq!(result("<p>â€™</p>", "content-mojibake")["status"], "fail");
    assert_eq!(
        result("<script>â€™</script><p>Clean prose</p>", "content-mojibake")["status"],
        "pass"
    );
}
#[test]
fn invalid_headings_and_scoring_boundaries() {
    assert_eq!(
        result(
            "<h2>Section heading</h2><h4>Skipped level</h4>",
            "content-heading-hierarchy"
        )["status"],
        "warn"
    );
    let words = (0..100).map(|_| "word").collect::<Vec<_>>().join(" ");
    let r = result(&format!("<p>{words}</p>"), "content-word-count");
    assert_eq!(r["status"], "warn");
    assert_eq!(r["details"]["wordCount"], 100);
}
#[test]
fn legal_tracking_without_consent_warns() {
    assert_eq!(
        result(
            "<script src='https://x.test/analytics.js'></script>",
            "legal-cookie-consent"
        )["status"],
        "warn"
    );
    assert_eq!(
        result(
            "<div class='cookie-banner'><button>Accept all cookies</button></div>",
            "legal-cookie-consent"
        )["status"],
        "pass"
    );
}
#[test]
fn ai_policy_training_opt_out_does_not_penalize() {
    let mut ctx = Context::from_html("https://example.com/", "<main><h1>Heading</h1></main>");
    ctx.robots_txt =
        Some("User-agent: GPTBot\nDisallow: /\nContent-Signal: ai-train=no".to_owned());
    let out = group2::run(&ctx);
    let r = out
        .iter()
        .find(|v| v["ruleId"] == "geo-content-signals")
        .unwrap();
    assert_eq!(r["status"], "pass");
    assert_eq!(r["details"]["signals"], json!({"ai-train":"no"}));
}

#[test]
fn matches_pinned_reference_rule_goldens() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/group2-golden.json")).unwrap();
    let mut failures = vec![];
    for case in fixture["cases"].as_array().unwrap() {
        let mut ctx = Context::from_html(
            case["url"].as_str().unwrap(),
            case["html"].as_str().unwrap(),
        );
        ctx.headers.clear();
        if let Some(headers) = case["headers"].as_object() {
            for (name, value) in headers {
                ctx.headers
                    .insert(name.clone(), value.as_str().unwrap().to_owned());
            }
        }
        ctx.robots_txt = case["robots"].as_str().map(str::to_owned);
        let id = case["id"].as_str().unwrap();
        let category = id.split('-').next().unwrap().to_owned();
        let actual = group2::run_filtered(&ctx, &[category])
            .into_iter()
            .find(|v| v["ruleId"] == id)
            .unwrap();
        if actual != case["expected"] {
            failures.push(format!(
                "{id}\nexpected: {}\nactual: {}",
                case["expected"], actual
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} golden mismatches:\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn copyright_compares_with_the_current_calendar_year() {
    use chrono::Datelike;
    let year = chrono::Utc::now().year();
    let html = format!("<footer>Copyright {} Acme</footer>", year - 1);
    let r = result(&html, "content-stale-copyright");
    assert_eq!(r["status"], "warn");
    assert_eq!(r["details"]["currentYear"], year);
    assert_eq!(
        r["details"]["recommendation"],
        format!("Update the footer copyright to {year}.")
    );
}
