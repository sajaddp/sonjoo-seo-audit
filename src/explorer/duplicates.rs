//! One staged summary per exact cohort. Retain at most one comparison target.
use serde_json::{Value, json};

pub(super) fn observe(summary: &mut Value, evidence: &Value, target: Option<&str>) {
    summary["members"] = json!(summary["members"].as_u64().unwrap_or_default() + 1);
    match evidence["state"].as_str() {
        Some("Conflicting") => summary["conflict"] = json!(true),
        Some("Missing") => summary["missing"] = json!(true),
        Some("Self" | "Other target") if let Some(target) = target => {
            if summary["target"].is_null() {
                summary["target"] = json!(target);
            } else if summary["target"] != target {
                summary["inconsistent"] = json!(true);
            }
        }
        _ => summary["unknown"] = json!(true),
    }
}

pub(super) fn classify(summary: &Value) -> &'static str {
    if summary["conflict"] == true {
        "Conflicting declarations"
    } else if summary["inconsistent"] == true {
        "Inconsistent targets"
    } else if summary["unknown"] == true {
        "Unresolved"
    } else if summary["missing"] == true {
        "Missing declarations"
    } else {
        "Consistent target"
    }
}

#[test]
fn canonical_evidence_is_grouped_without_guessing_a_winner() {
    let a = json!({"state":"Self","sources":[{"destination":"https://site.test/a","queryRedacted":false}]});
    let b = json!({"state":"Self","sources":[{"destination":"https://site.test/b","queryRedacted":false}]});
    let missing = json!({"state":"Missing"});
    for (first, second, expected) in [
        (missing.clone(), missing.clone(), "Missing declarations"),
        (a.clone(), missing, "Missing declarations"),
        (a.clone(), b, "Inconsistent targets"),
        (
            a.clone(),
            json!({"state":"Conflicting"}),
            "Conflicting declarations",
        ),
        (a.clone(), Value::Null, "Unresolved"),
        (a.clone(), a, "Consistent target"),
    ] {
        let mut group = Value::Null;
        observe(
            &mut group,
            &first,
            first["sources"][0]["destination"].as_str(),
        );
        observe(
            &mut group,
            &second,
            second["sources"][0]["destination"].as_str(),
        );
        assert_eq!(classify(&group), expected);
    }
}
