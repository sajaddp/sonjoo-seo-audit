//! Regressions that span HTTP collection, rule applicability and report aggregation.
#[allow(dead_code)]
mod network_support;

use network_support::{Response, Server};
use serde_json::{Value, json};
use sonjoo::{config, engine};
use std::sync::Arc;

fn crawl(site: &Server, pages: usize, rules: &[&str]) -> engine::SpooledAudit {
    engine::audit_spooled(
        &engine::AuditOptions {
            url: site.url("/"),
            crawl: true,
            max_pages: pages,
            discover_sitemaps: Some(false),
            measure_cwv: false,
            save: false,
            ..Default::default()
        },
        &config::merge_configs(
            &config::default_config(),
            &json!({
                "rules": {"enable": rules},
                "crawler": {"delay_ms": 0, "per_host_delay_ms": 0},
            }),
        ),
        Arc::default(),
        |_| {},
    )
    .unwrap()
}

fn finding<'a>(report: &'a Value, rule: &str, url: &str) -> &'a Value {
    report["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|category| category["results"].as_array().unwrap())
        .find(|row| row["ruleId"] == rule && row["details"]["pageUrl"] == url)
        .unwrap_or_else(|| panic!("Missing {rule} for {url}"))
}

#[test]
fn linked_error_documents_keep_http_and_source_evidence_but_not_editorial_advice() {
    let site = Server::new(|request| match request.path.as_str() {
        "/" => Response::html(
            "<html lang='en'><head><link rel='icon' href='/favicon.ico'><meta property='og:title' content='News'></head><body><a href='/gone'>Article</a></body></html>",
        ),
        "/gone" => Response::new(404, "<html lang='en'><h1>Not found</h1></html>")
            .header("Content-Type", "text/html"),
        _ => Response::new(404, ""),
    });
    let content = [
        "core-favicon-present",
        "social-og-title",
        "content-word-count",
        "js-rendered-content",
    ];
    let rules = [
        &content[..],
        &[
            "technical-soft-404",
            "technical-4xx-non-404",
            "links-broken-internal",
        ],
    ]
    .concat();
    let report = crawl(&site, 2, &rules).into_value().unwrap();
    let gone = site.url("/gone");
    let entry = site.url("/");
    for rule in content {
        let item = finding(&report, rule, &gone);
        assert_eq!(item["status"], "not-measured", "{item}");
        assert_eq!(item["reason"], "not-applicable");
        assert_eq!(item["scoringRole"], "not-applicable");
        let control = finding(&report, rule, &entry);
        if rule == "js-rendered-content" {
            assert_eq!(control["reason"], "needs-render");
        } else {
            assert_ne!(control["scoringRole"], "not-applicable", "{control}");
        }
    }
    let response = finding(&report, "technical-soft-404", &gone);
    assert_eq!(response["details"]["statusCode"], 404);
    let http = finding(&report, "technical-4xx-non-404", &gone);
    assert_eq!(http["details"]["referringPageSample"], json!([entry]));
    let source = finding(&report, "links-broken-internal", &entry);
    assert_eq!(source["status"], "fail");
    assert_eq!(
        source["details"]["brokenLinks"][0],
        json!({"href":gone, "statusCode":404, "finalUrl":gone})
    );
}

#[test]
fn one_bad_sitemap_target_has_the_same_reach_in_eight_and_nine_page_crawls() {
    const RULE: &str = "crawl-sitemap-non-200";
    for pages in [8, 9] {
        let site = Server::new(move |request| {
            let paths = || {
                ["/".to_owned(), "/gone".to_owned()]
                    .into_iter()
                    .chain((2..pages).map(|n| format!("/article-{n}")))
            };
            match request.path.as_str() {
                "/" => Response::html(
                    paths()
                        .skip(1)
                        .map(|path| format!("<a href='{path}'>Read</a>"))
                        .collect::<String>(),
                ),
                "/sitemap.xml" => {
                    let origin = format!("http://{}", request.headers["host"]);
                    let entries = paths()
                        .map(|path| format!("<url><loc>{origin}{path}</loc></url>"))
                        .collect::<String>();
                    Response::new(200, format!("<urlset xmlns='http://www.sitemaps.org/schemas/sitemap/0.9'>{entries}</urlset>"))
                        .header("Content-Type", "application/xml")
                }
                "/gone" => {
                    Response::new(404, "<p>Not found</p>").header("Content-Type", "text/html")
                }
                path if path.starts_with("/article-") => Response::html("<h1>Article</h1>"),
                _ => Response::new(404, ""),
            }
        });
        let report = crawl(&site, pages, &[RULE]);
        let summary = report.report_summary.clone();
        let report = report.into_value().unwrap();
        let row = finding(&report, RULE, &site.url("/"));
        assert_eq!(row["status"], "fail", "{row}");
        assert_eq!(row["details"]["checkedCount"], pages);
        assert_eq!(row["details"]["clientErrorCount"], 1);
        assert_eq!(row["details"]["clientErrors"][0]["url"], site.url("/gone"));
        for key in ["fixQueue", "repairQueue"] {
            let repair = summary[key]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["ruleId"] == RULE)
                .unwrap();
            assert_eq!(
                repair["affectedUrls"], 1,
                "{key}, {pages} crawled pages: {repair}"
            );
            assert_eq!(repair["checkedUrls"], pages);
            assert_eq!(repair["targetScope"], "site");
            assert!(repair["evidence"].as_str().unwrap().contains("/gone"));
        }
    }
}

fn identity(nodes: Value, visible: &str) -> Value {
    let mut context = sonjoo::context::Context::from_html(
        "https://example.test/contact",
        &format!(r#"<script type="application/ld+json">{nodes}</script>{visible}"#),
    );
    let rule = "schema-entity-id";
    context.active_rule_ids = Some([rule.to_owned()].into_iter().collect());
    sonjoo::rules::group2::run(&context)
        .into_iter()
        .find(|item| item["ruleId"] == rule)
        .unwrap()
}

#[test]
fn business_identity_preserves_visible_and_structured_sources_and_compares_phone_digits() {
    let business = json!({
        "@type":"LocalBusiness", "@id":"https://example.test/#shop",
        "name":"Acme", "telephone":"+1 212 555 0101",
    });
    for (phone, relationship) in [
        ("+1 (212) 555-0101", "match"),
        ("+۱ (۲۱۲) ۵۵۵-۰۱۰۱", "match"),
        ("+1 (212) 555-0188", "possible-difference"),
    ] {
        let row = identity(
            business.clone(),
            &format!("<header><span class='brand'>Acme</span></header><p class='tel'>{phone}</p>"),
        );
        let comparison = row["details"]["comparisons"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pair| pair["field"] == "telephone")
            .unwrap();
        assert_eq!(comparison["schemaValue"], business["telephone"]);
        assert_eq!(comparison["visibleValue"], phone);
        assert_eq!(comparison["schemaLocation"]["entity"], 1);
        assert_eq!(comparison["visibleLocation"]["match"], 1);
        assert_eq!(comparison["relationship"], relationship);
        assert_eq!(
            row["status"],
            if relationship == "match" {
                "pass"
            } else {
                "warn"
            }
        );
    }
    for unrelated in [
        "<footer hidden><span class='tel'>+1 (212) 555-0188</span></footer>",
        "<p>Published 2026-12-20</p>",
        "<p><span class='tel' hidden>+1 (212) 555-0188</span></p>",
    ] {
        let row = identity(business.clone(), unrelated);
        assert_eq!(row["status"], "pass", "{row}");
        assert!(row["details"]["comparisons"].is_null(), "{row}");
    }
}

#[test]
fn a_second_phone_in_the_same_paragraph_can_match_the_business() {
    let row = identity(
        json!({"@type":"LocalBusiness","@id":"https://example.test/#shop","telephone":"+1 212 555 0101"}),
        "<p>Phone: +1 212 555 0123 (sales) or +1 212 555 0101 (main)</p>",
    );
    assert_eq!(row["status"], "pass", "{row}");
    let pairs = row["details"]["comparisons"].as_array().unwrap();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0]["relationship"], "match");
    assert_eq!(pairs[0]["visibleValue"], "+1 212 555 0101");
    assert_eq!(pairs[0]["visibleLocation"]["match"], 1);
}

#[test]
fn conflicting_organization_names_need_identity_evidence() {
    let company =
        json!({"@type":"Organization", "@id":"https://example.test/#organization","name":"Acme"});
    let mut changed = company.clone();
    changed["name"] = json!("Acme Trading");
    let same = identity(json!([company, changed]), "");
    assert_eq!(same["status"], "warn", "{same}");
    let evidence = &same["details"]["identityConflicts"][0];
    assert_eq!(evidence["first"]["name"], "Acme");
    assert_eq!(evidence["first"]["entity"], 1);
    assert_eq!(evidence["second"]["name"], "Acme Trading");
    assert_eq!(evidence["second"]["entity"], 2);
    assert_eq!(evidence["relationship"], "same-entity");
    changed["@id"] = json!("https://example.test/#branch");
    let separate = identity(json!([company, changed]), "");
    assert_eq!(separate["status"], "pass", "{separate}");
    assert!(separate["details"]["identityConflicts"].is_null());
    changed.as_object_mut().unwrap().remove("@id");
    let ambiguous = identity(json!([company, changed]), "");
    assert_eq!(
        ambiguous["details"]["identityConflicts"][0]["relationship"],
        "ambiguous"
    );
    let visible = identity(
        company,
        "<header><span class='brand'>Old Acme</span></header>",
    );
    let pair = &visible["details"]["comparisons"][0];
    assert_eq!(pair["field"], "name");
    assert_eq!(pair["visibleValue"], "Old Acme");
    assert_eq!(pair["schemaValue"], "Acme");
    assert_eq!(pair["relationship"], "possible-difference");
}
