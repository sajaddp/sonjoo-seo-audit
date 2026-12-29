//! Controlled 40-page example of verified defects amid substantial diagnostic evidence.
use serde_json::{Value, json};
use sonjoo::{config, context::Context, engine};
use std::sync::Arc;

const ENTRY: &str = "https://archive.example/";

fn run(repaired: bool) -> Value {
    let public: Arc<Vec<String>> = Arc::new(
        std::iter::once(ENTRY.to_owned())
            .chain((1..32).map(|id| format!("{ENTRY}collections/{id}")))
            .collect(),
    );
    let pages: Vec<_> = (0..40)
        .map(|id| {
            let url = match id {
                0 => ENTRY.to_owned(),
                39 => format!("{ENTRY}account/sign-in"),
                _ => format!("{ENTRY}collections/{id}"),
            };
            let title = format!("Reading room collection {id}");
            let directive = if id >= 32 {
                "<meta name='robots' content='noindex,follow'>"
            } else {
                ""
            };
            let summary = if repaired || id >= 12 {
                format!("<meta name='description' content='Find opening hours and reference material for collection {id}.'>")
            } else {
                String::new()
            };
            let media = if (1..=4).contains(&id) {
                if repaired {
                    "<video src='/assets/guide.webm' controls><track kind='captions' src='/assets/guide.vtt'></video>"
                } else {
                    "<video src='/assets/guide.webm' controls></video>"
                }
            } else {
                ""
            };
            let form = if id == 39 {
                "<form method='post'><label for='password'>Password</label><input id='password' type='password'><button>Sign in</button></form>"
            } else {
                ""
            };
            let markup = format!(
                "<!doctype html><html lang='en'><head><title>{title}</title>{summary}{directive}\
                <meta name='viewport' content='width=device-width, initial-scale=1'></head>\
                <body><main><h1>{title}</h1><p>Visit the reading room for maps, books, and local records.</p>\
                <img src='/assets/reading-room.png' width='800' alt='Reading room entrance'>\
                {media}{form}</main></body></html>"
            );
            let mut context = Context::from_html(&url, &markup);
            context.robots_txt = Some("User-agent: *\nDisallow:\n".into());
            context.sitemap_urls = Arc::clone(&public);
            context.headers.insert("content-type".into(), "text/html".into());
            if repaired || id >= 16 {
                context.headers.insert("x-content-type-options".into(), "nosniff".into());
                context.headers.insert("x-frame-options".into(), "DENY".into());
            }
            context.rendered_html = Some(markup);
            context.render_diagnostics = Some(json!({"documentUrl":url,"documentStatus":200}));
            context.cwv = Some(json!({"fcp":1000,"lcp":1500,"cls":0.04}));
            let contrast_defect = !repaired && (1..=6).contains(&id);
            let video = usize::from((1..=4).contains(&id));
            context.probes = Some(json!({
                "axe":{"version":"controlled-evidence","incomplete":[],"inapplicable":[],
                    "passes":if contrast_defect {json!([])} else {json!(["color-contrast"])},
                    "violations":if contrast_defect {json!([{"id":"color-contrast","impact":"serious","nodes":1}])} else {json!([])}},
                "captionAudio":{"checked":video,"missing":if repaired {0} else {video},"unknown":0}
            }));
            context
        })
        .collect();
    let mut config = config::default_config();
    config["external_links"]["enabled"] = json!(false);
    engine::analyze_contexts_configured(
        &engine::AuditOptions {
            url: ENTRY.into(),
            crawl: true,
            max_pages: 40,
            measure_cwv: true,
            save: false,
            ..Default::default()
        },
        &config,
        engine::Collected {
            attempted: pages.len(),
            pages,
            ..Default::default()
        },
        Arc::default(),
        |_| {},
    )
    .unwrap()
}

fn rows<'a>(audit: &'a Value, rule: &'a str) -> impl Iterator<Item = &'a Value> {
    audit["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|category| category["results"].as_array().unwrap())
        .filter(move |result| result["ruleId"] == rule)
}

#[test]
fn verified_defects_affect_40_page_audit_and_static_geometry_cannot_score() {
    let defective = run(false);
    let repaired = run(true);
    for report in [&defective, &repaired] {
        assert_eq!(report["crawledPages"], 40);
        assert_eq!(report["ruleCoverage"]["selectedRules"], 402);
        assert_eq!(report["scoreReliability"]["unknownApplicabilityPages"], 7);
        assert_eq!(report["scoreReliability"]["notApplicablePages"], 1);
    }
    let score = |report: &Value| report["overallScoreExact"].as_f64().unwrap();
    let gap = score(&repaired) - score(&defective);
    println!(
        "40-page controlled fixture: {} defective, {} repaired, gap {gap} points, contrast and media roles {:?}",
        score(&defective),
        score(&repaired),
        ["a11y-color-contrast", "a11y-video-captions"].map(|rule| {
            rows(&defective, rule)
                .filter(|row| row["scoringRole"] == "measured")
                .count()
        }),
    );
    assert!(gap > 0., "Expected a positive repair gap, got {gap} points");
    assert_eq!(
        rows(&defective, "a11y-color-contrast")
            .filter(|row| row["scoringRole"] == "measured" && row["score"] == 0)
            .count(),
        6
    );
    let media: Vec<_> = rows(&defective, "a11y-video-captions")
        .filter(|row| row["scoringRole"] == "measured")
        .collect();
    assert_eq!(media.len(), 4);
    assert!(media.iter().all(|row| row["score"] == 0));
    assert_eq!(
        rows(&repaired, "a11y-video-captions")
            .filter(|row| row["scoringRole"] == "measured" && row["score"] == 100)
            .count(),
        4
    );
    let overflow: Vec<_> = rows(&defective, "mobile-horizontal-scroll").collect();
    assert_eq!(overflow.len(), 40);
    assert!(overflow.iter().all(
        |row| row["details"]["totalIssues"].as_u64().unwrap_or(0) > 0 && row["score"].is_null()
    ));
}
