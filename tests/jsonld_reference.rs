use serde::Deserialize;
use serde_json::Value;
use sonjoo::{
    context::Context,
    rules::group2::{self, jsonld},
};
use std::{io::Read, sync::OnceLock};
fn fixture() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(
            include_bytes!("fixtures/jsonld-edge-golden.json.gz").as_slice(),
        )
        .read_to_string(&mut text)
        .unwrap();
        let mut decoder = serde_json::Deserializer::from_str(&text);
        decoder.disable_recursion_limit();
        Value::deserialize(&mut decoder).unwrap()
    })
}
#[test]
fn jsonld_parser_acceptance_values_and_grammar_diagnostics_match_reference() {
    let mut errors = vec![];
    for c in fixture()["parse"].as_array().unwrap() {
        match jsonld::parse(c["raw"].as_str().unwrap()) {
            Ok(v) => {
                if c["ok"] != true || v != c["value"] {
                    errors.push(format!("{} expected{} actual{v}", c["raw"], c));
                }
            }
            Err(e) => {
                if c["ok"] != false || e != c["error"].as_str().unwrap_or("") {
                    errors.push(format!("{} expected{} actual{e}", c["raw"], c));
                }
            }
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}
#[test]
fn schema_scalar_graph_malformed_type_and_multi_script_branches_match_reference() {
    // These snapshots retain the pinned parser and rule coverage. The lab
    // independently fixes typed JSON-LD arrays, rejects an empty FAQ
    // mainEntity, and scopes the offer requirement to merchant listings.
    // An unreadable script prevents a confirmed pass for entity identifiers,
    // even if another script on the same page is valid.
    let mut errors = vec![];
    for c in fixture()["cases"].as_array().unwrap() {
        let ctx = Context::from_html("https://example.com/page", c["html"].as_str().unwrap());
        let actual = group2::run_filtered(&ctx, &["schema".into()]);
        for (id, expected) in c["expected"].as_object().unwrap() {
            match actual.iter().find(|r| r["ruleId"] == id.as_str()) {
                Some(r) if r == expected => {}
                other => errors.push(format!(
                    "{} {id}\nexpected{expected}\nactual{other:?}",
                    c["name"]
                )),
            }
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n\n"));
}
#[test]
fn javascript_only_values_and_excessive_depth_are_explicitly_unmeasured_not_invalid_json() {
    for c in fixture()["safetyCases"].as_array().unwrap() {
        assert_eq!(c["sourceAccepted"], true);
        let raw = c["raw"].as_str().unwrap();
        assert!(
            jsonld::parse(raw)
                .unwrap_err()
                .starts_with(jsonld::SAFETY_PREFIX)
        );
        let ctx = Context::from_html(
            "https://example.com/page",
            &format!("<script type=\"application/ld+json\">{raw}</script>"),
        );
        for r in group2::run_filtered(&ctx, &["schema".into()])
            .into_iter()
            .filter(|r| r["ruleId"] != "schema-present")
        {
            assert_eq!(r["status"], "not-measured", "{r}");
            assert_eq!(r["weight"], 0);
            assert!(
                r["message"]
                    .as_str()
                    .unwrap()
                    .starts_with(jsonld::SAFETY_PREFIX)
            );
        }
    }
}
