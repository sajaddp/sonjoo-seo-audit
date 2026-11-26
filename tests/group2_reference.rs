//! Regressions ported from upstream content/shipped-text, schema/entity-graph,
//! social/share-image, eeat and geo tests at the pinned reference commit.
use serde_json::{json, Value};
use sonjoo::{context::Context, rules::group2};
fn local_context(url: &str, html: &str, rule_id: &str) -> Context {
    let mut context = Context::from_html(url, html);
    context.active_rule_ids = Some([rule_id.to_owned()].into_iter().collect());
    context
}
fn result(html: &str, id: &str) -> Value {
    group2::run(&local_context("https://example.com/page", html, id))
        .into_iter()
        .find(|v| v["ruleId"] == id)
        .unwrap_or_else(|| panic!("Missing {id}"))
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
fn non_og_metadata_does_not_end_primary_image_properties() {
    let html = "<meta property='og:image' content='https://example.com/card.png'>\
                <meta name='twitter:card' content='summary'>\
                <meta name='description' content='Page description'>\
                <meta property='og:image:width' content='0'>";
    let image = result(html, "social-og-image-size");
    assert_eq!(image["status"], "warn");
    assert_eq!(image["details"]["widthMeta"], "0");

    let after_next_image = "<meta property='og:image' content='https://example.com/card.png'>\
                            <meta property='og:image' content='https://example.com/alternate.png'>\
                            <meta property='og:image:width' content='0'>";
    let image = result(after_next_image, "social-og-image-size");
    assert_eq!(image["status"], "not-measured");
    assert_eq!(image["reason"], "not-applicable");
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
    let mut ctx = local_context(
        "https://example.com/",
        "<main><h1>Heading</h1></main>",
        "geo-content-signals",
    );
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
        let id = case["id"].as_str().unwrap();
        let mut ctx = local_context(
            case["url"].as_str().unwrap(),
            case["html"].as_str().unwrap(),
            id,
        );
        ctx.headers.clear();
        if let Some(headers) = case["headers"].as_object() {
            for (name, value) in headers {
                ctx.headers
                    .insert(name.clone(), value.as_str().unwrap().to_owned());
            }
        }
        ctx.robots_txt = case["robots"].as_str().map(str::to_owned);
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
