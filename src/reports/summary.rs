use super::{array, category_name, category_weight, n, s, severity};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn rule_coverage(result: &Value, catalog: usize, selected: Option<usize>) -> Value {
    let mut ids = BTreeSet::new();
    let mut reasons = BTreeMap::new();
    let (mut measured, mut advisory) = (0, 0);
    for row in array(result, "categoryResults")
        .iter()
        .flat_map(|c| array(c, "results"))
    {
        ids.insert(s(row, "ruleId"));
        if row["status"] == "not-measured" || row["weight"] == 0 {
            *reasons
                .entry(row["reason"].as_str().unwrap_or("unspecified"))
                .or_insert(0) += 1;
        } else if row["advisory"] == true {
            advisory += 1;
        } else {
            measured += 1;
        }
    }
    json!({"catalogSize":catalog,"selectedRules":selected.unwrap_or(ids.len()),
        "measuredResults":measured,"advisoryResults":advisory,
        "notMeasuredResults":reasons.values().sum::<u64>(),"unmeasuredReasons":reasons,
        "inferred":selected.is_none()})
}

#[derive(Default)]
struct Fix<'a> {
    severity: u8,
    loss: f64,
    urls: BTreeSet<&'a str>,
    example: Option<&'a Value>,
}

fn round(points: f64) -> f64 {
    (points * 100.).round() / 100.
}

pub(crate) fn prepare(result: &mut Value) {
    if !result["categoryResults"].is_array() {
        return;
    }
    if !result["ruleCoverage"].is_object() {
        result["ruleCoverage"] = rule_coverage(result, crate::engine::registry().len(), None);
    }
    if result["coverage"]["detail"] == "aggregated" && result["reportSummary"].is_object() {
        return;
    }
    let categories = array(result, "categoryResults");
    let scoring_version = n(&result["run"], "scoringVersion");
    let mut queue = Vec::new();
    let mut losses = Vec::new();
    let weights = categories
        .iter()
        .filter(|c| {
            if scoring_version >= crate::engine::SCORING_VERSION {
                return crate::engine::category_has_scored_results(c);
            }
            let rows = array(c, "results");
            (rows.is_empty() && scoring_version < crate::engine::ADVISORY_SCORING_VERSION)
                || rows.iter().any(|r| r["advisory"] != true)
        })
        .map(|c| category_weight(s(c, "categoryId")))
        .sum::<f64>();
    for category in categories {
        let id = s(category, "categoryId");
        let mut fixes = BTreeMap::<&str, Fix>::new();
        let (mut weight, mut loss) = (0., 0.);
        for row in array(category, "results") {
            if row["advisory"] == true || row["status"] == "not-measured" || row["weight"] == 0 {
                continue;
            }
            let w = row["weight"].as_f64().unwrap_or(1.);
            weight += w;
            let rank = severity(s(row, "status"));
            let points = match s(row, "status") {
                "pass" => continue,
                "warn" => 50. * w,
                _ => 100. * w,
            };
            loss += points;
            if row["overridden"]["priority"] == "ignore" {
                continue;
            }
            let fix = fixes.entry(s(row, "ruleId")).or_default();
            if fix.example.is_none() || rank < fix.severity {
                fix.example = Some(row);
                fix.severity = rank;
            }
            fix.loss += points;
            if let Some(url) = row["details"]["pageUrl"]
                .as_str()
                .or_else(|| result["url"].as_str())
            {
                fix.urls.insert(url);
            }
        }
        let scale = if weight > 0. && weights > 0. {
            category_weight(id) / weights / weight
        } else {
            0.
        };
        if loss > 0. {
            losses.push(json!({"categoryId":id,"categoryName":category_name(id),"estimatedPoints":round(loss*scale)}));
        }
        for (rule, fix) in fixes {
            let row = fix.example.unwrap();
            let rule_name = super::rule_metadata(rule, "name");
            let recommendation = [s(&row["details"], "recommendation"), s(&row["details"], "suggestion"), super::fix(rule)]
                .into_iter()
                .find(|instruction| !instruction.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Resolve the condition described in the evidence and rerun the {rule_name} check."));
            queue.push((
                fix.severity,
                fix.urls.len(),
                fix.loss * scale,
                json!({"ruleId":rule,"categoryId":id,"categoryName":category_name(id),
                    "ruleName":rule_name,"status":row["status"],
                    "affectedUrls":fix.urls.len(),"estimatedPoints":round(fix.loss*scale),
                    "evidence":row["message"],"recommendation":recommendation}),
            ));
        }
    }
    queue.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| s(&a.3, "ruleId").cmp(s(&b.3, "ruleId")))
    });
    losses.sort_by(|a, b| {
        b["estimatedPoints"]
            .as_f64()
            .unwrap_or(0.)
            .total_cmp(&a["estimatedPoints"].as_f64().unwrap_or(0.))
    });
    let focus: Vec<_> = ["eeat", "geo"].into_iter().map(|id| {
        let selected = categories.iter().find(|c| c["categoryId"] == id);
        json!({"categoryId":id,"name":category_name(id),
            "score":selected.filter(|c| n(c,"passCount")+n(c,"warnCount")+n(c,"failCount")>0).map(|c| n(c,"score")),
            "state":match selected {
                Some(c) if n(c,"passCount")+n(c,"warnCount")+n(c,"failCount")>0 => "measured",
                Some(c) if !array(c,"results").is_empty() => "not-measured",
                _ => "not-selected",
            }})
    }).collect();
    result["reportSummary"] = json!({"focusAreas":focus,
        "fixQueue":queue.into_iter().map(|(_,_,_,row)|row).collect::<Vec<_>>(),
        "lostPointsByCategory":losses,"scoreCapped":result["scoreCap"].is_object()});
}

pub(super) fn coverage_lines(result: &Value) -> Vec<String> {
    let coverage = &result["ruleCoverage"];
    let mut lines = vec![format!(
        "{} catalog rules · {} selected · {} measured results · {} advisory results · {} not measured",
        n(coverage,"catalogSize"), n(coverage,"selectedRules"), n(coverage,"measuredResults"),
        n(coverage,"advisoryResults"), n(coverage,"notMeasuredResults")
    )];
    if coverage["inferred"] == true {
        lines.push("Recorded results are used to infer rule selection for this report.".into());
    }
    if let Some(reasons) = coverage["unmeasuredReasons"].as_object() {
        lines.extend(
            reasons
                .iter()
                .map(|(reason, count)| format!("{reason}: {count}")),
        );
    }
    lines
}

pub(super) fn aeo_lines(result: &Value) -> Vec<String> {
    let aeo = &result["extras"]["aeo"];
    if !aeo.is_object() {
        return vec![];
    }
    let mut lines = vec![
        format!("Question: {}", s(aeo, "question")),
        format!("Page: {}", s(aeo, "pageUrl")),
    ];
    lines.push(format!(
        "Assessment: {}",
        match s(aeo, "state") {
            "answer-found" => "Answer passage found",
            "unavailable" => "Unavailable",
            _ => "Inconclusive",
        }
    ));
    for (label, field) in [
        ("Evidence URL", "evidenceUrl"),
        ("Passage", "passage"),
        ("Reason", "reason"),
        ("Method", "method"),
    ] {
        if let Some(text) = aeo[field].as_str() {
            lines.push(format!("{label}: {text}"));
        }
    }
    let missing: Vec<_> = array(aeo, "missing")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if !missing.is_empty() {
        lines.push(format!("Missing terms: {}", missing.join(", ")));
    }
    lines.extend(
        array(aeo, "sources")
            .iter()
            .map(|row| format!("Supporting link: {} — {}", s(row, "label"), s(row, "url"))),
    );
    lines
}

pub(super) fn sections(result: &Value, limit: usize) -> Vec<(&'static str, Vec<String>)> {
    let summary = &result["reportSummary"];
    let focus = array(summary, "focusAreas")
        .iter()
        .map(|area| {
            let state = match s(area, "state") {
                "measured" => format!("{}/100", n(area, "score")),
                "not-measured" => "Not measured".into(),
                _ => "Not selected".into(),
            };
            format!("{} · {state}", s(area, "name"))
        })
        .collect();
    let mut queue = vec!["Ordered by severity, affected URLs, then estimated score impact.".into()];
    if summary["scoreCapped"] == true {
        queue.push(format!(
            "A score cap is active at {}/100. Other fixes may raise the uncapped score without changing the displayed score. {}",
            n(result, "overallScore"), s(&result["scoreCap"]["caps"][0], "reason")
        ));
    }
    let fixes = array(summary, "fixQueue");
    for (index, row) in fixes.iter().take(limit).enumerate() {
        queue.push(format!(
            "{}. {} · {} · {} affected URLs · {} estimated points",
            index + 1,
            s(row, "ruleName"),
            if row["status"] == "fail" {
                "Failed"
            } else {
                "Warning"
            },
            n(row, "affectedUrls"),
            row["estimatedPoints"]
        ));
    }
    if fixes.len() > limit {
        queue.push(format!(
            "{} more fixes in the full report.",
            fixes.len() - limit
        ));
    }
    let mut result_sections = vec![
        ("Rule coverage", coverage_lines(result)),
        ("Audit focus", focus),
    ];
    let aeo = aeo_lines(result);
    if !aeo.is_empty() {
        result_sections.push(("Local answer check (AEO)", aeo));
    }
    result_sections.extend([
        ("Fix queue", queue),
        (
            "Estimated points lost by category",
            array(summary, "lostPointsByCategory")
                .iter()
                .map(|row| {
                    format!(
                        "{} · {} points",
                        s(row, "categoryName"),
                        row["estimatedPoints"]
                    )
                })
                .collect(),
        ),
    ]);
    result_sections
}

pub(super) fn evidence_lines(details: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if details["pageType"].is_null() && details["access"].is_null() && details["direct"].is_null() {
        return lines;
    }
    if let Some(url) = details["pageUrl"].as_str() {
        lines.push(format!("Page URL: {url}"));
    }
    for (key, label) in [
        ("pageType", "Page type"),
        ("manualReview", "Manual review"),
        ("credentialEvidence", "Credentials"),
        ("googleSearchAiControl", "Google Search AI control"),
    ] {
        if let Some(value) = details[key].as_str() {
            lines.push(format!("{label}: {value}"));
        }
    }
    for signal in array(details, "signals") {
        if let Some(text) = signal.as_str() {
            lines.push(text.into());
        }
        if let (Some(kind), Some(value)) = (signal["type"].as_str(), signal["value"].as_str()) {
            lines.push(format!("{kind}: {value}"));
        }
    }
    for source in array(details, "sources") {
        lines.push(format!(
            "Source: {} — {}",
            s(source, "label"),
            s(source, "url")
        ));
    }
    for bot in array(details, "access") {
        lines.push(format!(
            "{} / {} ({}) · {} · {}",
            s(bot, "provider"),
            s(bot, "token"),
            s(bot, "purpose"),
            s(bot, "state"),
            bot["directive"].as_str().unwrap_or("No matching directive")
        ));
    }
    if let Some(state) = details["direct"]["state"].as_str() {
        lines.push(format!("Direct /llms.txt · {state}"));
        for reference in array(details, "references") {
            lines.push(format!(
                "{} · {}",
                s(reference, "reference"),
                s(reference, "state")
            ));
        }
    }
    lines
}

pub(super) fn focus_evidence(result: &Value, limit: usize) -> Vec<String> {
    let mut evidence = Vec::new();
    let mut shown = 0;
    for category in array(result, "categoryResults") {
        if !matches!(s(category, "categoryId"), "eeat" | "geo") {
            continue;
        }
        for row in array(category, "results") {
            let lines = evidence_lines(&row["details"]);
            if !lines.is_empty() {
                if shown == limit {
                    return evidence;
                }
                shown += 1;
                evidence.push(format!(
                    "{} · {} · {}",
                    s(row, "ruleId"),
                    s(row, "status"),
                    s(row, "message")
                ));
                evidence.extend(lines);
            }
        }
    }
    evidence
}

pub(super) fn brief_text(result: &Value, row: &Value, pages: &[&Value]) -> String {
    let mut lines = vec![
        format!("{} ({})", s(row, "ruleName"), s(row, "ruleId")),
        format!(
            "Finding: {} · {} affected URLs · {} estimated points",
            s(row, "status"),
            n(row, "affectedUrls"),
            row["estimatedPoints"]
        ),
        format!("Evidence: {}", s(row, "evidence")),
        format!("Suggested fix: {}", s(row, "recommendation")),
        "Affected URLs and evidence".into(),
    ];
    for page in pages {
        let url = page["details"]["pageUrl"]
            .as_str()
            .unwrap_or_else(|| s(result, "url"));
        lines.push(format!("- {url} — {}", s(page, "message")));
        lines.extend(
            evidence_lines(&page["details"])
                .into_iter()
                .map(|line| format!("  {line}")),
        );
    }
    lines.join("\n")
}
