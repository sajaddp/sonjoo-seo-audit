use super::*;
use serde_json::json;

#[test]
fn terminal_counts_distinct_pages_and_details_in_first_seen_order() {
    let report = json!({
        "url":"https://example.test/",
        "categoryResults":[
            {"categoryId":"core","results":[{
                "ruleId":"core-title-present","status":"warn","message":"Missing 1 title",
                "details":{"duplicate":"not printed when a page exists"}
            }, {
                "ruleId":"core-title-present","status":"fail","message":"Missing 2 title",
                "details":{"pageUrl":"https://example.test/first"}
            }]},
            {"categoryId":"core","results":(0..3000).map(|id| json!({
                "ruleId":"core-title-present","status":"warn","message":format!("Missing {} title", id+3),
                "details":{"pageUrl":format!("https://example.test/p{}", id % 1200)}
            })).collect::<Vec<_>>()},
            {"categoryId":"core","results":(0..1024).map(|id| json!({
                "ruleId":"core-meta-description","status":"warn","message":"Missing description",
                "details":{"distinct":format!("description {}", id % 9)}
            })).collect::<Vec<_>>()}
        ]
    });
    let text = render_owned(report, "console", false).unwrap();
    assert!(text.contains("Missing 2 title\n      → /first"));
    let issue = text.find("Missing 1 title (1200 pages)").unwrap();
    let issue = &text[issue..];
    assert!(issue.starts_with(
        "Missing 1 title (1200 pages)\n      → /p0\n      → /p1\n      → /p2\n      → /p3\n      → /p4\n      ... +1195 more"
    ));
    assert!(issue.contains(
        "Missing description\n      → description 0\n      → description 1\n      → description 2\n      → description 3\n      → description 4\n      ... +4 more"
    ));
    assert!(!text.contains("not printed when a page exists"));
    assert!(text.contains("Core (1 errors, 4025 warnings)"));
}

#[test]
fn terminal_sanitizer_removes_controls_without_changing_keys_or_printable_unicode() {
    let report = json!({
        "url":"https://example.test/",
        "categoryResults":[{"categoryId":"core","results":[{
            "ruleId":"core-title-present","status":"warn","message":"Raw\u{001b}\u{0080} ü蟹",
            "details":{"control\u{001b}":"value\u{0007}"}
        }]}],
    });
    let text = render_owned(report, "console", false).unwrap();
    assert!(text.contains("Raw ü蟹"));
    assert!(text.contains("      → value"));
    assert!(!text.contains('\u{001b}'));
    assert!(!text.contains('\u{0080}'));
    assert!(!text.contains('\u{0007}'));
}

#[test]
fn json_preserves_numeric_contract_while_terminal_shows_only_assessment() -> Result<()> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../tests/fixtures/score-headlines.json"))?;
    for case in cases {
        let mut result = case["result"].clone();
        result["scoreHeadline"] = score_headline(&result);
        assert_eq!(result["scoreHeadline"], case["headline"]);
        let mut output = Vec::new();
        write_audit_brief(&result, &Value::Null, &mut output)?;
        let brief = String::from_utf8(output)?;
        assert!(!brief.contains(s(&case, "label")));
        assert!(brief.contains("Audit health: Insufficient data"));
    }
    let sample: Value =
        serde_json::from_str(include_str!("../../docs/examples/crawl-report.json"))?;
    let mut result = sample["result"].clone();
    assert_eq!(result["overallScore"], 85);
    result["scoreHeadline"] = score_headline(&result);
    assert_eq!(
        result["scoreHeadline"],
        json!({"state":"withheld","value":null,"reason":"selected-checks"})
    );
    let mut output = Vec::new();
    write_audit_brief(&result, &Value::Null, &mut output)?;
    let brief = String::from_utf8(output)?;
    assert!(brief.contains("Coverage: Partial"));
    assert!(brief.contains("Only selected checks ran"));
    assert!(!brief.contains("85 / 100"));
    Ok(())
}
