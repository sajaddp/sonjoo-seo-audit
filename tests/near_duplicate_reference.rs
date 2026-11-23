use seo_audit_with_rust::{
    context::Context,
    rules::group2::{
        self,
        near_duplicates::{self, Analysis, ShingledPage},
    },
};
use serde_json::{json, Value};
use std::{io::Read, sync::OnceLock};
fn fixture() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut raw = String::new();
        flate2::read::GzDecoder::new(
            include_bytes!("fixtures/near-duplicate-golden.json.gz").as_slice(),
        )
        .read_to_string(&mut raw)
        .unwrap();
        serde_json::from_str(&raw).unwrap()
    })
}
#[test]
fn multilingual_shingles_and_all_128_signature_values_match_reference() {
    for c in fixture()["texts"].as_array().unwrap() {
        let shingles = near_duplicates::shingle_text(c["text"].as_str().unwrap());
        assert_eq!(json!(shingles), c["shingles"]);
        assert_eq!(
            json!(near_duplicates::minhash_signature(&shingles).as_slice()),
            c["signature"]
        );
    }
}
#[test]
fn minhash_lsh_candidates_confirmed_pairs_budgets_and_order_match_reference() {
    for c in fixture()["corpora"].as_array().unwrap() {
        let pages: Vec<ShingledPage> = serde_json::from_value(c["pages"].clone()).unwrap();
        let expected: Analysis = serde_json::from_value(c["expected"].clone()).unwrap();
        assert_eq!(
            near_duplicates::find_near_duplicates(
                pages,
                c["threshold"].as_f64().unwrap(),
                c["maxCandidates"].as_u64().unwrap() as usize
            ),
            expected,
            "{}",
            c["name"]
        );
    }
}
fn equivalent(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equivalent(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|b| equivalent(v, b)))
        }
        _ => a == b,
    }
}
#[test]
fn whole_near_duplicate_rule_matches_eligibility_thresholds_and_twenty_url_limit() {
    for c in fixture()["ruleCases"].as_array().unwrap() {
        let pages = c["pages"].as_array().unwrap();
        let cache = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        for expected in c["expected"].as_array().unwrap() {
            let page = pages.iter().find(|p| p["url"] == expected["url"]).unwrap();
            let mut ctx = Context::from_html(
                page["url"].as_str().unwrap(),
                page["html"].as_str().unwrap(),
            );
            ctx.site_pages = pages
                .iter()
                .map(|p| {
                    let mut p = p.clone();
                    p["statusCode"] = json!(200);
                    p
                })
                .collect::<Vec<_>>()
                .into();
            ctx.rule_options = json!({"content-duplicate-near":c["options"]});
            ctx.site_analysis_cache = cache.clone();
            let actual = group2::run_filtered(&ctx, &["content".into()])
                .into_iter()
                .find(|r| r["ruleId"] == "content-duplicate-near")
                .unwrap();
            assert!(
                equivalent(&actual, &expected["result"]),
                "{} {}\nexpected{}\nactual{}",
                c["name"],
                page["url"],
                expected["result"],
                actual
            );
        }
    }
}
