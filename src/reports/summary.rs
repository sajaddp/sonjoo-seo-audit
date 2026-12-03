use super::{
    array, category_name, is_evidence_only_category, n, recorded_category_weight, s,
    scoring_impacts, scoring_version, severity,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(crate) fn rule_coverage(result: &Value, catalog: usize, selected: Option<usize>) -> Value {
    let mut coverage = RuleCoverage::new(catalog, selected);
    for row in array(result, "categoryResults")
        .iter()
        .flat_map(|c| array(c, "results"))
    {
        coverage.record(row);
    }
    coverage.finish()
}

pub(crate) struct RuleCoverage {
    catalog: usize,
    selected: Option<usize>,
    ids: BTreeSet<String>,
    reasons: BTreeMap<String, u64>,
    measured: u64,
    advisory: u64,
}

impl RuleCoverage {
    pub(crate) fn new(catalog: usize, selected: Option<usize>) -> Self {
        Self {
            catalog,
            selected,
            ids: BTreeSet::new(),
            reasons: BTreeMap::new(),
            measured: 0,
            advisory: 0,
        }
    }

    pub(crate) fn record(&mut self, row: &Value) {
        if self.selected.is_none() {
            let id = s(row, "ruleId");
            if !self.ids.contains(id) {
                self.ids.insert(id.to_owned());
            }
        }
        if row["status"] == "not-measured" || (row["advisory"] != true && row["weight"] == 0) {
            let reason = row["reason"].as_str().unwrap_or("unspecified");
            if let Some(count) = self.reasons.get_mut(reason) {
                *count += 1;
            } else {
                self.reasons.insert(reason.to_owned(), 1);
            }
        } else if row["advisory"] == true {
            self.advisory += 1;
        } else {
            self.measured += 1;
        }
    }

    pub(crate) fn finish(&self) -> Value {
        json!({"catalogSize":self.catalog,"selectedRules":self.selected.unwrap_or(self.ids.len()),
            "measuredResults":self.measured,"advisoryResults":self.advisory,
            "notMeasuredResults":self.reasons.values().sum::<u64>(),"unmeasuredReasons":self.reasons,
            "inferred":self.selected.is_none()})
    }
}

#[derive(Default)]
struct Fix {
    severity: u8,
    loss: f64,
    // URL IDs are shared across fixes. A bit per URL keeps large audits compact.
    urls: Vec<u64>,
    needs_report_url: bool,
    example: Option<Value>,
}

#[derive(Default)]
struct CategorySummary {
    has_non_advisory: bool,
    weight: f64,
    loss: f64,
    fixes: BTreeMap<String, Fix>,
    observations: BTreeMap<String, Observation>,
}

#[derive(Default)]
struct Observation {
    observed: usize,
    unmeasured: usize,
    example: Option<Value>,
}

impl Observation {
    fn record(&mut self, row: &Value) {
        let status = s(row, "status");
        let measured = status != "not-measured";
        self.observed += usize::from(measured);
        self.unmeasured += usize::from(!measured);
        // Keep one representative observation per rule, preferring collected evidence.
        let priority = |status| (status == "not-measured", severity(status));
        if self
            .example
            .as_ref()
            .is_none_or(|example| priority(status) < priority(s(example, "status")))
        {
            self.example = Some(json!({
                "ruleId":row["ruleId"],"status":status,"message":row["message"],"pageUrl":row["details"]["pageUrl"],
                "details":evidence_lines(&row["details"]),
            }));
        }
    }
}

#[derive(Default)]
pub(crate) struct ReportSummary {
    categories: Vec<CategorySummary>,
    urls: HashMap<String, usize>,
}

impl ReportSummary {
    pub(crate) fn record(&mut self, category_index: usize, row: &Value, report_url: &str) {
        self.record_optional_url(category_index, row, Some(report_url));
    }

    pub(crate) fn record_optional_url(
        &mut self,
        category_index: usize,
        row: &Value,
        report_url: Option<&str>,
    ) {
        if category_index >= self.categories.len() {
            self.categories
                .resize_with(category_index + 1, Default::default);
        }
        let category = &mut self.categories[category_index];
        let advisory = row["advisory"] == true;
        category.has_non_advisory |= !advisory;
        let rule = s(row, "ruleId");
        if advisory
            && matches!(rule.split_once('-'), Some(("eeat" | "geo", _)))
            && row["score"].is_null()
        {
            if let Some(observation) = category.observations.get_mut(rule) {
                observation.record(row);
            } else {
                category
                    .observations
                    .entry(rule.to_owned())
                    .or_default()
                    .record(row);
            }
        }
        if advisory || row["status"] == "not-measured" || row["weight"] == 0 {
            return;
        }
        let weight = row["weight"].as_f64().unwrap_or(1.);
        category.weight += weight;
        let status = s(row, "status");
        let points = match status {
            "pass" => return,
            "warn" => 50. * weight,
            _ => 100. * weight,
        };
        category.loss += points;
        if row["overridden"]["priority"] == "ignore" {
            return;
        }
        let fix = match category.fixes.get_mut(rule) {
            Some(fix) => fix,
            None => category.fixes.entry(rule.to_owned()).or_default(),
        };
        let rank = severity(status);
        if fix.example.is_none() || rank < fix.severity {
            fix.example = Some(row.clone());
            fix.severity = rank;
        }
        fix.loss += points;
        if let Some(url) = row["details"]["pageUrl"].as_str().or(report_url) {
            let id = match self.urls.get(url) {
                Some(&id) => id,
                None => {
                    let id = self.urls.len();
                    self.urls.insert(url.to_owned(), id);
                    id
                }
            };
            let word = id / u64::BITS as usize;
            if word >= fix.urls.len() {
                fix.urls.resize(word + 1, 0);
            }
            fix.urls[word] |= 1 << (id % u64::BITS as usize);
        } else {
            fix.needs_report_url = true;
        }
    }

    pub(crate) fn finish(self, result: &Value, row_count: impl Fn(usize) -> usize) -> Value {
        let categories = array(result, "categoryResults");
        let report_url = result["url"].as_str();
        let report_url_id = report_url.and_then(|url| self.urls.get(url).copied());
        let scoring_version = scoring_version(result).unwrap_or(0);
        let impacts = scoring_impacts(result);
        let weights = categories
            .iter()
            .enumerate()
            .filter(|&(index, category)| {
                if scoring_version >= crate::engine::PRIOR_SCORING_VERSION {
                    return crate::engine::category_has_scored_results(category);
                }
                (row_count(index) == 0 && scoring_version < crate::engine::ADVISORY_SCORING_VERSION)
                    || self
                        .categories
                        .get(index)
                        .is_some_and(|c| c.has_non_advisory)
            })
            .map(|(_, category)| {
                recorded_category_weight(s(category, "categoryId"), scoring_version)
            })
            .sum::<f64>();
        let mut queue = Vec::new();
        let mut losses = Vec::new();
        let mut evidence = Vec::new();
        for (category, summary) in categories.iter().zip(self.categories) {
            let id = s(category, "categoryId");
            if is_evidence_only_category(result, category) {
                evidence.extend(summary.observations.into_iter().filter_map(
                    |(rule, observation)| {
                        let mut row = observation.example?;
                        row["categoryId"] = json!(id);
                        row["ruleName"] = json!(super::rule_metadata(&rule, "name"));
                        row["observedCount"] = json!(observation.observed);
                        row["notMeasuredCount"] = json!(observation.unmeasured);
                        Some(row)
                    },
                ));
            }
            let scale = if summary.weight > 0. && weights > 0. {
                recorded_category_weight(id, scoring_version) / weights / summary.weight
            } else {
                0.
            };
            // Model 10's one-at-a-time impacts are not additive. A single
            // page can have multiple prerequisites for a verified improvement.
            if summary.loss > 0. && impacts.is_none() {
                losses.push(json!({"categoryId":id,"categoryName":category_name(id),"estimatedPoints":round(summary.loss*scale)}));
            }
            for (rule, fix) in summary.fixes {
                let row = fix.example.as_ref().expect("fix retains an example");
                let rule_name = super::rule_metadata(&rule, "name");
                let recommendation = super::suggested_fix(row, &rule, rule_name);
                let mut affected: u32 = fix.urls.iter().map(|word| word.count_ones()).sum();
                if fix.needs_report_url && report_url.is_some() {
                    // A stored archive may put the report URL after its findings.
                    let already_counted = report_url_id.is_some_and(|id| {
                        let word = id / u64::BITS as usize;
                        let bit = id % u64::BITS as usize;
                        fix.urls
                            .get(word)
                            .is_some_and(|bits| bits & (1 << bit) != 0)
                    });
                    affected += u32::from(!already_counted);
                }
                let points = match impacts {
                    Some(impacts) => impacts[&rule].as_f64(),
                    None => Some(fix.loss * scale),
                };
                queue.push((
                    fix.severity,
                    affected,
                    points.unwrap_or(0.),
                    json!({"ruleId":rule,"categoryId":id,"categoryName":category_name(id),
                        "ruleName":rule_name,"status":row["status"],
                        "affectedUrls":affected,"estimatedPoints":points.map(round),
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
        let focus: Vec<_> = ["eeat", "geo"]
            .into_iter()
            .map(|id| {
                let selected = categories
                    .iter()
                    .enumerate()
                    .find(|(_, c)| s(c, "categoryId") == id);
                json!({"categoryId":id,"name":category_name(id),
                "score":selected.and_then(|(_, c)| scored_focus(c)),
                "state":match selected {
                    Some((_, c)) if is_evidence_only_category(result, c) => "evidence-only",
                    Some((_, c)) if scored_focus(c).is_some() => "measured",
                    Some((index, _)) if row_count(index) > 0 => "not-measured",
                    _ => "not-selected",
                }})
            })
            .collect();
        let mut summary = json!({"focusAreas":focus,
            "fixQueue":queue.into_iter().map(|(_,_,_,row)|row).collect::<Vec<_>>(),
            "lostPointsByCategory":losses,"scoreCapped":result["scoreCap"].is_object()});
        if !evidence.is_empty() {
            summary["focusEvidence"] = json!(evidence);
        }
        summary
    }
}

fn scored_focus(category: &Value) -> Option<u64> {
    (n(category, "passCount") + n(category, "warnCount") + n(category, "failCount") > 0)
        .then(|| category["score"].as_u64())
        .flatten()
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
    if refresh_legacy(result) {
        return;
    }
    let categories = array(result, "categoryResults");
    let mut summary = ReportSummary::default();
    for (index, category) in categories.iter().enumerate() {
        for row in array(category, "results") {
            summary.record_optional_url(index, row, result["url"].as_str());
        }
    }
    result["reportSummary"] =
        summary.finish(result, |index| array(&categories[index], "results").len());
}

pub(crate) fn refresh_legacy(result: &mut Value) -> bool {
    if result["coverage"]["detail"] != "aggregated" || !result["reportSummary"].is_object() {
        return false;
    }
    if let Some(queue) = result
        .pointer_mut("/reportSummary/fixQueue")
        .and_then(Value::as_array_mut)
    {
        for fix in queue
            .iter_mut()
            .filter(|fix| fix["ruleId"] == "schema-present")
        {
            fix["ruleName"] = json!(super::rule_metadata("schema-present", "name"));
            if fix["status"] == "fail"
                && (s(fix, "recommendation").is_empty()
                    || fix["recommendation"] == "Resolve the condition described in the evidence and rerun the Present check.")
            {
                fix["recommendation"] = json!(super::fix("schema-present"));
            }
        }
    }
    true
}

pub(super) fn coverage_lines(result: &Value) -> Vec<String> {
    format_coverage_lines(result, false)
}

pub(super) fn recorded_coverage_lines(result: &Value) -> Vec<String> {
    format_coverage_lines(result, true)
}

fn format_coverage_lines(result: &Value, distinguish_missing: bool) -> Vec<String> {
    let coverage = &result["ruleCoverage"];
    let counts = [
        ("catalogSize", "catalog rules"),
        ("selectedRules", "selected"),
        ("measuredResults", "measured results"),
        ("advisoryResults", "advisory results"),
        ("notMeasuredResults", "not measured"),
    ]
    .map(|(key, label)| match coverage[key].as_u64() {
        Some(count) => format!("{count} {label}"),
        None if distinguish_missing => format!("{label}: Unavailable"),
        None => format!("0 {label}"),
    });
    let mut lines = vec![counts.join(" · ")];
    if coverage["inferred"] == true {
        lines.push("Recorded results are used to infer rule selection for this report.".into());
    }
    if let Some(reasons) = coverage["unmeasuredReasons"].as_object() {
        lines.extend(reasons.iter().map(|(reason, count)| {
            if distinguish_missing && !count.is_u64() {
                format!("{reason}: Unavailable")
            } else {
                format!("{reason}: {count}")
            }
        }));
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
    sections_from(result, &result["reportSummary"], limit)
}

pub(super) fn sections_from(
    result: &Value,
    summary: &Value,
    limit: usize,
) -> Vec<(&'static str, Vec<String>)> {
    let focus = array(summary, "focusAreas")
        .iter()
        .map(|area| {
            let state = match s(area, "state") {
                "measured" => format!("{}/100 (legacy model)", n(area, "score")),
                "evidence-only" => "Evidence only".into(),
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
        let mut line = format!(
            "{}. {} · {} · {} affected URLs",
            index + 1,
            s(row, "ruleName"),
            if row["status"] == "fail" {
                "Failed"
            } else {
                "Warning"
            },
            n(row, "affectedUrls")
        );
        if row["estimatedPoints"].is_number() {
            line.push_str(&format!(" · {} estimated points", row["estimatedPoints"]));
        }
        queue.push(line);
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
    let discovery =
        super::discovery_coverage_lines(&result["coverage"]["discovery"]).collect::<Vec<_>>();
    if !discovery.is_empty() {
        result_sections.insert(0, ("URL discovery coverage", discovery));
    }
    let reliability = score_reliability_lines(result);
    if !reliability.is_empty() {
        result_sections.insert(0, ("Score reliability", reliability));
    }
    let aeo = aeo_lines(result);
    if !aeo.is_empty() {
        result_sections.push(("Local answer check (AEO)", aeo));
    }
    if !result["overallScore"].is_null() || super::score_label(result) != "Evidence only" {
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
    }
    result_sections
}

pub(super) fn score_reliability_lines(result: &Value) -> Vec<String> {
    let reliability = &result["scoreReliability"];
    let mut lines = match reliability["state"].as_str() {
        Some("incomplete") => vec!["Some required measurements are incomplete.".into()],
        Some("unavailable") => {
            vec!["A score could not be calculated from the available evidence.".into()]
        }
        Some("measured") => Vec::new(),
        _ => return Vec::new(),
    };
    if let Some((lower, upper)) = reliability["lowerBound"]
        .as_f64()
        .zip(reliability["upperBound"].as_f64())
        .filter(|(lower, upper)| lower < upper)
    {
        lines.push(format!(
            "Bounds from the available measurements: {lower}–{upper} / 100."
        ));
    }
    for (field, label) in [
        ("measuredPages", "Measured pages"),
        ("blockedPages", "Pages with verified eligibility blockers"),
        ("unmeasuredPages", "Pages missing required measurements"),
        (
            "unknownApplicabilityPages",
            "Pages with unknown applicability",
        ),
        ("notApplicablePages", "Pages outside scoring scope"),
    ] {
        if let Some(count) = reliability[field].as_u64().filter(|&count| count > 0) {
            lines.push(format!("{label}: {count}"));
        }
    }
    lines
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
    focus_evidence_from(result, &result["reportSummary"], limit)
}

pub(super) fn focus_evidence_from(result: &Value, summary: &Value, limit: usize) -> Vec<String> {
    let mut evidence = Vec::new();
    if let Some(rows) = summary["focusEvidence"].as_array() {
        for row in rows.iter().take(limit) {
            let status = s(row, "status");
            let label = if status == "not-measured" {
                "Not measured".to_owned()
            } else {
                format!("{status} (advisory)")
            };
            evidence.push(format!(
                "{} · {} · {}",
                s(row, "ruleId"),
                label,
                s(row, "message"),
            ));
            evidence.extend(
                array(row, "details")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
        }
        return evidence;
    }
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

pub(super) fn brief_head(row: &Value) -> String {
    let mut finding = format!(
        "Finding: {} · {} affected URLs",
        s(row, "status"),
        n(row, "affectedUrls"),
    );
    if row["estimatedPoints"].is_number() {
        finding.push_str(&format!(" · {} estimated points", row["estimatedPoints"]));
    }
    [
        format!("{} ({})", s(row, "ruleName"), s(row, "ruleId")),
        finding,
        format!("Evidence: {}", s(row, "evidence")),
        format!("Suggested fix: {}", s(row, "recommendation")),
        "Affected URLs and evidence".into(),
    ]
    .join("\n")
}
