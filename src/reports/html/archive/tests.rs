use super::*;
use std::io::{BufReader, Read};

fn check_output(raw: &str) -> String {
    let report: Value = serde_json::from_str(raw).unwrap();
    let expected = crate::reports::render_owned(report, "html", false).unwrap();
    let mut actual = Vec::new();
    assert!(write(BufReader::new(raw.as_bytes()), &mut actual).unwrap());
    assert_eq!(actual, expected.as_bytes());
    expected
}

#[test]
fn archived_html_matches_memory_with_stable_categories_rows_and_briefs() {
    let raw = r#"{
        "url":"https://example.test/entry?x=1&y=2",
        "overallScore":47,"scoreReliability":{"state":"measured"},"crawledPages":2,
        "categoryResults":[
            {"categoryId":"links","score":70,"passCount":1,"warnCount":1,"results":[
                {"ruleId":"links-internal-broken","status":"pass","message":"good link"},
                {"ruleId":"links-internal-broken","status":"warn","message":"warning appears after both errors"}
            ]},
            {"categoryId":"core","score":40,"passCount":1,"warnCount":0,"failCount":2,"results":[
                {"ruleId":"core-title-present","status":"pass","message":"pass follows fail"},
                {"ruleId":"core-title-present","status":"fail","message":"first error <&>",
                 "details":{"pageUrl":"https://example.test/aaa","value":-0.12345678901234569}},
                {"ruleId":"core-title-present","status":"fail","message":"second error","details":{"first":"ü蟹","second":[1.25,2.0]}}
            ]},
            {"categoryId":"geo","score":null,"advisoryCount":1,"results":[
                {"ruleId":"geo-llms-txt","status":"warn","weight":0,
                 "advisory":true,"message":"advisory retained","details":{"recommendation":"Check the response."}}
            ]}
        ],
        "run":{"scoringVersion":11},
        "coverage":{"measured":2},
        "extras":{"fixValidation":{"status":"completed"},"crawlIndex":{"rows":[{"url":"https://example.test/aaa","sources":["entry","link"]}],"coverage":{"measured":2}},
                  "data":{"one":"<&\"雪","two":[{},null]}}
    }"#;
    let html = check_output(raw);
    assert!(html.contains("<dt>Audit health</dt>"));
    assert!(html.contains("<dt>Coverage</dt><dd>Partial</dd>"));
    assert!(!html.contains("/100") && !html.contains("/ 100"));
    let list_index = html.find("<ul class=\"rows\"").unwrap();
    let rows = &html[list_index..];
    for (a, b) in [
        ("first error", "second error"),
        ("second error", "pass follows fail"),
        ("pass follows fail", "warning appears after both errors"),
        ("warning appears after both errors", "good link"),
    ] {
        assert!(rows.find(a).unwrap() < rows.find(b).unwrap());
    }
    assert!(html.contains("<strong>Guidance</strong>"));
    assert!(html.contains("first error &lt;&amp;&gt;"));
}

#[test]
fn archived_aggregate_preserves_recorded_summary() {
    let raw = json!({
        "url":"https://example.test/",
        "reportSummary":{"fixQueue":[{"ruleId":"schema-present","ruleName":"Structured data presence","status":"fail"}]},
        "coverage":{"detail":"aggregated"},
        "ruleCoverage":{"selectedRules":1,"measuredResults":9},
        "categoryResults":[{"categoryId":"schema","results":[{"ruleId":"schema-present","status":"fail","message":"missing"}]}]
    });
    let text = check_output(&raw.to_string());
    assert!(text.contains("Affected URLs and evidence"));
}

#[test]
fn late_url_streams_and_ambiguous_archives_fall_back_before_writing() {
    check_output(
        r#"{"categoryResults":[{"categoryId":"core","results":[{}]}],"url":"https://example.test/"}"#,
    );
    check_output(
        r#"{"categoryResults":[{"categoryId":"core","results":[{"details":["<escaped>"]},{"details":"legacy"}]}]}"#,
    );
    for raw in [
        r#"{"url":"https://one.test/","url":"https://two.test/","categoryResults":[]}"#,
        r#"{"result":{"url":"https://example.test/","categoryResults":[]}}"#,
        r#"{}"#,
    ] {
        let mut output = Vec::new();
        assert!(!write(raw.as_bytes(), &mut output).unwrap());
        assert!(output.is_empty());
        let normalized = crate::reports::normalize::archive(raw.as_bytes()).unwrap();
        let written = write(normalized, &mut output).unwrap();
        assert_eq!(written, raw != "{}");
        if written {
            let report: Value = serde_json::from_str(raw).unwrap();
            let inner = report.get("result").unwrap_or(&report);
            let expected = crate::reports::render_owned(inner.clone(), "html", false).unwrap();
            assert_eq!(output, expected.as_bytes());
        }
    }
}

#[test]
fn source_and_output_errors_are_distinguishable() {
    struct Fails;
    impl Write for Fails {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("controlled writer failure"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let bad = write(
        r#"{"url":5,"categoryResults":["#.as_bytes(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(bad.is::<ArchiveReadError>());
    let bad = write(r#"{"categoryResults":[]}"#.as_bytes(), &mut Fails).unwrap_err();
    assert!(!bad.is::<ArchiveReadError>());
}

#[test]
fn compressed_finding_store_releases_all_output_on_a_corrupt_source() {
    let bad = b"{\"categoryResults\":[{\"results\":[{";
    let gzip = flate2::read::GzEncoder::new(&bad[..], flate2::Compression::fast());
    let mut input = Vec::new();
    gzip.take(1024).read_to_end(&mut input).unwrap();
    let input = flate2::read::GzDecoder::new(input.as_slice());
    let mut output = Vec::new();
    assert!(
        write(input, &mut output)
            .unwrap_err()
            .is::<ArchiveReadError>()
    );
    assert!(output.is_empty());
}
