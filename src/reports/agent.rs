//! Restricted report fields for agent workflows. Full exports retain the original evidence.
use super::{array, s, summary};
use crate::crawl_store::DiscardJson;
use anyhow::{Result, bail};
use serde::de::{DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::{fmt, io::Read};

const FINDING_LIMIT: usize = 20;

const PAGE_COVERAGE: &[&str] = &[
    "measured",
    "attempted",
    "failed",
    "notFetched",
    "rateLimited",
];
const DISCOVERY_COUNTS: &[&str] = &["eligible", "measured", "unmeasured"];
const RENDER_COUNTS: &[&str] = &["pagesEligible", "pagesRendered", "pagesUnmeasured"];
const RULE_COVERAGE: &[&str] = &[
    "catalogSize",
    "selectedRules",
    "measuredResults",
    "advisoryResults",
    "notMeasuredResults",
];

#[derive(Clone, Copy)]
pub enum SummaryVersion {
    V1 = 1,
    V2 = 2,
    V3 = 3,
}

impl SummaryVersion {
    pub(crate) fn select(self, mut summary: Value) -> Value {
        if let Self::V1 = self {
            summary["schemaVersion"] = json!(self as u8);
            summary.as_object_mut().unwrap().remove("scoringVersion");
            if let Some(discovery) = summary
                .pointer_mut("/coverage/discovery")
                .and_then(Value::as_object_mut)
            {
                discovery.remove("depthLimited");
            }
        }
        summary
    }
}

pub(crate) fn output_schema(version: SummaryVersion) -> Value {
    let properties = |names: &[&str]| {
        Value::Object(
            names
                .iter()
                .map(|&name| (name.to_owned(), json!({"type":"integer","minimum":0})))
                .collect(),
        )
    };
    let mut rules = properties(RULE_COVERAGE);
    rules["inferred"] = json!({"type": "boolean"});
    let object =
        |props: Value| json!({"type":"object","properties":props,"additionalProperties":false});
    let mut discovery = properties(DISCOVERY_COUNTS);
    if matches!(version, SummaryVersion::V2 | SummaryVersion::V3) {
        discovery["depthLimited"] = json!({"type":"integer","minimum":0});
    }
    let source_counts = object(properties(DISCOVERY_COUNTS));
    discovery["bySource"] = object(json!({"sitemap":source_counts,"javascript":source_counts}));
    let mut sitemap = properties(&["documentsAttempted"]);
    sitemap["enabled"] = json!({"type":"boolean"});
    sitemap["complete"] = json!({"type":"boolean"});
    discovery["sitemap"] = object(sitemap);
    let mut javascript = properties(RENDER_COUNTS);
    javascript["enabled"] = json!({"type":"boolean"});
    discovery["javascript"] = object(javascript);
    let mut pages = properties(PAGE_COVERAGE);
    pages["discovery"] = object(discovery);
    let mut schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["schemaVersion","score","pages","completionState","coverage","ruleCoverage",
            "scoreCapped","gateExitCode","findings","omittedFindings"],
        "properties": {
            "schemaVersion":{"enum":[version as u8]},
            "score":{"type":["number","null"]},
            "pages":{"type":["integer","null"],"minimum":0},
            "completionState":{"enum":["completed","completed-with-gaps",null]},
            "coverage":object(pages),
            "ruleCoverage":{"type":"object","properties":rules,"additionalProperties":false},
            "scoreCapped":{"type":"boolean"},
            "gateExitCode":{"enum":[0,1,null]},
            "findings":{
                "type":"array",
                "maxItems":FINDING_LIMIT,
                "items":{
                    "type":"object",
                    "additionalProperties":false,
                    "required":["ruleId","status","affectedPages"],
                    "properties":{
                        "ruleId":{"type":"string"},
                        "status":{"enum":["fail","warn"]},
                        "affectedPages":{"type":["integer","null"],"minimum":0}
                    }
                }
            },
            "omittedFindings":{"type":"integer","minimum":0}
        }
    });
    schema["properties"]["evidenceScope"] = json!({"type":"string"});
    if !matches!(version, SummaryVersion::V1) {
        schema["required"]
            .as_array_mut()
            .unwrap()
            .push(json!("scoringVersion"));
        schema["properties"]["scoringVersion"] = json!({"type":["integer","null"],"minimum":0});
    }
    if matches!(version, SummaryVersion::V3) {
        let fields = schema["required"].as_array_mut().expect("summary fields");
        fields.extend([
            json!("scoreState"),
            json!("provisionalScore"),
            json!("scoreBounds"),
            json!("outcomes"),
        ]);
        let score = json!({"type":["number","null"],"minimum":0,"maximum":100});
        schema["properties"]["scoreState"] =
            json!({"enum":["measured","provisional","unavailable","recorded"]});
        schema["properties"]["provisionalScore"] = score.clone();
        schema["properties"]["scoreHeadlineAvailable"] = json!({"type":"boolean"});
        schema["properties"]["crawlScopeLimited"] = json!({"type":"boolean"});
        schema["properties"]["scoreBounds"] = object(json!({"lower":score,"upper":score}));
        schema["properties"]["ruleCoverage"]["properties"]
            .as_object_mut()
            .expect("coverage fields")
            .extend(
                properties(&[
                    "diagnosticResults",
                    "notApplicableResults",
                    "unknownApplicabilityResults",
                ])
                .as_object()
                .expect("numeric fields")
                .clone(),
            );
        let outcomes = super::OUTCOME_ROLES
            .iter()
            .map(|(key, _)| {
                (
                    (*key).to_owned(),
                    object(properties(&super::OUTCOME_STATUSES)),
                )
            })
            .collect();
        schema["properties"]["outcomes"] =
            json!({"anyOf":[object(Value::Object(outcomes)),{"type":"null"}]});
        let finding = &mut schema["properties"]["findings"]["items"];
        finding["required"]
            .as_array_mut()
            .expect("finding fields")
            .extend([
                json!("scoringRole"),
                json!("failedPages"),
                json!("warningPages"),
                json!("estimatedPoints"),
            ]);
        finding["properties"]["scoringRole"] = json!({"enum":["measured","diagnostic","mixed"]});
        for field in ["failedPages", "warningPages"] {
            finding["properties"][field] = json!({"type":["integer","null"],"minimum":0});
        }
        finding["properties"]["estimatedPoints"] = score;
        finding["properties"]["affectedRuleIds"] =
            json!({"type":"array","items":{"type":"string"}});
        finding["properties"]["relationship"] =
            json!({"enum":["broken-link-target","broken-resource","redirect-target","hypothesis"]});
    }
    schema
}

pub fn summarize(result: &Value, prepared_summary: Option<&Value>) -> Value {
    summarize_version(result, prepared_summary, SummaryVersion::V1)
}

pub(crate) fn summarize_version(
    result: &Value,
    prepared_summary: Option<&Value>,
    version: SummaryVersion,
) -> Value {
    if let Some(summary) = prepared_summary.or_else(|| {
        result
            .get("reportSummary")
            .filter(|summary| summary["fixQueue"].is_array())
    }) {
        return version.select(project(result, summary, version));
    }
    let mut computed = summary::ReportSummary::default();
    for (index, category) in array(result, "categoryResults").iter().enumerate() {
        for row in array(category, "results") {
            computed.record_optional_url(index, row, result["url"].as_str());
        }
    }
    let fixes = match computed.try_finish(result, |index| {
        array(&result["categoryResults"][index], "results").len()
    }) {
        Ok(fixes) => fixes,
        Err(error) => return json!({"error":format!("Preparing audit summary: {error:#}")}),
    };
    version.select(project(result, &fixes, version))
}

fn number_fields(source: &Value, names: &[&str]) -> Value {
    Value::Object(
        names
            .iter()
            .filter_map(|&name| Some((name.to_owned(), json!(source[name].as_u64()?))))
            .collect(),
    )
}

pub(crate) fn discovery_coverage(source: &Value) -> Option<Value> {
    source.as_object()?;
    let mut summary = number_fields(source, DISCOVERY_COUNTS);
    for name in ["sitemap", "javascript"] {
        if source["bySource"][name].is_object() {
            summary["bySource"][name] = number_fields(&source["bySource"][name], DISCOVERY_COUNTS);
        }
    }
    for (name, counts, flags) in [
        (
            "sitemap",
            &["documentsAttempted"][..],
            &["enabled", "complete"][..],
        ),
        ("javascript", RENDER_COUNTS, &["enabled"][..]),
    ] {
        if source[name].is_object() {
            let mut dimensions = number_fields(&source[name], counts);
            for flag in flags {
                if let Some(value) = source[name][flag].as_bool() {
                    dimensions[flag] = json!(value);
                }
            }
            summary[name] = dimensions;
        }
    }
    Some(summary)
}

fn project(result: &Value, report_summary: &Value, version: SummaryVersion) -> Value {
    let repairs = matches!(version, SummaryVersion::V3);
    let mut findings = Vec::new();
    let mut omitted = 0;
    let queue = if repairs {
        summary::repair_queue(report_summary).unwrap_or_default()
    } else {
        array(report_summary, "fixQueue")
    };
    for row in queue {
        let rule = s(row, "ruleId");
        let status = s(row, "status");
        if !matches!(status, "fail" | "warn") || crate::engine::rule_definition(rule).is_none() {
            omitted += 1;
            continue;
        }
        if repairs {
            let role = match s(row, "scoringRole") {
                "diagnostic" => "diagnostic",
                "mixed" => "mixed",
                _ => "measured",
            };
            let mut finding = json!({
                "ruleId":rule,"status":status,"scoringRole":role,
                "affectedPages":row["affectedUrls"].as_u64(),
                "failedPages":row["failedPages"].as_u64(),
                "warningPages":row["warningPages"].as_u64(),
                "estimatedPoints":row["estimatedPoints"].as_f64().filter(|n| (0.0..=100.0).contains(n)),
            });
            // Restricted summaries expose only registry IDs and a fixed enum.
            let relation = if row["hypothesis"].is_string() {
                Some("hypothesis")
            } else {
                row["sharedCause"]["kind"].as_str().filter(|v| {
                    matches!(
                        *v,
                        "broken-link-target" | "broken-resource" | "redirect-target"
                    )
                })
            };
            if let Some(relation) = relation {
                finding["relationship"] = json!(relation);
                let ids = array(row, "affectedRuleIds")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|id| crate::engine::rule_definition(id).is_some())
                    .take(crate::engine::rule_count())
                    .collect::<Vec<_>>();
                if !ids.is_empty() {
                    finding["affectedRuleIds"] = json!(ids);
                }
            }
            findings.push(finding);
        } else if let (Some(failed), Some(warned)) =
            (row["failedPages"].as_u64(), row["warningPages"].as_u64())
        {
            for (status, pages) in [("fail", failed), ("warn", warned)] {
                if pages > 0 {
                    findings
                        .push(json!({"ruleId": rule, "status": status, "affectedPages": pages}));
                }
            }
        } else {
            findings.push(json!({
                "ruleId": rule,
                "status": status,
                "affectedPages": if status == "warn" { row["affectedUrls"].as_u64() } else { None },
            }));
        }
    }
    if !repairs {
        findings.sort_by_key(|row| row["status"] != "fail");
    }
    omitted += findings.len().saturating_sub(FINDING_LIMIT);
    findings.truncate(FINDING_LIMIT);

    let mut coverage = number_fields(&result["coverage"], PAGE_COVERAGE);
    let recorded_discovery = &result["coverage"]["discovery"];
    if let Some(mut discovery) = discovery_coverage(recorded_discovery) {
        if let Some(depth_limited) = recorded_discovery["depthLimited"].as_u64() {
            discovery["depthLimited"] = json!(depth_limited);
        }
        coverage["discovery"] = discovery;
    }
    let computed_coverage;
    let rules = if let Some(coverage) = result.get("ruleCoverage").filter(|value| value.is_object())
    {
        coverage
    } else {
        computed_coverage = summary::rule_coverage(result, crate::engine::rule_count(), None);
        &computed_coverage
    };
    let mut rule_coverage = number_fields(rules, RULE_COVERAGE);
    if repairs {
        rule_coverage
            .as_object_mut()
            .expect("coverage fields")
            .extend(
                number_fields(
                    rules,
                    &[
                        "diagnosticResults",
                        "notApplicableResults",
                        "unknownApplicabilityResults",
                    ],
                )
                .as_object()
                .expect("numeric fields")
                .clone(),
            );
    }
    if let Some(inferred) = rules["inferred"].as_bool() {
        rule_coverage["inferred"] = json!(inferred);
    }
    let completion = match result["completionState"].as_str() {
        Some("completed") => Some("completed"),
        Some("completed-with-gaps") => Some("completed-with-gaps"),
        _ => None,
    };
    let mut projection = json!({
        "schemaVersion": version as u8,
        "score": verified_summary_score(result).as_f64(),
        "scoringVersion": super::scoring_version(result),
        "pages": result["crawledPages"].as_u64(),
        "completionState": completion,
        "coverage": coverage,
        "ruleCoverage": rule_coverage,
        "scoreCapped": result["scoreCap"].is_object(),
        "gateExitCode": result["gate"]["exitCode"].as_u64().filter(|&code| code <= 1),
        "findings": findings,
        "omittedFindings": omitted,
    });
    if let Some(scope) = result["run"]["evidenceScope"].as_str() {
        projection["evidenceScope"] = json!(scope);
    }
    if repairs {
        let reliability = &result["scoreReliability"];
        let numeric = |score: &Value| score.as_f64().filter(|n| (0.0..=100.0).contains(n));
        let score =
            numeric(&result["overallScoreExact"]).or_else(|| numeric(&result["overallScore"]));
        let state = match (score, s(reliability, "state")) {
            (None, _) | (_, "unavailable") => "unavailable",
            (Some(_), _) if super::provisional_score(result) => "provisional",
            (Some(_), "measured") => "measured",
            _ => "recorded",
        };
        projection["scoreState"] = json!(state);
        projection["score"] = json!(score.filter(|_| matches!(state, "measured" | "recorded")));
        projection["provisionalScore"] = json!(score.filter(|_| state == "provisional"));
        projection["scoreBounds"] = json!({"lower":numeric(&reliability["lowerBound"]),"upper":numeric(&reliability["upperBound"])});
        if super::score_is_withheld(result) {
            projection["scoreHeadlineAvailable"] = json!(false);
        }
        if reliability["crawlScopeLimited"] == true {
            projection["crawlScopeLimited"] = json!(true);
        }
        projection["outcomes"] = super::outcome_totals(result)
            .map(super::outcome_object)
            .unwrap_or(Value::Null);
    }
    projection
}

/// Fixed agent summaries cannot describe a provisional score's reliability.
pub(crate) fn verified_summary_score(result: &Value) -> &Value {
    if super::provisional_score(result) || result["scoreReliability"]["state"] == "unavailable" {
        &Value::Null
    } else {
        &result["overallScore"]
    }
}

pub fn read_summary(reader: impl Read) -> Result<Value> {
    read_summary_version(reader, SummaryVersion::V1)
}

fn summary_header(reader: impl Read) -> Result<Value> {
    let (mut header, scan) = read_report(reader, ReadMode::Summary, &mut |_, _| Ok(()))?;
    scan.finish(&mut header, false)?;
    Ok(header)
}

pub(crate) fn read_priorities(reader: &mut dyn Read) -> Result<Value> {
    let header = summary_header(reader)?;
    Ok(summary::repair_queue(&header["reportSummary"])
        .unwrap_or_default()
        .iter()
        .take(3)
        .map(|fix| {
            json!({
                "ruleId": fix["ruleId"], "ruleName": fix["ruleName"], "status": fix["status"],
                "relationship": fix["sharedCause"]["kind"],
                "sharedCause": fix["sharedCause"], "affectedUrls": fix["affectedUrls"],
                "affectedUrlExamples": fix["affectedUrlExamples"],
                "recommendation": fix["recommendation"],
            })
        })
        .collect())
}

pub fn read_summary_version(reader: impl Read, version: SummaryVersion) -> Result<Value> {
    let header = summary_header(reader)?;
    Ok(version.select(project(&header, &header["reportSummary"], version)))
}

#[derive(Clone, Copy)]
pub struct EvidenceFilter<'a> {
    pub rule: &'a str,
    pub url: Option<&'a str>,
    pub status: Option<&'a str>,
    pub limit: usize,
}

pub const EVIDENCE_BYTES: usize = 12_000;

pub fn read_evidence(reader: impl Read, filter: EvidenceFilter<'_>) -> Result<Value> {
    let mut evidence = Evidence {
        filter,
        total: 0,
        pages: Vec::new(),
        remaining: EVIDENCE_BYTES - 256,
    };
    read_report(reader, ReadMode::Evidence, &mut |_, row| {
        evidence.record(row);
        Ok(())
    })?;
    Ok(json!({
        "total": evidence.total,
        "truncated": evidence.total > evidence.pages.len(),
        "pages": evidence.pages,
    }))
}

/// A response row must fit in full, including its JSON array separator.
pub(crate) struct EvidenceBuffer {
    pub(crate) bytes: Vec<u8>,
    pub(crate) full: bool,
    remaining: usize,
}
impl EvidenceBuffer {
    pub(crate) fn new(remaining: usize) -> Self {
        Self {
            bytes: Vec::new(),
            full: false,
            remaining,
        }
    }
}
impl std::io::Write for EvidenceBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() >= self.remaining {
            self.full = true;
            return Err(std::io::Error::other(
                "Evidence exceeds the requested preview",
            ));
        }
        self.remaining -= bytes.len();
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Keep a contiguous page of complete evidence rows within the byte budget.
pub(crate) fn limit_evidence(mut result: Value, bytes: usize, offset: usize) -> Value {
    let mut remaining = bytes.saturating_sub(256);
    if let Some(pages) = result["pages"].as_array_mut() {
        let returned = pages
            .iter()
            .take_while(|row| fits(row, &mut remaining))
            .count();
        pages.truncate(returned);
    }
    let returned = array(&result, "pages").len();
    result["truncated"] = json!(
        result["total"]
            .as_u64()
            .is_some_and(|total| total > (offset + returned) as u64)
    );
    result
}

fn fits(row: &Value, remaining: &mut usize) -> bool {
    if *remaining == 0 {
        return false;
    }
    let mut buffer = EvidenceBuffer::new(*remaining);
    let size =
        serde_json::to_writer(&mut buffer, row).map_or(usize::MAX, |_| buffer.bytes.len() + 1);
    if let Some(left) = remaining.checked_sub(size) {
        *remaining = left;
        true
    } else {
        *remaining = 0;
        false
    }
}

struct Evidence<'a> {
    filter: EvidenceFilter<'a>,
    total: usize,
    pages: Vec<Value>,
    remaining: usize,
}

impl Evidence<'_> {
    fn record(&mut self, row: &Value) {
        if row["ruleId"] == self.filter.rule
            && self
                .filter
                .url
                .is_none_or(|url| row["details"]["pageUrl"] == url)
            && super::rule_page_matches_status(row, self.filter.status)
        {
            self.total += 1;
            if self.pages.len() < self.filter.limit && self.remaining > 0 {
                let row = super::rule_page_row(row);
                if fits(&row, &mut self.remaining) {
                    self.pages.push(row);
                }
            }
        }
    }
}

struct SummaryScan {
    extractions: crate::engine::Lists,
    deferred: Option<super::Deferred>,
    inventory: Option<ExportRows>,
    summary: summary::ReportSummary,
    coverage: summary::RuleCoverage,
    counts: Vec<usize>,
    outcomes: Vec<Option<Value>>,
    aggregated: bool,
}

impl SummaryScan {
    fn finish(mut self, header: &mut Value, export: bool) -> Result<()> {
        let aggregated = self.aggregated || header["coverage"]["detail"] == "aggregated";
        // A sample row cannot stand in for every page result when exporting old archives.
        if export && aggregated {
            header["coverage"]["detail"] = json!("aggregated");
            return Ok(());
        }
        if !header["ruleCoverage"].is_object() {
            header["ruleCoverage"] = self.coverage.finish();
        }
        if !header["reportSummary"]["fixQueue"].is_array() {
            header["reportSummary"] = self
                .summary
                .try_finish(header, |index| self.counts[index])?;
        } else if !aggregated {
            self.summary.restore_severity_counts(header)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum ReadMode {
    Summary,
    Evidence,
    Findings {
        defer: bool,
    },
    Text,
    Export {
        inventory: bool,
        inventory_only: bool,
        issue: bool,
    },
}

impl ReadMode {
    fn summarizes(self) -> bool {
        matches!(
            self,
            Self::Summary
                | Self::Text
                | Self::Export {
                    inventory_only: false,
                    ..
                }
        )
    }
}

// Keep custom extraction pages on the same ordered store used by live
// audits. Console and LLM take a preview. Markdown replays every value.
enum TextPart {
    Extras,
    Custom,
    Extractions,
    Entry(usize),
    Pages(usize),
}
struct TextExtras<'a>(&'a mut crate::engine::Lists, TextPart);
impl<'de> DeserializeSeed<'de> for TextExtras<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for TextExtras<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("audit extras")
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        use TextPart::*;
        let mut fields = serde_json::Map::new();
        let mut record = crate::resource::json::Record::default();
        while let Some(key) = map.next_key::<String>()? {
            let part = match (&self.1, key.as_str()) {
                (Extras, "custom") => Custom,
                (Custom, "extractions") => Extractions,
                (Entry(i), "pages") => Pages(*i),
                (
                    Extras,
                    "crawlerResponseComparison"
                    | "robotsDiagnostics"
                    | "aeo"
                    | "externalLinks"
                    | "linkScoreSummary",
                )
                | (Custom, "searches")
                | (Entry(_), _) => {
                    fields.insert(key, map.next_value_seed(&mut record)?);
                    continue;
                }
                _ => {
                    map.next_value::<DiscardJson>()?;
                    continue;
                }
            };
            if fields.contains_key(&key) {
                return Err(M::Error::custom("Duplicate extraction section"));
            }
            fields.insert(key, map.next_value_seed(TextExtras(self.0, part))?);
        }
        Ok(Value::Object(fields))
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Value, S::Error> {
        let mut entries = Vec::new();
        match self.1 {
            TextPart::Extractions => {
                while let Some(value) =
                    seq.next_element_seed(TextExtras(self.0, TextPart::Entry(entries.len())))?
                {
                    if !value.is_object() {
                        return Err(S::Error::custom("Invalid extraction entry"));
                    }
                    entries.push(value);
                }
            }
            TextPart::Pages(i) => {
                let key = format!("extract:{i}");
                let mut record = crate::resource::json::Record::default();
                while let Some(page) = record.next(&mut seq)? {
                    self.0
                        .append(&key, &page, false)
                        .map_err(S::Error::custom)?;
                }
            }
            _ => return Err(S::Error::custom("Unexpected extraction array")),
        }
        Ok(Value::Array(entries))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportExtras<T> {
    crawl_index: Option<ExportCrawlIndex<T>>,
    fix_validation: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct ExportCrawlIndex<T> {
    rows: Option<T>,
    scope: Option<Value>,
    coverage: Option<Value>,
}

/// Store the original rows before the export filter and redaction passes.
struct ExportRows(rusqlite::Connection);
impl<'de> Deserialize<'de> for ExportRows {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Rows;
        impl<'de> Visitor<'de> for Rows {
            type Value = ExportRows;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("inventory rows")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<ExportRows, A::Error> {
                let db = crate::resource::scratch().map_err(A::Error::custom)?;
                db.execute_batch("CREATE TABLE pages(data TEXT)")
                    .map_err(A::Error::custom)?;
                let mut insert = db
                    .prepare("INSERT INTO pages VALUES(?1)")
                    .map_err(A::Error::custom)?;
                let mut record = crate::resource::json::Record::default();
                while let Some(row) = record.next(&mut items)? {
                    insert
                        .execute([serde_json::to_string(&row).map_err(A::Error::custom)?])
                        .map_err(A::Error::custom)?;
                }
                drop(insert);
                Ok(ExportRows(db))
            }
        }
        d.deserialize_seq(Rows)
    }
}

pub(super) fn read_export(
    reader: impl Read,
    inventory: bool,
    inventory_only: bool,
    issue: bool,
    visit: &mut impl FnMut(&Value) -> Result<()>,
) -> Result<(Value, Option<crate::explorer::Source<'static>>)> {
    let (mut header, mut scan) = read_report(
        reader,
        ReadMode::Export {
            inventory,
            inventory_only,
            issue,
        },
        &mut |_, row| visit(row),
    )?;
    let source = scan.inventory.take().map(|rows| crate::explorer::Source {
        rows: crate::explorer::SourceRows::Archived(rows.0),
        header: header["extras"]["crawlIndex"].clone(),
        run: Value::Null,
    });
    if !inventory_only {
        scan.finish(&mut header, true)?;
    }
    Ok((header, source))
}

pub(crate) fn read_finding_rows(
    reader: impl Read,
    visit: &mut impl FnMut(usize, &Value) -> Result<()>,
) -> Result<Value> {
    let (header, _) = read_report(
        reader,
        ReadMode::Findings { defer: false },
        &mut |index, row| visit(index, row),
    )?;
    Ok(header)
}

pub(super) fn read_group_rows(
    reader: impl Read,
    visit: &mut RowVisitor<'_>,
) -> Result<(Value, super::Deferred)> {
    let (header, scan) = read_report(reader, ReadMode::Findings { defer: true }, visit)?;
    Ok((
        header,
        scan.deferred.expect("group reader stages URL lists"),
    ))
}

pub(super) fn read_text_rows(
    reader: impl Read,
    visit: &mut RowVisitor<'_>,
) -> Result<(Value, crate::engine::Lists)> {
    let (mut header, mut scan) = read_report(reader, ReadMode::Text, visit)?;
    if !header["ruleCoverage"].is_object() {
        header["ruleCoverage"] = scan.coverage.finish();
    }
    if !scan.aggregated && header["coverage"]["detail"] != "aggregated" {
        scan.summary.restore_severity_counts(&mut header)?;
    }
    if !summary::refresh_legacy(&mut header) {
        header["reportSummary"] = scan
            .summary
            .try_finish(&header, |index| scan.counts[index])?;
    }
    Ok((header, scan.extractions))
}

type RowVisitor<'a> = dyn FnMut(usize, &mut Value) -> Result<()> + 'a;

fn read_report(
    reader: impl Read,
    mode: ReadMode,
    visit: &mut RowVisitor<'_>,
) -> Result<(Value, SummaryScan)> {
    let mut scan = SummaryScan {
        extractions: Default::default(),
        deferred: if matches!(mode, ReadMode::Findings { defer: true }) {
            Some(super::Deferred::new()?)
        } else {
            None
        },
        inventory: None,
        summary: summary::ReportSummary::default(),
        coverage: summary::RuleCoverage::new(crate::engine::rule_count(), None),
        counts: Vec::new(),
        outcomes: Vec::new(),
        aggregated: false,
    };
    let mut parser = serde_json::Deserializer::from_reader(crate::resource::json::input(reader));
    let mut header = ReportReader {
        scan: &mut scan,
        mode,
        visit,
        allow_wrapper: true,
    }
    .deserialize(&mut parser)?;
    parser.end()?;
    if !header["categoryResults"].is_array() {
        bail!("Expected a Sonjoo JSON audit report");
    }
    if !scan.aggregated
        && header["coverage"]["detail"] != "aggregated"
        && let Some(categories) = header["categoryResults"].as_array_mut()
    {
        for (category, outcomes) in categories
            .iter_mut()
            .zip(std::mem::take(&mut scan.outcomes))
        {
            if let Some(outcomes) = outcomes.filter(|_| !category["outcomes"].is_object()) {
                category["outcomes"] = outcomes;
            }
        }
    }
    Ok((header, scan))
}

struct ReportReader<'a, 'b> {
    scan: &'a mut SummaryScan,
    mode: ReadMode,
    visit: &'a mut RowVisitor<'b>,
    allow_wrapper: bool,
}

impl<'de> DeserializeSeed<'de> for ReportReader<'_, '_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, input: D) -> Result<Value, D::Error> {
        input.deserialize_map(self)
    }
}

/// Projection of metadata without per-URL coverage and CI failure lists.
pub(super) struct Metadata(pub(super) Value);
impl<'de> Visitor<'de> for Metadata {
    type Value = Metadata;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("audit metadata")
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Metadata, E> {
        Ok(Metadata(Value::Null))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<Metadata, M::Error> {
        let mut fields = json!({});
        let mut record = crate::resource::json::Record::default();
        while let Some(key) = map.next_key::<String>()? {
            if matches!(key.as_str(), "pages" | "failedCiRules") {
                map.next_value::<serde::de::IgnoredAny>()?;
            } else {
                fields[&key] = map.next_value_seed(&mut record)?;
            }
        }
        Ok(Metadata(fields))
    }
}
impl<'de> serde::Deserialize<'de> for Metadata {
    fn deserialize<D: serde::Deserializer<'de>>(parser: D) -> std::result::Result<Self, D::Error> {
        parser.deserialize_any(Self(Value::Null))
    }
}
impl<'de> Visitor<'de> for ReportReader<'_, '_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a Sonjoo audit report")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let mut header = json!({});
        let mut wrapped = None;
        let mut record = crate::resource::json::Record::default();
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "result" if self.allow_wrapper => {
                    if wrapped.is_some() || header["categoryResults"].is_array() {
                        return Err(M::Error::custom("Ambiguous audit report"));
                    }
                    // A saved report wraps the actual audit inside result.
                    wrapped = Some(map.next_value_seed(ReportReader {
                        scan: self.scan,
                        mode: self.mode,
                        visit: self.visit,
                        allow_wrapper: false,
                    })?);
                }
                "categoryResults" => {
                    if wrapped.is_some() || header["categoryResults"].is_array() {
                        return Err(M::Error::custom("Ambiguous audit report"));
                    }
                    header[&key] = json!(map.next_value_seed(CategoryReader {
                        scan: self.scan,
                        mode: self.mode,
                        visit: self.visit,
                    })?);
                }
                "run" | "scoringVersion" | "overallScore" | "overallScoreExact"
                | "scoringImpact"
                    if !matches!(self.mode, ReadMode::Evidence) =>
                {
                    header[&key] = map.next_value_seed(&mut record)?;
                }
                "coverage" if matches!(self.mode, ReadMode::Findings { defer: false }) => {
                    header[&key] = map.next_value::<Metadata>()?.0;
                }
                "gate" | "coverage"
                    if !matches!(self.mode, ReadMode::Evidence | ReadMode::Findings { .. }) =>
                {
                    header[&key] = map.next_value::<Metadata>()?.0;
                }
                "crawledPages"
                | "completionState"
                | "ruleCoverage"
                | "scoreReliability"
                | "scoreHeadlineAvailable"
                | "scoreCap"
                | "reportSummary"
                | "scoringRulesSelected"
                    if !matches!(self.mode, ReadMode::Evidence | ReadMode::Findings { .. }) =>
                {
                    header[&key] = map.next_value_seed(&mut record)?;
                }
                "url" | "timestamp"
                    if matches!(self.mode, ReadMode::Text | ReadMode::Export { .. }) =>
                {
                    header[&key] = map.next_value_seed(&mut record)?;
                }
                "schemaVersion" | "waivedCaps" if matches!(self.mode, ReadMode::Text) => {
                    header[&key] = map.next_value_seed(&mut record)?;
                }
                "extras" if matches!(self.mode, ReadMode::Text) => {
                    header[&key] = map.next_value_seed(TextExtras(
                        &mut self.scan.extractions,
                        TextPart::Extras,
                    ))?;
                }
                "page"
                    if matches!(
                        self.mode,
                        ReadMode::Export {
                            inventory: true,
                            ..
                        }
                    ) =>
                {
                    header[&key] = map.next_value_seed(&mut record)?;
                }
                "extras" if matches!(self.mode, ReadMode::Export { .. }) => {
                    if matches!(
                        self.mode,
                        ReadMode::Export {
                            inventory: true,
                            ..
                        }
                    ) {
                        let extras: Option<ExportExtras<ExportRows>> = map.next_value()?;
                        if extras
                            .as_ref()
                            .is_some_and(|extras| extras.fix_validation.is_some())
                        {
                            header["extras"]["hasFixValidation"] = json!(true);
                        }
                        if let Some(inventory) = extras.and_then(|extras| extras.crawl_index) {
                            self.scan.inventory = inventory.rows;
                            header["extras"]["crawlIndex"] = json!({
                                "scope":inventory.scope,"coverage":inventory.coverage
                            });
                        }
                    } else {
                        let extras: Option<ExportExtras<IgnoredAny>> = map.next_value()?;
                        if extras
                            .as_ref()
                            .is_some_and(|extras| extras.fix_validation.is_some())
                        {
                            header["extras"]["hasFixValidation"] = json!(true);
                        }
                        if let Some(inventory) = extras.and_then(|extras| extras.crawl_index) {
                            header["extras"]["crawlIndex"] = json!({
                                "scope":inventory.scope,"coverage":inventory.coverage
                            });
                        }
                    }
                }
                _ if matches!(self.mode, ReadMode::Findings { .. } | ReadMode::Text) => {
                    map.next_value::<DiscardJson>()?;
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(wrapped.unwrap_or(header))
    }
}

struct CategoryReader<'a, 'b> {
    scan: &'a mut SummaryScan,
    mode: ReadMode,
    visit: &'a mut RowVisitor<'b>,
}

impl<'de> DeserializeSeed<'de> for CategoryReader<'_, '_> {
    type Value = Vec<Value>;

    fn deserialize<D: Deserializer<'de>>(self, input: D) -> Result<Self::Value, D::Error> {
        input.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for CategoryReader<'_, '_> {
    type Value = Vec<Value>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("audit categories")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut input: S) -> Result<Self::Value, S::Error> {
        let mut categories = Vec::new();
        while let Some(category) = input.next_element_seed(Category {
            index: categories.len(),
            scan: self.scan,
            mode: self.mode,
            visit: self.visit,
        })? {
            categories.push(category);
        }
        Ok(categories)
    }
}

struct Category<'a, 'b> {
    index: usize,
    scan: &'a mut SummaryScan,
    mode: ReadMode,
    visit: &'a mut RowVisitor<'b>,
}

impl<'de> DeserializeSeed<'de> for Category<'_, '_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, input: D) -> Result<Value, D::Error> {
        input.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Category<'_, '_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an audit category")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let mut category = json!({});
        let mut count = 0;
        let mut saw_rows = false;
        let mut outcomes = super::RecordedOutcomes::default();
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "results"
                    if !matches!(
                        self.mode,
                        ReadMode::Export {
                            inventory_only: true,
                            ..
                        }
                    ) =>
                {
                    if matches!(self.mode, ReadMode::Findings { .. } | ReadMode::Text) && saw_rows {
                        return Err(M::Error::custom("Audit category has duplicate results"));
                    }
                    saw_rows = true;
                    count = map.next_value_seed(Rows {
                        index: self.index,
                        scan: self.scan,
                        mode: self.mode,
                        visit: self.visit,
                        outcomes: (self.mode.summarizes() && !category["outcomes"].is_object())
                            .then_some(&mut outcomes),
                    })?;
                }
                "categoryId" => {
                    category[&key] = map.next_value()?;
                }
                "passCount" | "warnCount" | "failCount" | "outcomes"
                    if !matches!(self.mode, ReadMode::Findings { .. }) =>
                {
                    category[&key] = map.next_value()?;
                }
                "categoryName" | "score" | "scoreExact" | "scoreState" | "scoreCoverage"
                | "advisoryCount" | "notMeasuredCount"
                    if matches!(self.mode, ReadMode::Text | ReadMode::Export { .. }) =>
                {
                    category[&key] = map.next_value()?;
                }
                _ if matches!(self.mode, ReadMode::Findings { .. } | ReadMode::Text) => {
                    map.next_value::<DiscardJson>()?;
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        self.scan.counts.push(count);
        self.scan.outcomes.push(outcomes.finish());
        Ok(category)
    }
}

struct Rows<'a, 'b> {
    index: usize,
    scan: &'a mut SummaryScan,
    mode: ReadMode,
    visit: &'a mut RowVisitor<'b>,
    outcomes: Option<&'a mut super::RecordedOutcomes>,
}

impl<'de> DeserializeSeed<'de> for Rows<'_, '_> {
    type Value = usize;

    fn deserialize<D: Deserializer<'de>>(self, input: D) -> Result<usize, D::Error> {
        input.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Rows<'_, '_> {
    type Value = usize;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("audit rule results")
    }

    fn visit_seq<S: SeqAccess<'de>>(mut self, mut input: S) -> Result<usize, S::Error> {
        let mut count = 0;
        let mut record = crate::resource::json::Record::default();
        while let Some(mut row) = match self.mode {
            ReadMode::Summary | ReadMode::Export { issue: false, .. } => {
                super::download::projected_row(&mut input, false, &mut record)?
            }
            ReadMode::Text => super::download::projected_row(&mut input, true, &mut record)?,
            ReadMode::Findings { defer: true } => super::download::read_row(
                &mut input,
                false,
                self.scan.deferred.as_mut(),
                &mut record,
            )?,
            _ => record.next(&mut input)?,
        } {
            // Historical aggregates can synthesize a warning group from a
            // sample. Convert its literal lists to the same private ranges.
            if let Some(deferred) = &mut self.scan.deferred {
                for sample in row
                    .get_mut("samplePages")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if let Some(details) = sample.get_mut("details") {
                        for (name, value) in details.as_object_mut().into_iter().flatten() {
                            if super::Deferred::external(name) {
                                *value = deferred
                                    .capture(|out| Ok(serde_json::to_writer(out, value)?))
                                    .map_err(S::Error::custom)?;
                            }
                        }
                    }
                }
            }
            count += 1;
            if let Some(outcomes) = self.outcomes.as_deref_mut() {
                outcomes.record(&row);
            }
            if self.mode.summarizes() {
                // Older single-page reports can omit pageUrl.
                let report_url = (!matches!(self.mode, ReadMode::Text)).then_some("");
                self.scan
                    .summary
                    .record_optional_url(self.index, &row, report_url);
                self.scan.coverage.record(&row);
                self.scan.aggregated |=
                    row["samplePages"].is_array() || row["affectedPages"].is_u64();
            }
            (self.visit)(self.index, &mut row).map_err(S::Error::custom)?;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_three_separates_provisional_scores_and_mixed_repair_evidence() {
        let report = json!({
            "overallScore":97,"overallScoreExact":96.7,"scoringVersion":11,"crawledPages":10,
            "scoreReliability":{"state":"incomplete","lowerBound":64.5,"upperBound":98.0},
            "categoryResults":[{"categoryId":"links","outcomes":{
                "measured":{"pass":1,"warn":2,"fail":1,"notMeasured":0},
                "diagnostic":{"pass":1,"warn":1,"fail":1,"notMeasured":0}
            },"results":[]}],
            "reportSummary":{
                "fixQueue":[{"ruleId":"core-title-present","status":"fail","affectedUrls":1,
                    "failedPages":1,"warningPages":0}],
                "repairQueue":[
                    {"ruleId":"links-orphan-pages","status":"warn","scoringRole":"diagnostic",
                        "hypothesis":"PRIVATE EVIDENCE", "affectedRuleIds":["links-orphan-pages","PRIVATE EVIDENCE"],
                        "evidence":"PRIVATE EVIDENCE", "affectedUrls":1,"failedPages":0,"warningPages":1},
                    {"ruleId":"links-broken-internal","status":"fail","scoringRole":"mixed",
                        "affectedUrls":4,"failedPages":1,"warningPages":3,"estimatedPoints":2.25}
                ]
            }
        });
        let v3 = summarize_version(&report, None, SummaryVersion::V3);
        assert_eq!(v3["schemaVersion"], 3);
        assert_eq!(v3["scoreState"], "provisional");
        assert_eq!(v3["provisionalScore"], 96.7);
        assert!(v3["score"].is_null());
        assert_eq!(v3["scoreBounds"], json!({"lower":64.5,"upper":98.0}));
        assert_eq!(v3["outcomes"]["diagnostic"]["fail"], 1);
        assert_eq!(v3["findings"][0]["ruleId"], "links-orphan-pages");
        assert_eq!(v3["findings"][0]["relationship"], "hypothesis");
        assert_eq!(
            v3["findings"][0]["affectedRuleIds"],
            json!(["links-orphan-pages"])
        );
        assert_eq!(v3["findings"][1]["failedPages"], 1);
        assert_eq!(v3["findings"][1]["warningPages"], 3);
        assert_eq!(v3["findings"][1]["estimatedPoints"], 2.25);
        assert!(!v3.to_string().contains("PRIVATE EVIDENCE"));
        let archive = serde_json::to_vec(&report).unwrap();
        assert_eq!(
            read_summary_version(archive.as_slice(), SummaryVersion::V3).unwrap(),
            v3
        );
        let v2 = read_summary_version(archive.as_slice(), SummaryVersion::V2).unwrap();
        assert_eq!(v2["findings"][0]["ruleId"], "core-title-present");
        assert!(v2.get("scoreState").is_none());
        assert!(v2.get("outcomes").is_none());
    }

    #[test]
    fn streamed_summary_matches_memory_and_excludes_evidence() {
        const MARKER: &str = "external-marker";
        let result = json!({
            "url": format!("https://example.test/{MARKER}"),
            "overallScore": 70,
            "crawledPages": 1,
            "completionState": "completed-with-gaps",
            "coverage": {"attempted": 2, "measured": 1, "failed": 1, "pages": [MARKER],
                "discovery": {"eligible": 2, "measured": 1, "unmeasured": 1,
                    "sitemap": {"enabled": true, "complete": false, "documentsAttempted": 2,
                        "gaps": [{"url": MARKER}]},
                    "javascript": {"enabled": true, "pagesEligible": 2,
                        "pagesRendered": 1, "pagesUnmeasured": 1}} },
            "gate": {"exitCode": 1, "reason": MARKER},
            "categoryResults": [{
                "categoryId": "core",
                "results": [{
                    "ruleId": "core-title-length", "status": "warn", "weight": 1,
                    "message": MARKER, "details": {"title": MARKER, "pageUrl": "https://example.test/"}
                }, {
                    "ruleId": "core-title-present", "status": "not-measured", "reason": MARKER
                }]
            }]
        });
        let wrapped = serde_json::to_vec(&json!({"result": result})).unwrap();
        let summary = read_summary(wrapped.as_slice()).unwrap();
        assert_eq!(summary, summarize(&result, None));
        assert_eq!(
            summary["coverage"]["discovery"]["sitemap"]["complete"],
            false
        );
        assert!(
            summary["coverage"]["discovery"]["sitemap"]
                .get("gaps")
                .is_none()
        );
        assert_eq!(
            summary["coverage"]["discovery"]["javascript"]["pagesUnmeasured"],
            1
        );
        assert!(!summary.to_string().contains(MARKER));
        assert_eq!(summary["coverage"]["attempted"], 2);
        assert_eq!(summary["ruleCoverage"]["notMeasuredResults"], 1);
        assert_eq!(summary["gateExitCode"], 1);
        assert_eq!(
            summary["findings"],
            json!([{
                "ruleId": "core-title-length", "status": "warn", "affectedPages": 1
            }])
        );

        let evidence = read_evidence(
            wrapped.as_slice(),
            EvidenceFilter {
                rule: "core-title-length",
                url: Some("https://example.test/"),
                status: Some("warn"),
                limit: 3,
            },
        )
        .unwrap();
        assert_eq!(evidence["pages"][0]["details"]["title"], MARKER);
        assert_eq!(evidence["truncated"], false);
    }

    #[test]
    fn large_evidence_is_omitted_without_losing_the_match_count() {
        let payload = json!({
            "total": 2,
            "pages": [{"details": "x".repeat(2000)}, {"details": "small"}]
        });
        let bounded = limit_evidence(payload, 1024, 0);
        assert_eq!(bounded, json!({"total": 2, "truncated": true, "pages": []}));
        let end = json!({"total": 2, "pages": [{"details":"small"}]});
        assert_eq!(limit_evidence(end, 1024, 1)["truncated"], false);
    }
}
