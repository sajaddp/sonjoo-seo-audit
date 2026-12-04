//! Regression cases for static and rendered page rules.
//! These cases exercise source repair, accessibility, responsive CSS, languages and JS shells.
use serde_json::{json, Value};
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
        assert_eq!(actual.len(), 101, "registered rule count");
        for captured in case["expected"].as_array().unwrap() {
            let id = captured["ruleId"].as_str().unwrap();
            let mut expected = model_10.remove(&(name, id)).unwrap_or(captured).clone();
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

// Exact additive model 11 evidence for the unchanged pinned source fixtures.
fn scoring_evidence(name: &str, rule: &str) -> Option<serde_json::Map<String, Value>> {
    let evidence = match rule {
        "a11y-aria-labels" => json!({
            "inspectedAdditionalControls":0,"unnamedAdditionalControls":0
        }),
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
