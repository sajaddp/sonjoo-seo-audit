//! Independently specified cases built from captured documents and observations.
#[allow(dead_code)]
mod network_support;

use network_support::{Response, Server};
use serde_json::{Value, json};
use sonjoo::{
    config::{default_config, result_gate},
    context::Context,
    engine::{AuditOptions, Collected, analyze_contexts_configured, audit_configured},
    reports,
    storage::Store,
};
use std::sync::Arc;

const ENTRY: &str = "https://museum.example/";
const EXHIBIT: &str = "https://museum.example/exhibits/harbor";

fn page(url: &str, head: &str, body: &str) -> Context {
    let markup = format!(
        "<!doctype html><html lang='en'><head><title>Harbor museum tickets</title>\
         {head}</head><body><main><h1>Harbor museum tickets</h1>{body}</main></body></html>"
    );
    let mut context = Context::from_html(url, &markup);
    context.robots_txt = Some("User-agent: *\nDisallow:\n".into());
    context
        .headers
        .insert("content-type".into(), "text/html".into());
    context
}

fn audit(pages: Vec<Context>, rules: &[&str], render: bool) -> (Value, Value) {
    audit_on_device(pages, rules, render, false)
}

fn audit_on_device(
    pages: Vec<Context>,
    rules: &[&str],
    render: bool,
    mobile: bool,
) -> (Value, Value) {
    let mut config = default_config();
    config["rules"]["enable"] = json!(rules);
    config["external_links"]["enabled"] = json!(false);
    let opts = AuditOptions {
        url: ENTRY.into(),
        crawl: pages.len() > 1,
        measure_cwv: render,
        mobile,
        save: false,
        ..AuditOptions::default()
    };
    let collected = Collected {
        attempted: pages.len(),
        pages,
        ..Collected::default()
    };
    let report =
        analyze_contexts_configured(&opts, &config, collected, Arc::default(), |_| {}).unwrap();
    assert_eq!(report["run"]["scoringVersion"], 11);
    (report, config)
}

fn finding<'a>(report: &'a Value, rule: &str, page: &str) -> &'a Value {
    report["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|category| category["results"].as_array().unwrap())
        .find(|row| row["ruleId"] == rule && row["details"]["pageUrl"] == page)
        .unwrap_or_else(|| panic!("missing {rule} on {page}"))
}

fn score(report: &Value) -> f64 {
    report["overallScoreExact"]
        .as_f64()
        .expect("a measured subset score")
}

fn near(observed: f64, expected: f64) {
    assert!(
        (observed - expected).abs() < 1e-8,
        "{observed} != {expected}"
    );
}

fn capture(mut context: Context, status: u16) -> Context {
    context.rendered_html = Some(context.html.clone());
    context.render_diagnostics = Some(json!({
        "documentUrl": context.url.as_str(), "documentStatus": status,
    }));
    context
}

#[test]
fn named_button_changes_score_but_a_page_without_controls_does_not_vote() {
    let rules = ["a11y-button-name"];
    let ticket = "<button type='submit' id='ticket'>Book a ticket</button>";
    let no_name = "<button type='submit' id='ticket'></button>";
    let (healthy, _) = audit(vec![page(ENTRY, "", ticket)], &rules, false);
    near(score(&healthy), 100.);
    let (broken, _) = audit(vec![page(ENTRY, "", no_name)], &rules, false);
    near(score(&broken), 0.);
    let (mixed, _) = audit(
        vec![page(ENTRY, "", no_name), page(EXHIBIT, "", ticket)],
        &rules,
        false,
    );
    let (with_irrelevant, _) = audit(
        vec![
            page(ENTRY, "", no_name),
            page(EXHIBIT, "", ticket),
            page("https://museum.example/location", "", "<p>Pier 1</p>"),
        ],
        &rules,
        false,
    );
    near(score(&mixed), 50.);
    near(score(&with_irrelevant), score(&mixed));
    assert!(
        finding(
            &with_irrelevant,
            rules[0],
            "https://museum.example/location"
        )["score"]
            .is_null()
    );
}

#[test]
fn native_button_names_do_not_replace_names_of_additional_widgets() {
    let rule = "a11y-aria-labels";
    let tab = |label| {
        let body = format!(
            "<div role='tablist' aria-label='Visitor information'><span role='tab' aria-selected='true' {label}></span></div>"
        );
        audit(vec![page(ENTRY, "", &body)], &[rule], false).0
    };
    let named = tab("aria-label='Admissions'");
    let unnamed = tab("");
    let (native, _) = audit(
        vec![page(ENTRY, "", "<button>Book a ticket</button>")],
        &[rule],
        false,
    );
    near(score(&named), 100.);
    near(score(&unnamed), 0.);
    assert!(finding(&native, rule, ENTRY)["score"].is_null());
}

#[test]
fn repeated_canonical_declarations_and_observed_variant_mismatches_share_one_budget() {
    let declarations = |first: &str, second: Option<&str>| {
        let mut markup = format!("<link rel='canonical' href='{first}'>");
        if let Some(second) = second {
            markup.push_str(&format!("<link rel='canonical' href='{second}'>"));
        }
        markup
    };
    let doc = |first, second| page(ENTRY, &declarations(first, second), "<p>Exhibits</p>");
    let multiple = "core-canonical-multiple";
    let (agree, _) = audit(vec![doc(ENTRY, Some(ENTRY))], &[multiple], false);
    let (differ, _) = audit(vec![doc(ENTRY, Some(EXHIBIT))], &[multiple], false);
    near(score(&agree), 50.);
    near(score(&differ), 0.);

    let js = "js-canonical-mismatch";
    let mobile = "mobile-parity-canonical";
    let check = |rendered_target, mobile_target, mobile_status, rules: &[&str]| {
        let mut context = capture(doc(ENTRY, None), 200);
        context.rendered_html = Some(doc(rendered_target, None).html);
        context.mobile_html = Some(doc(mobile_target, None).html);
        context.probes = Some(json!({"mobileLayout": {
            "viewportWidth":390, "documentWidth":390, "clipped":false,
            "documentStatus":mobile_status, "documentUrl":ENTRY,
        }}));
        audit_on_device(vec![context], rules, true, true).0
    };
    near(score(&check(ENTRY, ENTRY, 200, &[js])), 100.);
    near(score(&check(EXHIBIT, EXHIBIT, 200, &[js])), 0.);
    near(score(&check(ENTRY, ENTRY, 200, &[mobile])), 100.);
    near(score(&check(ENTRY, EXHIBIT, 200, &[mobile])), 0.);
    let failed_mobile = check(ENTRY, EXHIBIT, 503, &[mobile]);
    assert!(finding(&failed_mobile, mobile, ENTRY)["score"].is_null());
    let both = check(EXHIBIT, ENTRY, 200, &[js, mobile]);
    near(score(&both), 0.);
    let core = both["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["categoryId"] == "core")
        .unwrap();
    assert_eq!(core["scoreCoverage"]["measuredObservations"], 1);
}

#[test]
fn a_recognized_session_url_marker_is_distinct_from_an_ambiguous_identifier() {
    let rule = "url-session-ids";
    let run = |query: &str| {
        let url = format!("{ENTRY}{query}");
        audit(vec![page(&url, "", "<p>Exhibits</p>")], &[rule], false).0
    };
    let clean = run("?view=map");
    let recognized = run("?jsessionid=example-fixture");
    let ambiguous = run("?sid=exhibit-catalog-number");
    near(score(&clean), 100.);
    near(score(&recognized), 0.);
    assert!(ambiguous["overallScoreExact"].is_null());
}

#[test]
fn repair_prevalence_changes_scores_without_crawl_order_or_population_artifacts() {
    let run = |failures, count, reverse| {
        let mut pages = (0..count)
            .map(|index| {
                let url = if index == 0 {
                    ENTRY.into()
                } else {
                    format!("{ENTRY}admissions/{index}")
                };
                let label = if index < failures {
                    ""
                } else {
                    "<label for='visitors'>Visitors</label>"
                };
                page(
                    &url,
                    "",
                    &format!("<form>{label}<input id='visitors' type='number'></form>"),
                )
            })
            .collect::<Vec<_>>();
        if reverse {
            pages.reverse();
        }
        audit(pages, &["a11y-form-labels"], false).0
    };
    for (prev, expected) in [(0, 100.), (1, 99.), (10, 90.), (50, 50.), (100, 0.)] {
        let report = run(prev, 100, false);
        near(score(&report), expected);
    }
    near(score(&run(1, 10, true)), score(&run(10, 100, false)));
    near(score(&run(10, 100, true)), score(&run(10, 100, false)));
}

#[test]
fn repeated_origin_observations_cannot_multiply_a_sitemap_date_fault() {
    let rule = "crawl-sitemap-lastmod";
    let with_sitemap = |url: &str, home: &str, lastmod: &str| {
        let mut context = page(url, "", "<p>Exhibits</p>");
        context.sitemap_entries = Arc::new(vec![json!({"loc":home,"lastmod":lastmod})]);
        context.sitemap_content = Some(Arc::from(format!(
            "<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'><url><loc>{home}</loc><lastmod>{lastmod}</lastmod></url></urlset>"
        )));
        context
    };
    let run = |repeat: usize| {
        let gallery = "https://gallery.example/";
        let valid = with_sitemap(gallery, gallery, "2020-07-14");
        let mut pages = vec![valid];
        for n in 0..repeat {
            let url = if n == 0 {
                ENTRY.to_owned()
            } else {
                format!("{ENTRY}room/{n}")
            };
            pages.push(with_sitemap(&url, ENTRY, "2020-02-31"));
        }
        audit(pages, &[rule], false).0
    };
    let once = run(1);
    let repeated = run(10);
    near(score(&once), 95.);
    near(score(&once), score(&repeated));
}

#[test]
fn unrelated_zoom_and_form_defects_cannot_replace_one_another() {
    let rules = ["a11y-form-labels", "a11y-zoom-disabled"];
    let run = |labels_ok, zoom_ok| {
        let head = if zoom_ok {
            "<meta name='viewport' content='width=device-width, initial-scale=1'>"
        } else {
            "<meta name='viewport' content='width=device-width, user-scalable=no, maximum-scale=1'>"
        };
        let body = if labels_ok {
            "<form><label for='guests'>Guests</label><input id='guests' type='number'></form>"
        } else {
            "<form><input id='guests' type='number'></form>"
        };
        audit(vec![page(ENTRY, head, body)], &rules, false).0
    };
    let healthy = score(&run(true, true));
    let zoom = score(&run(true, false));
    let labels = score(&run(false, true));
    let both = score(&run(false, false));
    near(healthy, 100.);
    near(zoom, 50.);
    near(labels, 50.);
    near(both, 0.);
    for form_weight in [8., 10., 12.] {
        for zoom_weight in [8., 10., 12.] {
            let total = form_weight + zoom_weight;
            let only_form_fault = 100. * zoom_weight / total;
            let only_zoom_fault = 100. * form_weight / total;
            for partial_repair in [only_form_fault, only_zoom_fault] {
                assert!(both < partial_repair && partial_repair < healthy);
            }
        }
    }
}

#[test]
fn severity_order_survives_independent_twenty_percent_category_weight_changes() {
    let rules = [
        "core-title-present",
        "a11y-form-labels",
        "security-x-content-type-options",
    ];
    let run = |labels_ok, mime_header_ok| {
        let label = if labels_ok {
            "<label for='visitors'>Visitors</label>"
        } else {
            ""
        };
        let mut context = page(
            ENTRY,
            "",
            &format!("<form>{label}<input id='visitors' type='number'></form>"),
        );
        if mime_header_ok {
            context
                .headers
                .insert("x-content-type-options".into(), "nosniff".into());
        }
        audit(vec![context], &rules, false).0
    };
    let profiles = [
        run(true, true),
        run(false, true),
        run(true, false),
        run(false, false),
    ];
    let manually_computed = [100., 100. * 17. / 22., 100. * 19. / 22., 100. * 14. / 22.];
    for (profile, expected) in profiles.iter().zip(manually_computed) {
        near(score(profile), expected);
    }
    let categories = ["core", "a11y", "security"];
    let points = profiles.each_ref().map(|report| {
        categories.map(|id| {
            report["categoryResults"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["categoryId"] == id)
                .unwrap()["scoreExact"]
                .as_f64()
                .unwrap()
        })
    });
    let reweight = |weights: [f64; 3]| {
        points.map(|scores| {
            scores
                .into_iter()
                .zip(weights)
                .map(|(score, weight)| score * weight)
                .sum::<f64>()
                / weights.into_iter().sum::<f64>()
        })
    };
    let original = [14., 5., 3.];
    for (observed, expected) in profiles.iter().map(score).zip(reweight(original)) {
        near(observed, expected);
    }
    for core in [0.8, 1., 1.2] {
        for accessibility in [0.8, 1., 1.2] {
            for security in [0.8, 1., 1.2] {
                let [healthy, unlabeled, unprotected, both] =
                    reweight([14. * core, 5. * accessibility, 3. * security]);
                near(healthy, 100.);
                assert!(unlabeled < healthy && unprotected < healthy);
                assert!(both < unlabeled && both < unprotected);
            }
        }
    }
}

#[test]
fn measured_https_header_repairs_can_change_distinct_scored_criteria() {
    for (id, name, invalid, valid) in [
        (
            "security-x-frame-options",
            "x-frame-options",
            "same-origin",
            "DENY",
        ),
        (
            "security-hsts",
            "strict-transport-security",
            "max-age=tomorrow",
            "max-age=31536000",
        ),
        (
            "security-coop",
            "cross-origin-opener-policy",
            "same-site",
            "same-origin",
        ),
        (
            "security-info-disclosure",
            "server",
            "MuseumRelay/2.5.31",
            "MuseumRelay",
        ),
        (
            "security-referrer-policy",
            "referrer-policy",
            "unsafe-url",
            "strict-origin-when-cross-origin",
        ),
    ] {
        let run = |value: &str| {
            let mut context = page(ENTRY, "", "<p>Daily admissions</p>");
            context.headers.insert(name.into(), value.into());
            audit(vec![context], &[id], false).0
        };
        let broken = run(invalid);
        let repaired = run(valid);
        let bad = finding(&broken, id, ENTRY);
        let good = finding(&repaired, id, ENTRY);
        assert_eq!(bad["scoringRole"], "measured", "{id}: {bad}");
        assert_eq!(good["scoringRole"], "measured", "{id}: {good}");
        assert!(score(&broken) < score(&repaired), "{id}");
    }
}

#[test]
fn declared_script_restrictions_need_an_enforced_policy_to_score() {
    let rule = "security-csp-xss";
    let strong = "default-src 'self'; script-src 'self'; base-uri 'none'";
    let weak = "default-src 'self'; script-src *; base-uri 'none'";
    let run = |header: &str, value: &str| {
        let mut context = page(ENTRY, "", "<p>Daily admissions</p>");
        context.headers.insert(header.into(), value.into());
        audit(vec![context], &[rule], false).0
    };
    let limited = run("content-security-policy", strong);
    let accepting_arbitrary_origins = run("content-security-policy", weak);
    let report_only = run("content-security-policy-report-only", strong);
    near(score(&limited), 100.);
    near(score(&accepting_arbitrary_origins), 0.);
    assert!(finding(&report_only, rule, ENTRY)["score"].is_null());
}

#[test]
fn server_latency_is_measured_in_static_scope_without_double_counting_the_same_sample() {
    let latency = ["perf-response-time", "technical-timeout"];
    let run = |ms, rules: &[&str]| {
        let mut context = page(ENTRY, "", "<p>Exhibit hours</p>");
        context.response_time_ms = ms;
        audit(vec![context], rules, false).0
    };
    for rule in latency {
        let absent = run(0., &[rule]);
        assert_eq!(finding(&absent, rule, ENTRY)["scoringRole"], "unmeasured");
        let fast = run(0.125, &[rule]);
        let row = finding(&fast, rule, ENTRY);
        assert_eq!(row["details"]["responseTimeMs"], 0.125);
        assert_eq!(row["scoringRole"], "measured");
        near(score(&fast), 100.);
        near(score(&run(200., &[rule])), 100.);
        near(score(&run(12_000., &[rule])), 0.);
    }
    let both = run(12_000., &latency);
    let performance = both["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["categoryId"] == "perf")
        .unwrap();
    assert_eq!(performance["scoreCoverage"]["measuredObservations"], 1);
    near(score(&both), 0.);
}

#[test]
fn absent_optional_video_schema_and_locale_features_do_not_award_points() {
    let rules = ["a11y-video-captions", "schema-valid", "i18n-hreflang"];
    let (report, _) = audit(vec![page(ENTRY, "", "<p>Open Friday</p>")], &rules, false);
    for id in rules {
        let row = finding(&report, id, ENTRY);
        assert!(
            row["score"].is_null(),
            "absence supplied points for {id}: {row}"
        );
    }
    assert!(report["overallScoreExact"].is_null());

    let (report, _) = audit(
        vec![page(
            ENTRY,
            "",
            "<video autoplay muted loop playsinline aria-hidden='true' src='/silent-background.webm'></video>",
        )],
        &["a11y-video-captions"],
        false,
    );
    assert!(finding(&report, "a11y-video-captions", ENTRY)["score"].is_null());
}

#[test]
fn four_observed_caption_defects_do_not_become_ninety_six_passes() {
    let rule = "a11y-video-captions";
    let run = |fixed_count| {
        let pages = (0..100)
            .map(|index| {
                let url = if index == 0 {
                    ENTRY.into()
                } else {
                    format!("{ENTRY}admissions/{index}")
                };
                let capped = index < 4;
                let fixed = index < fixed_count;
                let body = if !capped {
                    "<p>Daily admissions</p>"
                } else if fixed {
                    "<video controls src='/spoken-directions.webm'><track kind='captions' srclang='en' src='/directions.vtt'></video>"
                } else {
                    "<video controls src='/spoken-directions.webm'></video>"
                };
                let mut context = capture(page(&url, "", body), 200);
                // Include decoded audio evidence only for the four video pages.
                context.probes = Some(json!({"captionAudio": {
                    "checked":u8::from(capped), "missing":u8::from(capped && !fixed), "unknown":0,
                }}));
                context
            })
            .collect();
        audit(pages, &[rule], true).0
    };
    near(score(&run(0)), 0.);
    near(score(&run(2)), 50.);
    near(score(&run(4)), 100.);
}

#[test]
fn static_layout_hints_do_not_substitute_for_measured_accessibility() {
    let rules = ["a11y-color-contrast", "mobile-horizontal-scroll"];
    let page = page(
        ENTRY,
        "<meta name='viewport' content='width=device-width'>",
        "<table style='width: 900px'><tr><td style='color: lightgray; background: white'>Hours</td></tr></table>",
    );
    let (report, _) = audit(vec![page], &rules, false);
    for id in rules {
        let row = finding(&report, id, ENTRY);
        assert!(
            row["score"].is_null(),
            "static heuristic became a verified score: {row}"
        );
    }
}

#[test]
fn mobile_scroll_responsive_images_do_not_imply_overflow() {
    let rule = "mobile-horizontal-scroll";
    let head = r#"<meta name="viewport" content="width=device-width, initial-scale=1">
        <style>img { max-width: 100%; height: auto; }</style>"#;
    let image = r#"<img src="hero.webp" width="1920" height="1080"
        srcset="hero-640.webp 640w, hero.webp 1920w" sizes="100vw" alt="Hero">"#;
    for (head, body) in [
        (head, image.to_owned()),
        (head, image.repeat(2)),
        (
            "",
            "<img width='800' style='width:100%'><img width='900' style='max-width: 100%'>".into(),
        ),
    ] {
        let (report, _) = audit(vec![page(ENTRY, head, &body)], &[rule], false);
        let row = finding(&report, rule, ENTRY);
        assert_eq!(row["status"], "pass", "{row}");
        assert!(row["details"]["issues"].is_null());
        assert!(row["details"]["renderedOverflow"].is_null());
        assert!(row["score"].is_null());
    }
}

#[test]
fn mobile_scroll_counts_distinct_elements_and_keeps_fixed_width_evidence() {
    let rule = "mobile-horizontal-scroll";
    let run = |body: &str| audit(vec![page(ENTRY, "", body)], &[rule], false).0;
    for (body, cause) in [
        (r#"<img src="hero.webp" width="1920">"#, r#"width="1920""#),
        (
            r#"<img width="800" srcset="hero.webp 800w">"#,
            r#"width="800""#,
        ),
        (r#"<img width="800" sizes="100vw">"#, r#"width="800""#),
        (
            r#"<style>.fluid { max-width:100% }</style><img width="800" srcset="hero.webp 800w" sizes="100vw">"#,
            r#"width="800""#,
        ),
        (
            r#"<style>img.hero { width: 820px }</style><img class="hero" srcset="hero.webp 800w">"#,
            "width: 820px",
        ),
        (
            r#"<img width="1920" srcset="hero.webp 1920w" sizes="100vw" style="width:920px">"#,
            "width: 920px",
        ),
        (
            r#"<iframe width="900" style="width:800px"></iframe>"#,
            "width: 800px",
        ),
    ] {
        let report = run(body);
        let row = finding(&report, rule, ENTRY);
        assert_eq!(row["status"], "warn", "{row}");
        assert_eq!(row["details"]["totalIssues"], 1, "{row}");
        assert_eq!(row["details"]["issues"][0]["cause"], cause);
        assert!(row["score"].is_null());
    }
    for (count, status) in [(2, "warn"), (3, "fail")] {
        let report = run(&"<iframe width='900'></iframe>".repeat(count));
        let row = finding(&report, rule, ENTRY);
        assert_eq!(row["status"], status);
        assert_eq!(row["details"]["totalIssues"], count);
        assert!(row["score"].is_null());
    }
}

#[test]
fn a_verified_mobile_viewport_changes_the_score_only_for_the_rendered_origin() {
    let rule = "mobile-horizontal-scroll";
    let run = |body: &str, document_width, origin, clipped, blocked| {
        let mut context = capture(page(ENTRY, "", body), 200);
        context.render_diagnostics.as_mut().unwrap()["mobileBlockedRequestCount"] = json!(blocked);
        context.mobile_html = context.rendered_html.clone();
        context.probes = Some(json!({"mobileLayout": {
            "viewportWidth":390, "documentWidth":document_width,
            "documentStatus":200, "documentUrl":origin, "clipped":clipped,
        }}));
        audit_on_device(vec![context], &[rule], true, true).0
    };
    let wide = "<img width='900' src='hero.webp'>";
    let fits = run(wide, 390, ENTRY, false, 0);
    let overflow = run(wide, 720, ENTRY, false, 0);
    for (report, status, measured) in [(&fits, "pass", false), (&overflow, "fail", true)] {
        let row = finding(report, rule, ENTRY);
        assert_eq!(row["status"], status);
        assert_eq!(row["details"]["staticStatus"], "warn");
        assert_eq!(row["details"]["totalIssues"], 1);
        assert_eq!(row["details"]["renderedOverflow"], measured);
        near(score(report), if measured { 0. } else { 100. });
    }
    let unexpected = run("<p>Reserve tickets</p>", 720, ENTRY, false, 0);
    let row = finding(&unexpected, rule, ENTRY);
    assert_eq!(row["details"]["staticStatus"], "pass");
    assert_eq!(row["status"], "fail");
    near(score(&unexpected), 0.);
    for report in [
        run(wide, 720, "https://gallery.example/", false, 0),
        run(wide, 720, ENTRY, true, 0),
        run(wide, 0, ENTRY, false, 0),
        run(wide, 390, ENTRY, false, 1),
    ] {
        let row = finding(&report, rule, ENTRY);
        assert_eq!(row["status"], "warn");
        assert!(row["details"]["renderedOverflow"].is_null());
        assert!(row["score"].is_null());
    }
}

#[test]
fn rendered_contrast_defect_is_measured_but_manual_review_cannot_award_a_pass() {
    let id = "a11y-color-contrast";
    let case = |kind: &str, color, document_status| {
        let mut context = capture(
            page(
                ENTRY,
                "",
                &format!("<p id='hours' style='color:{color};background:#fff'>Hours</p>"),
            ),
            document_status,
        );
        let result = json!({
            "id":"color-contrast", "impact":"serious", "tags":["wcag143"],
            "nodes":1, "targets":["#hours"],
        });
        context.probes = Some(json!({"axe": {
            "version":"4.10.3", "violations":[], "passes":[], "incomplete":[], "inapplicable":[],
        }}));
        context.probes.as_mut().unwrap()["axe"][kind] = match kind {
            "passes" | "inapplicable" => json!(["color-contrast"]),
            _ => json!([result]),
        };
        audit(vec![context], &[id], true).0
    };
    let defect = case("violations", "#ccc", 200);
    assert!(
        finding(&defect, id, ENTRY)["score"]
            .as_f64()
            .is_some_and(|value| value < 100.)
    );
    let good = case("passes", "#111", 200);
    near(score(&good), 100.);
    let incomplete = case("incomplete", "#ccc", 200);
    let row = finding(&incomplete, id, ENTRY);
    assert_eq!(row["status"], "not-measured");
    assert_eq!(row["reason"], "could-not-verify");
    assert_eq!(row["details"]["review"]["targets"][0], "#hours");
    assert!(finding(&incomplete, id, ENTRY)["score"].is_null());
    assert_ne!(incomplete["scoreReliability"]["state"], "measured");
    let error_template = case("violations", "#ccc", 404);
    assert!(finding(&error_template, id, ENTRY)["score"].is_null());
}

#[test]
fn a_verified_motion_defect_changes_category_health_without_awarding_irrelevant_passes() {
    let rule = "a11y-axe-media";
    let run = |motion_fault| {
        let body = if motion_fault {
            "<blink>Harbor ticket availability</blink>"
        } else {
            "<p>Harbor ticket availability</p>"
        };
        let mut context = capture(page(ENTRY, "", body), 200);
        let violations = if motion_fault {
            json!([{"id":"blink", "impact":"serious", "tags":["wcag222"], "nodes":1, "targets":["blink"]}])
        } else {
            json!([])
        };
        context.probes = Some(json!({"axe": {
            "version":"4.14.1", "violations":violations, "incomplete":[],
            "passes":["color-contrast"],
            "inapplicable":if motion_fault { json!([]) } else { json!(["blink", "marquee", "no-autoplay-audio"]) },
        }}));
        audit(vec![context], &[rule, "a11y-color-contrast"], true).0
    };
    let steady = run(false);
    let blinking = run(true);
    assert!(finding(&steady, rule, ENTRY)["score"].is_null());
    assert_eq!(finding(&blinking, rule, ENTRY)["score"], 0);
    near(score(&steady), 100.);
    near(score(&blinking), 50.);
}

#[test]
fn a_descriptive_text_heuristic_does_not_override_a_measured_accessible_link_name() {
    let rule = "a11y-link-text";
    let example = |body: &str, pass: bool| {
        let context = page(ENTRY, "", body);
        let mut context = capture(context, 200);
        context.probes = Some(json!({"axe": {
            "version":"4.10.3",
            "passes":if pass { json!(["link-name"]) } else { json!([]) },
            "incomplete":[], "inapplicable":[],
            "violations":if pass { json!([]) } else { json!([{
                "id":"link-name", "impact":"serious", "tags":["wcag244"],
                "nodes":1, "targets":["#details"],
            }]) },
        }}));
        audit(vec![context], &[rule], true).0
    };
    let named = example("<a href='/details' id='details'>Read more</a>", true);
    let unnamed = example("<a href='/details' id='details'></a>", false);
    assert_eq!(finding(&named, rule, ENTRY)["status"], "warn");
    assert!(finding(&named, rule, ENTRY)["details"]["genericLinks"].is_array());
    near(score(&named), 100.);
    near(score(&unnamed), 0.);
}

#[test]
fn valid_browser_durations_can_differ_within_the_same_warning_band() {
    let fcp = |duration, status| {
        let mut context = capture(page(ENTRY, "", "<p>Tickets at the pier</p>"), status);
        context.cwv = Some(json!({"fcp":duration}));
        audit(vec![context], &["cwv-fcp"], true)
    };
    let (faster, _) = fcp(2050, 200);
    let (slower, _) = fcp(2700, 200);
    let (failed_capture, config) = fcp(2050, 503);
    let rule = "cwv-fcp";
    assert_eq!(finding(&faster, rule, ENTRY)["status"], "warn");
    assert_eq!(finding(&slower, rule, ENTRY)["status"], "warn");
    near(score(&faster), 89.58);
    near(score(&slower), 62.50);
    assert!(score(&faster) > score(&slower));
    assert!(finding(&failed_capture, rule, ENTRY)["score"].is_null());
    assert_eq!(
        result_gate(&failed_capture, &config, Some(1.), None)["exitCode"],
        1
    );
}

#[test]
fn indexing_cap_never_counts_a_defect_again_when_quality_is_already_lower() {
    let run = |blocked| {
        let mut entry = page(ENTRY, "", "<form><input id='one'></form>");
        let mut listing = page(
            EXHIBIT,
            if blocked {
                "<meta name='robots' content='noindex'>"
            } else {
                ""
            },
            "<form><input id='two'></form>",
        );
        let mut directions = page(
            "https://museum.example/directions",
            "",
            "<form><label for='three'>Driving distance</label><input id='three'></form>",
        );
        let sitemap = Arc::new(vec![
            ENTRY.into(),
            EXHIBIT.into(),
            directions.url.to_string(),
        ]);
        entry.sitemap_urls = sitemap.clone();
        listing.sitemap_urls = sitemap.clone();
        directions.sitemap_urls = sitemap;
        audit(
            vec![entry, listing, directions],
            &["a11y-form-labels"],
            false,
        )
        .0
    };
    let base = run(false);
    let blocked = run(true);
    near(score(&base), 100. / 3.);
    near(score(&blocked), score(&base));
    assert_eq!(blocked["scoreReliability"]["blockedBy"]["noindex"], 1);
}

#[test]
fn different_foundational_blockers_count_once_per_url_and_use_the_tightest_cap() {
    let archive = "https://museum.example/previous-archive";
    let sitemap = Arc::new(vec![ENTRY.into(), EXHIBIT.into(), archive.into()]);
    let mut entry = page(
        ENTRY,
        "<meta name='robots' content='noindex'>",
        "<p>Daily admissions</p>",
    );
    let mut removed = page(archive, "", "<p>Archive removed</p>");
    removed.status = 410;
    let mut exhibit = page(EXHIBIT, "", "<p>Harbor exhibit</p>");
    entry.robots_txt = Some("User-agent: *\nDisallow: /$\n".into());
    entry.sitemap_urls = sitemap.clone();
    removed.sitemap_urls = sitemap.clone();
    exhibit.sitemap_urls = sitemap;
    let (report, _) = audit(
        vec![entry, removed, exhibit],
        &["core-title-present"],
        false,
    );
    assert_eq!(report["scoreReliability"]["blockedPages"], 2);
    let caps = report["scoreCap"]["caps"].as_array().unwrap();
    let cap = |id: &str| {
        caps.iter().find(|row| row["id"] == id).unwrap()["ceiling"]
            .as_f64()
            .unwrap()
    };
    near(cap("entry-eligibility"), 49.);
    near(cap("public-prevalence"), 100. / 3.);
    near(score(&report), 100. / 3.);
}

#[test]
fn applicable_authorship_matters_without_treating_functional_pages_as_articles() {
    let rule = "eeat-author-byline";
    let article = "<article><h2>Harbor archive restoration</h2><p>We restored the hand-drawn ferry maps.</p></article>";
    let byline = "<meta name='author' content='Ari Daryan'>";
    let (with_author, _) = audit(vec![page(ENTRY, byline, article)], &[rule], false);
    let (without_author, _) = audit(vec![page(ENTRY, "", article)], &[rule], false);
    let (including_calculator, _) = audit(
        vec![
            page(ENTRY, "", article),
            page(
                EXHIBIT,
                "",
                "<label for='qty'>Quantity</label><input id='qty'><button>Estimate ticket price</button>",
            ),
        ],
        &[rule],
        false,
    );
    assert!(score(&with_author) > score(&without_author));
    assert!(finding(&including_calculator, rule, EXHIBIT)["score"].is_null());
    near(score(&including_calculator), score(&without_author));
}

#[test]
fn authored_schema_drift_matters_but_training_policy_is_neutral() {
    let rules = ["geo-schema-drift", "geo-ai-bot-access"];
    let run = |headline, opt_out| {
        let head = format!(
            "<script type='application/ld+json'>{{\"@context\":\"https://schema.org\",\"@type\":\"Article\",\"@id\":\"{ENTRY}#article\",\"headline\":\"{headline}\",\"author\":{{\"@type\":\"Person\",\"name\":\"Ari Daryan\"}}}}</script>"
        );
        let mut context = page(
            ENTRY,
            &head,
            "<article><p>By Ari Daryan</p><p>Tickets available.</p></article>",
        );
        if opt_out {
            context.robots_txt =
                Some("User-agent: *\nDisallow:\nUser-agent: GPTBot\nDisallow: /\n".into());
        }
        audit(vec![context], &rules, false).0
    };
    let aligned = run("Harbor museum tickets", false);
    let opt_out = run("Harbor museum tickets", true);
    let drifted = run("Forest lodge vacancies", false);
    near(score(&aligned), score(&opt_out));
    assert!(score(&aligned) > score(&drifted));
}

#[test]
fn only_authored_and_verifiably_resolved_geo_references_participate() {
    let rule = "geo-llms-txt";
    let server = Server::new(|request| {
        let link = match request.path.as_str() {
            "/working" => "<link rel='llms' href='/llms.txt'>",
            "/retired" => "<link rel='llms' href='/gone.txt'>",
            "/unknown" => "<link rel='llms' href='/maintenance.txt'>",
            "/optional" => "",
            "/llms.txt" => {
                return Response::new(200, "# Harbor archive notes\n\nCatalogue details\n")
                    .header("Content-Type", "text/plain");
            }
            "/robots.txt" => return Response::new(200, "User-agent: *\nDisallow:\n"),
            "/maintenance.txt" => return Response::new(500, "Unavailable"),
            _ => return Response::new(404, "Missing"),
        };
        Response::html(format!(
            "<!doctype html><html lang='en'><head><title>Catalog</title>{link}</head><body><main>Harbor archive</main></body></html>"
        ))
    });
    let mut config = default_config();
    config["_runtime"]["network"]["allowedOrigins"] = json!([server.base]);
    config["rules"]["enable"] = json!([rule]);
    config["external_links"]["enabled"] = json!(false);
    for (path, role, points) in [
        ("/working", "measured", json!(100)),
        ("/retired", "measured", json!(90)),
        ("/unknown", "unmeasured", Value::Null),
        ("/optional", "not-applicable", Value::Null),
    ] {
        let url = server.url(path);
        let report = audit_configured(
            &AuditOptions {
                url: url.clone(),
                timeout: 3_000,
                save: false,
                ..Default::default()
            },
            &config,
            Arc::default(),
            |_| {},
        )
        .unwrap();
        let row = finding(&report, rule, &url);
        assert_eq!(row["scoringRole"], role, "{row}");
        assert_eq!(row["score"], points, "{row}");
    }
    assert!(server.count("/llms.txt") > 0);
    assert!(server.count("/maintenance.txt") > 0);
}

#[test]
fn declared_cookie_choice_controls_score_above_accept_only_without_claiming_compliance() {
    let rule = "legal-cookie-consent";
    let run = |control: &str| {
        let body = format!(
            "<dialog open aria-label='Cookie choices'><form method='dialog'>\
             <button value='accept-all'>Accept all cookies</button>{control}</form></dialog>"
        );
        audit(vec![capture(page(ENTRY, "", &body), 200)], &[rule], true).0
    };
    let both = run("<button value='reject-all'>Decline optional cookies</button>");
    let only_accept = run("");
    let hidden_decline = run("<button hidden value='reject-all'>Decline optional cookies</button>");
    let disabled_decline =
        run("<button disabled value='reject-all'>Decline optional cookies</button>");
    let unnamed_decline = run("<button value='reject-all'></button>");
    assert!(score(&both) > score(&only_accept));
    near(score(&hidden_decline), score(&only_accept));
    near(score(&disabled_decline), score(&only_accept));
    near(score(&unnamed_decline), score(&only_accept));

    let (inventory_only, _) = audit(
        vec![capture(
            page(ENTRY, "", "<script src='/analytics-prod.js'></script>"),
            200,
        )],
        &[rule],
        true,
    );
    assert!(finding(&inventory_only, rule, ENTRY)["score"].is_null());
}

#[test]
fn uncertain_scored_subset_cannot_be_a_headline_or_pass_a_numeric_gate() {
    let (report, config) = audit(
        vec![page(ENTRY, "", "<p>Admissions desk</p>")],
        &["core-title-present"],
        false,
    );
    let reliability = &report["scoreReliability"];
    assert_eq!(reliability["state"], "incomplete");
    near(reliability["lowerBound"].as_f64().unwrap(), 0.);
    near(reliability["upperBound"].as_f64().unwrap(), 100.);
    let llm = reports::render(&report, "llm").unwrap();
    let opening_element = llm.split_once('>').unwrap().0;
    assert!(opening_element.contains(" scoreHeadlineAvailable=\"false\""));
    assert!(opening_element.contains(" scoreState=\"provisional\""));
    assert!(!opening_element.contains(" score="), "{opening_element}");
    assert!(!opening_element.contains(" grade="), "{opening_element}");
    assert_eq!(result_gate(&report, &config, Some(1.), None)["exitCode"], 1);
}

#[test]
fn different_scoring_models_preserve_history_without_numeric_deltas() {
    let (template, _) = audit(vec![page(ENTRY, "", "")], &["core-title-present"], false);
    assert_eq!(template["run"]["scoringVersion"], 11);
    let snapshot = |model, value, day| {
        let mut report = template.clone();
        report["run"]["scoringVersion"] = json!(model);
        report["overallScore"] = json!(value);
        report["overallScoreExact"] = json!(f64::from(value));
        report["scoreReliability"]["state"] = json!("measured");
        report["scoreReliability"]["restrictedRuleSelection"] = json!(false);
        report["scoreReliability"]["lowerBound"] = json!(f64::from(value));
        report["scoreReliability"]["upperBound"] = json!(f64::from(value));
        report["categoryResults"][0]["score"] = json!(value);
        report["categoryResults"][0]["scoreExact"] = json!(f64::from(value));
        report["categoryResults"][0]["scoreState"] = json!("measured");
        report["timestamp"] = json!(format!("2026-02-{day:02}T00:00:00.000Z"));
        report
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path().join("audits.db")).unwrap();
    let mut old_report = snapshot(10, 92, 1);
    let old_advisory = json!({
        "ruleId":"geo-schema-drift", "status":"fail", "message":"Recorded schema difference",
        "advisory":true, "weight":0, "score":null, "scoringRole":"advisory",
        "details":{"pageUrl":ENTRY,"recordedMarker":"original evidence"},
    });
    old_report["categoryResults"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "categoryId":"geo", "score":null, "scoreExact":null, "advisoryCount":1,
            "results":[old_advisory],
        }));
    let old = store.save(&old_report, "cli").unwrap();
    let current = store.save(&snapshot(11, 80, 2), "cli").unwrap();
    let result = store.compare(&current, Some(&old)).unwrap();
    assert_eq!(result["scoringModelChanged"], true);
    assert!(result["scoreDelta"].is_null());
    assert!(
        result["categoryDeltas"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["delta"].is_null())
    );
    assert_eq!(store.raw(&old).unwrap(), old_report);
    let projected = store.detail(&old).unwrap();
    let recorded = &projected["result"]["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["categoryId"] == "geo")
        .unwrap()["results"][0];
    assert_eq!(recorded["status"], "fail");
    assert_eq!(recorded["advisory"], true);
    assert_eq!(recorded["weight"], 0);
    assert!(recorded["score"].is_null());
    assert_eq!(recorded["details"]["recordedMarker"], "original evidence");
    let repaired = store.save(&snapshot(11, 88, 3), "cli").unwrap();
    let same_model = store.compare(&repaired, Some(&current)).unwrap();
    assert_eq!(same_model["scoringModelChanged"], false);
    near(same_model["scoreDelta"].as_f64().unwrap(), 8.);

    let bounded = |value, day| {
        let mut report = snapshot(11, value, day);
        report
            .as_object_mut()
            .unwrap()
            .remove("scoreHeadlineAvailable");
        report["run"]["crawl"] = json!(true);
        report["run"]["maxDepth"] = json!(0);
        report["scoreReliability"]["crawlScopeLimited"] = json!(true);
        report
    };
    let before = store.save(&bounded(80, 4), "cli").unwrap();
    let after_report = bounded(88, 5);
    let after = store.save(&after_report, "cli").unwrap();
    let explicit = store.compare(&after, Some(&before)).unwrap();
    near(explicit["scoreDelta"].as_f64().unwrap(), 8.);
    let domain = &store.domains().unwrap()[0];
    assert_eq!(domain["latest"]["scoreScopeComparable"], false);
    assert!(domain["scoreDelta"].is_null());
    assert_eq!(store.raw(&after).unwrap(), after_report);
}
