//! Regression cases for static and rendered page rules.
//! These cases exercise source repair, accessibility, responsive CSS, languages and JS shells.
use serde_json::{Value, json};
use sonjoo::{context::Context, rules::group4};
use std::collections::HashMap;
#[test]
fn native_static_rules_match_pinned_reference_fixtures() {
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/group4-reference.json")).unwrap();
    let active: Value =
        serde_json::from_str(include_str!("fixtures/group4-model10-expectations.json")).unwrap();
    assert_eq!(fixtures["upstream"], active["upstream"]);
    let mut model_10 = HashMap::new();
    for group in active["groups"].as_array().unwrap() {
        for case in group["cases"].as_array().unwrap() {
            let name = case.as_str().unwrap();
            for expected in group["expected"].as_array().unwrap() {
                let id = expected["ruleId"].as_str().unwrap();
                assert!(model_10.insert((name, id), expected).is_none());
            }
        }
    }
    let mut differences = Vec::new();
    for case in fixtures["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let mut c = Context::from_html(
            case["url"].as_str().unwrap(),
            case["html"].as_str().unwrap(),
        );
        let overrides = &case["overrides"];
        c.rendered_html = overrides["renderedHtml"].as_str().map(str::to_owned);
        c.mobile_html = overrides["mobileHtml"].as_str().map(str::to_owned);
        c.robots_txt = overrides["robotsTxtContent"].as_str().map(str::to_owned);
        c.render_diagnostics = overrides.get("renderDiagnostics").cloned();
        c.probes = overrides.get("probes").cloned();
        let actual = group4::run(&c);
        assert_eq!(actual.len(), 102, "registered rule count");
        // The language advisory was added after the pinned upstream capture.
        assert_eq!(
            actual
                .iter()
                .filter(|row| row["ruleId"] == "i18n-content-language")
                .count(),
            1,
            "{name}: expected one content language result"
        );
        for captured in case["expected"].as_array().unwrap() {
            let id = captured["ruleId"].as_str().unwrap();
            let mut expected = model_10.remove(&(name, id)).unwrap_or(captured).clone();
            // The pinned capture lists the same image again after its width attribute.
            if id == "mobile-horizontal-scroll" && matches!(name, "css" | "parseFloat-viewport") {
                let count = if name == "css" { 2 } else { 1 };
                let issues = expected["details"]["issues"].as_array_mut().unwrap();
                assert_eq!(issues[count]["element"], issues[count - 1]["element"]);
                issues.remove(count);
                expected["details"]["totalIssues"] = json!(count);
                expected["message"] = json!(format!(
                    "Found {count} potential horizontal scroll issue(s)"
                ));
            }
            if let Some(provenance) = provenance_expectation(name, id) {
                expected = provenance;
            }
            if let Some(evidence) = scoring_evidence(name, id) {
                expected["details"]
                    .as_object_mut()
                    .unwrap()
                    .extend(evidence);
            }
            let found = actual.iter().find(|r| r["ruleId"] == id).expect(id);
            if &expected != found {
                differences.push(format!(
                    "{name} {id}\nexpected: {expected}\n  actual: {found}"
                ));
            }
        }
    }
    assert!(
        model_10.is_empty(),
        "Active expectations refer to uncaptured cases or rules: {:?}",
        model_10.keys()
    );
    assert!(
        differences.is_empty(),
        "{} reference differences:\n{}",
        differences.len(),
        differences.join("\n\n")
    );
}

// Exact expectations for the two provenance rules changed since the pinned capture.
// Counts refer to normalized, block-separated primary text in the source fixtures.
fn provenance_expectation(name: &str, rule: &str) -> Option<Value> {
    let unchanged = matches!(
        name,
        "render-clean"
            | "axe-clean"
            | "axe-problems"
            | "mobile-parity-clean"
            | "mobile-parity-delta"
    );
    if rule != "js-ssr-check"
        && (rule != "js-rendered-content" || !unchanged && name != "render-changes")
    {
        return None;
    }
    let length = match name {
        "baseline" => 111,
        "source-malformed" => 36,
        "source-inert" | "mobile" => 9,
        "forms" => 28,
        "css" => 20,
        "tables-media" => 45,
        "links" => 58,
        "hreflang" => 7,
        "valid-hreflang" => 5,
        "javascript" | "axe-clean" | "axe-problems" => 4,
        "placeholders" => 54,
        "valid-controls" => 63,
        "invalid-lists" => 37,
        "captioned-media" => 10,
        "focus-visible" => 3,
        "translation-links" | "render-clean" => 12,
        "script-no-render" => 25,
        "mobile-parity-clean" | "mobile-parity-delta" => 1863,
        "empty"
        | "aria"
        | "duplicate-svg"
        | "absolute-base"
        | "render-changes"
        | "legacy-language"
        | "parseFloat-viewport" => 0,
        _ => panic!("Unreviewed source fixture {name}"),
    };
    let url = "https://example.com/page";
    if rule == "js-ssr-check" {
        let mut details = json!({"bodyTextLength":length,"documentUrl":url,"frame":"top",
            "sourceTextPresent":length != 0,"sourceSampleComplete":true,"sourceBusy":false});
        if unchanged || name == "render-changes" {
            details["renderedDocumentUrl"] = json!(url);
        }
        return Some(
            json!({"ruleId":rule,"status":"not-measured","score":50,"weight":0,
            "reason":"could-not-verify","message":"The available evidence does not establish how the page was generated","details":details}),
        );
    }
    let mut details = json!({"rawContentLength":length,"renderedContentLength":length,"ratio":"1.00",
        "rawDocumentUrl":url,"renderedDocumentUrl":url,"frame":"top","rawSampleComplete":true,
        "renderedSampleComplete":true,"rawBusy":false,"renderedBusy":false,"addedBlocks":0,"removedBlocks":0,
        "addedExamples":[],"removedExamples":[],"samplesEqual":unchanged,"blocksReordered":false,
        "readinessObserved":false});
    Some(if name == "render-changes" {
        details["renderedContentLength"] = json!(1494);
        details["ratio"] = json!("N/A");
        details["addedBlocks"] = json!(3);
        details["addedExamples"] = json!([
            "Added heading",
            format!("{}Added ", "Added content ".repeat(11)),
            "Page".repeat(20)
        ]);
        json!({"ruleId":rule,"status":"warn","score":50,"advisory":true,
            "message":"The rendered document added 3 and removed 0 primary text block(s)","details":details})
    } else {
        json!({"ruleId":rule,"status":"not-measured","score":50,"weight":0,"reason":"could-not-verify",
            "message":"The primary text samples match, but readiness was not established","details":details})
    })
}

#[test]
fn incomplete_render_keeps_observations_without_passing_browser_checks() {
    let mut context = Context::from_html("https://example.test/", "<main>Initial content</main>");
    context.render_diagnostics = Some(json!({
        "captureState":"timeout","renderError":"timeout: readiness condition did not match",
        "pageErrors":[],"consoleMessages":[],
        "failedRequests":[{"url":"https://example.test/app.js","resourceType":"script","failure":"HTTP 404"}],
        "blockedRequests":[{"url":"https://example.test/hero.png","resourceType":"image"}],
        "blockedRequestCount":1
    }));
    let rules = group4::run_filtered(&context, &["js".into()]);
    let rule = |id| rules.iter().find(|row| row["ruleId"] == id).unwrap();
    assert_eq!(rule("js-rendered-content")["status"], "not-measured");
    assert_eq!(rule("js-console-errors")["status"], "not-measured");
    assert_eq!(rule("js-failed-requests")["details"]["failedCount"], 1);
    assert_eq!(
        rule("js-failed-requests")["details"]["blockedRequestCount"],
        1
    );
}

// Exact additive model 11 evidence for the unchanged pinned source fixtures.
fn scoring_evidence(name: &str, rule: &str) -> Option<serde_json::Map<String, Value>> {
    let evidence = match rule {
        "a11y-aria-labels" => json!({
            "inspectedAdditionalControls":0,"unnamedAdditionalControls":0
        }),
        "a11y-table-headers" if name != "tables-media" => json!({"dataTables":0}),
        "a11y-list-structure" => json!({"inspectedLists":usize::from(name == "invalid-lists")}),
        "a11y-button-name" => {
            let buttons = match name {
                "forms" => 2,
                "css" | "mobile" | "valid-controls" | "duplicate-svg" => 1,
                _ => 0,
            };
            json!({"inspectedButtons":buttons})
        }
        "a11y-autocomplete" => {
            let inputs = match name {
                "forms" => 2,
                "mobile" | "valid-controls" => 1,
                _ => 0,
            };
            json!({"inspectedInputs":inputs})
        }
        "a11y-color-contrast" | "a11y-axe-landmarks" if name == "axe-problems" => {
            json!({"renderedEvidence":"fail"})
        }
        "a11y-link-text" | "a11y-touch-targets" | "a11y-color-contrast"
            if matches!(name, "axe-clean" | "axe-problems") =>
        {
            json!({"renderedEvidence":"unmeasured"})
        }
        rule if rule.starts_with("a11y-axe-") && matches!(name, "axe-clean" | "axe-problems") => {
            json!({"renderedEvidence":"unmeasured"})
        }
        _ => return None,
    };
    match evidence {
        Value::Object(fields) => Some(fields),
        _ => unreachable!("fixture evidence is an object"),
    }
}

// Source-derived regression: an unavailable mobile paired page takes no reading,
// while a successful paired page may declare its canonical in the HTTP header.
#[test]
fn separate_mobile_rate_limit_and_header_canonical() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    for status in [429, 200] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{address}/page");
        let canonical = url.clone();
        let server = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut requests = 0;
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(2)))
                            .unwrap();
                        let mut request = [0; 4096];
                        let received = stream.read(&mut request).unwrap();
                        assert!(received > 0, "the paired-page client sends a request");
                        let body = "<html><body>Mobile page</body></html>";
                        write!(stream,"HTTP/1.1 {status} Test\r\nContent-Type: text/html\r\nRetry-After: 0\r\nLink: <{canonical}>; rel=\"canonical\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                        requests += 1;
                        if requests == if status == 429 { 4 } else { 1 } {
                            return requests;
                        }
                    }
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("paired page was not requested: {e}"),
                }
            }
        });
        let html = "<html><head><link rel=\"alternate\" media=\"only screen and (max-width: 640px)\" href=\"/mobile\"></head><body>Desktop page</body></html>";
        let context = Context::from_html(&url, html);
        let results = group4::run_filtered(&context, &["mobile".into()]);
        let result = results
            .iter()
            .find(|r| r["ruleId"] == "mobile-separate-urls")
            .unwrap();
        if status == 429 {
            assert_eq!(result["status"], "not-measured");
            assert_eq!(result["reason"], "could-not-verify");
            assert_eq!(
                result["message"],
                "The mobile page could not be checked: rate-limited (HTTP 429)"
            );
        } else {
            assert_eq!(result["status"], "pass");
            assert_eq!(
                result["message"],
                "The mobile page loads and names this page as its canonical"
            );
        }
        assert_eq!(server.join().unwrap(), if status == 429 { 4 } else { 1 });
    }
}
