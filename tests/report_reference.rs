use seo_audit_with_rust::reports;
use serde_json::Value;
use std::{io::Read, sync::OnceLock};
fn fixture() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut raw = String::new();
        flate2::read::GzDecoder::new(include_bytes!("fixtures/report-golden.json.gz").as_slice())
            .read_to_string(&mut raw)
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    })
}
#[test]
fn source_json_and_complete_plain_console_outputs_match_every_report_fixture() {
    for c in fixture()["cases"].as_array().unwrap() {
        assert_eq!(
            serde_json::from_str::<Value>(&reports::render(&c["input"], "json").unwrap()).unwrap(),
            c["input"]
        );
        assert_eq!(
            if c["live"] == true {
                reports::render_live(&c["input"], "console").unwrap()
            } else {
                reports::render(&c["input"], "console").unwrap()
            },
            c["expected"]["console"].as_str().unwrap(),
            "{}",
            c["name"]
        );
    }
}
#[test]
fn limited_llm_and_mcp_findings_reuse_the_report_collector() {
    let base = &fixture()["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "baseline")
        .unwrap()["input"];
    let rows = reports::findings_json(base);
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows.iter()
            .filter(|r| r["status"] == "fail" || r["status"] == "warn")
            .count(),
        3
    );
    assert!(rows
        .iter()
        .all(|r| r["ruleId"].is_string() && r["pages"].is_array() && r["priority"].is_number()));
    assert_eq!(
        rows,
        reports::findings_json(&serde_json::json!({"result":base}))
    );
    let zero = reports::render_llm_limited(base, 0).unwrap();
    assert!(!zero.contains("<issues"));
    let one = reports::render_llm_limited(base, 1).unwrap();
    assert_eq!(one.matches("<issue ").count(), 1);
    assert!(one.contains("omitted=\"2\""));
    let ignored = &fixture()["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "rule-priority-and-ignore")
        .unwrap()["input"];
    assert!(reports::findings_json(ignored)
        .iter()
        .all(|r| r["ruleId"] != "core-title-present"));
}
