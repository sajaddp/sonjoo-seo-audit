//! Projections of recorded reports for local, shareable downloads.

use super::{agent, array, category_name, rule_name, s, severity, status, suggested_fix};
use crate::explorer::{self, InventoryQuery};
use anyhow::Result;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    sync::LazyLock,
};
use tempfile::NamedTempFile;

pub(crate) mod pdf;
pub(crate) mod xlsx;

pub(crate) enum ExportInventory<'a> {
    Omit,
    All,
    Filtered {
        selection: &'a InventoryQuery<'a>,
        filters: &'a [(String, String)],
    },
}

pub(crate) struct ExportReport {
    /// Audit identity, scope, coverage, category scores and ranked fixes, without raw options.
    pub header: Value,
    /// A scope and coverage summary and the public inventory columns, in display order.
    pub inventory: Option<Inventory>,
    pub issue: Option<ExportIssue>,
}

pub(crate) struct ExportIssue {
    pub summary: Value,
    /// Whether the recorded evidence contains exact page results, samples, or no page data.
    pub coverage: &'static str,
    /// Distinct recorded URLs before redaction. More than one result can describe one URL.
    pub affected_urls: usize,
    pub evidence_rows: usize,
    advisory: bool,
    fallback_url: Option<String>,
    rows: NamedTempFile,
}

impl ExportIssue {
    pub(crate) fn advisory(&self) -> bool {
        self.advisory
    }

    pub(crate) fn for_each_row(&self, mut visit: impl FnMut(&Value) -> Result<()>) -> Result<()> {
        let mut reader = BufReader::new(self.rows.reopen()?);
        let mut line = Vec::new();
        let mut lease = crate::resource::MemoryBudget::reader().acquire("export issue", 0)?;
        while reader.read_until(b'\n', &mut line)? > 0 {
            lease.cover_json(&line)?;
            let mut row: Value = serde_json::from_slice(&line)?;
            if (row["advisory"] == true) == self.advisory {
                if let Some(url) = self
                    .fallback_url
                    .as_ref()
                    .filter(|_| row["pageUrl"].is_null())
                {
                    row["pageUrl"] = json!(url);
                }
                visit(&row)?;
            }
            line.clear();
        }
        Ok(())
    }
}

impl ExportReport {
    pub(crate) fn read(
        reader: impl Read,
        rule: Option<&str>,
        inventory: ExportInventory<'_>,
    ) -> Result<Self> {
        let mut issue = rule.map(IssueRows::new).transpose()?;
        let (projection, source) = agent::read_export(
            reader,
            !matches!(inventory, ExportInventory::Omit),
            matches!(inventory, ExportInventory::Filtered { .. }),
            rule.is_some(),
            &mut |row| match issue.as_mut() {
                Some(issue) => issue.record(row),
                None => Ok(()),
            },
        )?;
        Self::project(&projection, inventory, issue, source.as_ref())
    }

    pub(crate) fn spooled(
        report: &crate::engine::SpooledAudit,
        rule: Option<&str>,
        inventory: ExportInventory<'_>,
        source: Option<&explorer::Source<'_>>,
    ) -> Result<Self> {
        let mut header = report.header.clone();
        header["reportSummary"] = report.report_summary.clone();
        if header["extras"]["fixValidation"].is_object() {
            header["extras"]["hasFixValidation"] = json!(true);
        }
        let mut issue = rule.map(IssueRows::new).transpose()?;
        if let Some(issue) = issue.as_mut() {
            for index in 0..array(&header, "categoryResults").len() {
                let mut rows = report.rows(index)?;
                while let Some(mut row) = rows.next_compact()? {
                    if row["ruleId"] == issue.id {
                        let mut admission =
                            crate::resource::OwnedDocument::new(report.budget.clone());
                        if crate::peers::has_list(&row["details"])
                            && (row["advisory"] == true || adverse(&row, status(&row)))
                        {
                            report.admit_row(&mut row, &mut admission)?;
                        }
                        issue.record(&row)?;
                    }
                }
            }
        }
        Self::project(&header, inventory, issue, source)
    }

    #[cfg(test)]
    pub(crate) fn from_value(
        result: &Value,
        rule: Option<&str>,
        inventory: ExportInventory<'_>,
    ) -> Result<Self> {
        let result = result
            .get("result")
            .filter(|report| report["categoryResults"].is_array())
            .unwrap_or(result);
        let mut issue = rule.map(IssueRows::new).transpose()?;
        let mut report = pick(
            result,
            &[
                "url",
                "timestamp",
                "overallScore",
                "overallScoreExact",
                "scoringVersion",
                "scoreHeadlineAvailable",
                "scoringRulesSelected",
                "crawledPages",
                "completionState",
                "coverage",
                "ruleCoverage",
                "reportSummary",
                "scoreCap",
                "scoreReliability",
                "scoringImpact",
                "run",
                "page",
            ],
        );
        let categories = array(result, "categoryResults");
        report["categoryResults"] = Value::Array(
            categories
                .iter()
                .map(|cat| pick(cat, CATEGORY_FIELDS))
                .collect(),
        );
        if !matches!(inventory, ExportInventory::Omit) {
            let index = &result["extras"]["crawlIndex"];
            if index["rows"].is_array() {
                report["extras"]["crawlIndex"] = pick(index, &["scope", "coverage"]);
            }
        } else if let Some(scope) = result.pointer("/extras/crawlIndex/scope") {
            report["extras"]["crawlIndex"]["scope"] = scope.clone();
        }
        if result["extras"]["fixValidation"].is_object() {
            report["extras"]["hasFixValidation"] = json!(true);
        }
        if !matches!(inventory, ExportInventory::Filtered { .. }) {
            let mut summary = super::summary::ReportSummary::default();
            let mut coverage = super::summary::RuleCoverage::new(crate::engine::rule_count(), None);
            let need_summary = !report["reportSummary"]["fixQueue"].is_array();
            let need_coverage = !report["ruleCoverage"].is_object();
            let mut aggregated = report["coverage"]["detail"] == "aggregated";
            for (index, category) in categories.iter().enumerate() {
                for row in array(category, "results") {
                    aggregated |= row["samplePages"].is_array();
                    if need_summary && !aggregated {
                        summary.record_optional_url(index, row, result["url"].as_str());
                    }
                    if need_coverage && !aggregated {
                        coverage.record(row);
                    }
                    if let Some(issue) = &mut issue {
                        issue.record(row)?;
                    }
                }
            }
            if aggregated {
                report["coverage"]["detail"] = json!("aggregated");
            }
            if need_summary && !aggregated {
                report["reportSummary"] = summary
                    .try_finish(&report, |index| array(&categories[index], "results").len())?;
            }
            if need_coverage && !aggregated {
                report["ruleCoverage"] = coverage.finish();
            }
        }
        let source = explorer::Source::borrowed(&result["extras"]["crawlIndex"]);
        Self::project(&report, inventory, issue, source.as_ref())
    }

    fn project(
        result: &Value,
        scope: ExportInventory<'_>,
        issue: Option<IssueRows<'_>>,
        source: Option<&explorer::Source<'_>>,
    ) -> Result<Self> {
        let crawl = &result["extras"]["crawlIndex"];
        let mut redactions = Redactions::default();
        let mode = crawl["scope"]["mode"]
            .as_str()
            .filter(|mode| matches!(*mode, "linked" | "list"))
            .or_else(|| {
                if result["run"]["crawl"] == true {
                    Some(
                        if result["run"]["effectiveOptions"]["seedUrls"]
                            .as_array()
                            .is_some_and(|seeds| !seeds.is_empty())
                        {
                            "list"
                        } else {
                            "linked"
                        },
                    )
                } else if result["run"]["crawl"] == false {
                    Some("single")
                } else {
                    None
                }
            });
        let mut header = pick(
            result,
            &[
                "url",
                "timestamp",
                "overallScore",
                "overallScoreExact",
                "scoreHeadlineAvailable",
                "crawledPages",
                "completionState",
                "ruleCoverage",
                "reportSummary",
                "scoreCap",
                "scoreReliability",
            ],
        );
        header["scoringVersion"] = json!(super::scoring_version(result));
        if let Some(selected) = super::scoring_rules_selected(result) {
            header["scoringRulesSelected"] = json!(selected);
        }
        header["categoryResults"] = Value::Array(
            array(result, "categoryResults")
                .iter()
                .map(|cat| {
                    let mut category = pick(cat, CATEGORY_FIELDS);
                    if category["categoryName"].as_str().is_none_or(str::is_empty) {
                        category["categoryName"] = json!(category_name(s(cat, "categoryId")));
                    }
                    category
                })
                .collect(),
        );
        header["coverage"] = coverage(&result["coverage"]);
        header["scope"] = json!({
            "kind":if issue.is_some() { "issue" } else if matches!(scope, ExportInventory::Filtered { .. }) { "inventory" } else { "report" },
            "mode":mode,"pageLimit":result["run"]["maxPages"],"rendered":result["run"]["measureCwv"],
        });
        if result["extras"]["hasFixValidation"] == true {
            header["scope"]["fixValidation"] = json!(true);
        }
        if let ExportInventory::Filtered { filters, .. } = &scope {
            let mut applied = Map::new();
            for (key, value) in *filters {
                if FILTER_FIELDS.contains(&key.as_str()) {
                    applied.entry(key.clone()).or_insert_with(|| json!(value));
                }
            }
            applied.retain(|_, value| value != "");
            header["scope"]["filters"] = Value::Object(applied);
        }
        header = redactions.value(&header);
        let inventory = match (scope, source) {
            (ExportInventory::Omit, _) => None,
            (ExportInventory::Filtered { selection, .. }, Some(source)) => {
                Some(project_inventory(source, selection, &mut redactions)?)
            }
            (ExportInventory::All, Some(source)) => Some(project_inventory(
                source,
                &InventoryQuery::parse(|_| None)?,
                &mut redactions,
            )?),
            (ExportInventory::All, None)
                if mode == Some("single") && result["page"].is_object() =>
            {
                let page = json!({"rows":[single_page(result)],"scope":{"entry":result["url"],"mode":"single"},
                    "coverage":{"attempted":1,"measured":1}});
                Some(project_inventory(
                    &explorer::Source::borrowed(&page).unwrap(),
                    &InventoryQuery::parse(|_| None)?,
                    &mut redactions,
                )?)
            }
            _ => None,
        };
        let issue = issue
            .map(|issue| issue.finish(result, mode, &mut redactions))
            .transpose()?
            .flatten();
        header["redactedFields"] = json!(redactions.count);
        Ok(Self {
            header,
            inventory,
            issue,
        })
    }
}

const CATEGORY_FIELDS: &[&str] = &[
    "categoryId",
    "categoryName",
    "score",
    "scoreExact",
    "scoreState",
    "scoreCoverage",
    "outcomes",
    "passCount",
    "failCount",
    "warnCount",
    "advisoryCount",
    "notMeasuredCount",
];

const FILTER_FIELDS: &[&str] = &[
    "q",
    "status",
    "statusClass",
    "indexability",
    "canonical",
    "canonicalState",
    "path",
    "source",
    "orphans",
    "measurement",
    "contentType",
    "titleState",
    "descriptionState",
    "h1State",
    "maxDepth",
    "minInlinks",
    "sort",
    "order",
    "direction",
];

fn pick(source: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|&key| source.get(key).map(|value| (key.to_owned(), value.clone())))
            .collect(),
    )
}

fn coverage(source: &Value) -> Value {
    let mut coverage = pick(
        source,
        &[
            "attempted",
            "measured",
            "failed",
            "notFetched",
            "rateLimited",
            "detail",
            "sitemapComplete",
            "mobile",
        ],
    );
    if source["browser"].is_object() {
        coverage["browser"] = pick(
            &source["browser"],
            &["state", "attempted", "measured", "notice"],
        );
    }
    let discovery = &source["discovery"];
    if discovery.is_object() {
        let counts = &["eligible", "measured", "unmeasured"];
        coverage["discovery"] = pick(discovery, counts);
        coverage["discovery"]["bySource"] = json!({
            "sitemap":pick(&discovery["bySource"]["sitemap"], counts),
            "javascript":pick(&discovery["bySource"]["javascript"], counts),
        });
        coverage["discovery"]["sitemap"] = pick(
            &discovery["sitemap"],
            &["enabled", "complete", "documentsAttempted"],
        );
        coverage["discovery"]["javascript"] = pick(
            &discovery["javascript"],
            &[
                "enabled",
                "pagesEligible",
                "pagesRendered",
                "pagesUnmeasured",
            ],
        );
    }
    coverage
}

pub(crate) fn inventory_columns() -> impl Iterator<Item = &'static str> {
    explorer::columns(true)
}

pub(crate) struct Inventory {
    meta: Value,
    rows: explorer::Selected,
}

#[cfg(test)]
impl Inventory {
    fn fixture(mut value: Value) -> Self {
        let query = InventoryQuery::parse(|_| None).unwrap();
        let mut rows =
            explorer::Selected::new(&query, crate::resource::MemoryBudget::reader()).unwrap();
        for row in array(&value, "rows") {
            rows.push(&query, row, row).unwrap();
        }
        value["rows"].take();
        Self { meta: value, rows }
    }
    pub(crate) fn snapshot(&self) -> Value {
        let mut result = self.meta.clone();
        let mut items = Vec::new();
        self.rows
            .visit(|_, row| {
                items.push(row.clone());
                Ok(())
            })
            .unwrap();
        result["rows"] = Value::Array(items);
        result
    }
}
fn project_inventory(
    source: &explorer::Source<'_>,
    selection: &InventoryQuery<'_>,
    redactions: &mut Redactions,
) -> Result<Inventory> {
    let mut rows = explorer::Selected::new(selection, source.budget())?;
    let mut total = 0;
    source.visit("rows", |row| {
        total += 1;
        if !selection.matches(row) {
            return Ok(());
        }
        let mut projection = Map::new();
        for key in inventory_columns() {
            if key == "measurement" {
                projection.insert(key.into(), json!(explorer::measurement(row)));
            } else if let Some(value) = row.get(key) {
                projection.insert(key.into(), redactions.value(value));
            }
        }
        if let Some(extractions) = row["customExtraction"].as_array() {
            let projected = extractions
                .iter()
                .map(|entry| {
                    let mut entry = pick(
                        entry,
                        &["name", "source", "status", "values", "truncated", "message"],
                    );
                    if entry["name"].as_str().is_some_and(sensitive_key)
                        && let Some(values) = entry["values"].as_array_mut()
                    {
                        redactions.count += values.len();
                        values.fill(json!("[redacted]"));
                    }
                    redactions.value(&entry)
                })
                .collect();
            projection.insert("customExtraction".into(), Value::Array(projected));
        }
        rows.push(selection, row, &Value::Object(projection))
    })?;
    let meta = json!({
        "total":total,"selected":rows.count,
        "scope":redactions.value(&pick(&source.header["scope"], &["entry", "mode"])),
        "coverage":coverage(&source.header["coverage"]),
    });
    Ok(Inventory { meta, rows })
}

fn single_page(result: &Value) -> Value {
    let page = &result["page"];
    let headings = array(page, "headings");
    let h1 = headings
        .iter()
        .filter(|heading| heading["level"] == 1)
        .collect::<Vec<_>>();
    json!({
        "url":result["url"],"finalStatus":page["responseStatus"],"finalUrl":page["documentUrl"],
        "canonical":page["canonical"],"title":page["title"],"metaDescription":page["description"],
        "h1":h1.first().map(|heading| &heading["text"]),
        "h1Count":(page["headings"].is_array() && headings.len() < 60).then_some(h1.len()),
        "wordCount":page["metrics"]["wordCount"],"internalOutlinkCount":page["metrics"]["internalLinks"],
        "externalOutlinkCount":page["metrics"]["externalLinks"],"measurement":"measured",
        "customExtraction":page["customExtraction"],
    })
}

struct IssueRows<'a> {
    id: &'a str,
    rows: BufWriter<NamedTempFile>,
    scored: EvidenceRows,
    advisory: EvidenceRows,
}

#[derive(Default)]
struct EvidenceRows {
    urls: crate::resource::Distinct,
    distinct: usize,
    row_count: usize,
    summary: Option<Value>,
    missing_urls: bool,
    has_samples: bool,
    redactions: Redactions,
}

impl<'a> IssueRows<'a> {
    fn new(id: &'a str) -> Result<Self> {
        Ok(Self {
            id,
            rows: BufWriter::new(NamedTempFile::new()?),
            scored: EvidenceRows::default(),
            advisory: EvidenceRows::default(),
        })
    }

    fn record(&mut self, row: &Value) -> Result<()> {
        if row["ruleId"] != self.id {
            return Ok(());
        }
        let rule_name = row["ruleName"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| {
                let known = rule_name(self.id);
                if known.is_empty() { self.id } else { known }
            });
        let outcome = status(row);
        let advisory = row["advisory"] == true;
        let evidence = if advisory {
            &mut self.advisory
        } else {
            &mut self.scored
        };
        if evidence
            .summary
            .as_ref()
            .is_none_or(|summary| severity(outcome) < severity(s(summary, "status")))
        {
            evidence.summary = Some(json!({
                "ruleId":self.id,"ruleName":rule_name,"status":outcome,
                "scoringRole":row["scoringRole"],
                "evidence":row["message"],"recommendation":finding_recommendation(row, self.id, rule_name, advisory),
                "affectedUrls":row["affectedPages"],"classification":row["classification"],
            }));
        }
        if let Some(scope) = super::summary::target_scope(row) {
            scope.apply(evidence.summary.as_mut().expect("recorded summary"));
        }
        if !advisory && !adverse(row, outcome) {
            return Ok(());
        }
        let url = row["details"]["pageUrl"].as_str();
        self.add_row(row, url, rule_name, advisory)?;
        if let Some(samples) = row["samplePages"].as_array() {
            (if advisory {
                &mut self.advisory
            } else {
                &mut self.scored
            })
            .has_samples = true;
            for sample in samples {
                let sample_url = sample["pageUrl"].as_str();
                let sample_advisory = sample["advisory"].as_bool().unwrap_or(advisory);
                let sample_outcome = if sample_advisory {
                    s(sample, "status")
                } else {
                    status(sample)
                };
                let repeated_example = sample_url == url
                    && sample_outcome == outcome
                    && sample_advisory == advisory
                    && (!advisory
                        || sample["reason"].is_null()
                        || sample["reason"] == row["reason"])
                    && (!advisory || sample["score"].is_null() || sample["score"] == row["score"])
                    && (!advisory
                        || sample["weight"].is_null()
                        || sample["weight"] == row["weight"])
                    && sample["message"] == row["message"]
                    && (sample["details"].is_null() || sample["details"] == row["details"]);
                if (sample_advisory || sample_url.is_some() && adverse(sample, sample_outcome))
                    && !repeated_example
                {
                    (if sample_advisory {
                        &mut self.advisory
                    } else {
                        &mut self.scored
                    })
                    .has_samples = true;
                    self.add_row(sample, sample_url, rule_name, sample_advisory)?;
                }
            }
        }
        Ok(())
    }

    fn add_row(
        &mut self,
        row: &Value,
        url: Option<&str>,
        rule_name: &str,
        advisory: bool,
    ) -> Result<()> {
        let evidence = if advisory {
            &mut self.advisory
        } else {
            &mut self.scored
        };
        let url = url.filter(|url| !url.is_empty());
        if let Some(url) = url {
            evidence.distinct += usize::from(evidence.urls.insert(0, 0, None, url)?);
        } else {
            evidence.missing_urls = true;
        }
        let outcome = if advisory {
            s(row, "status")
        } else {
            status(row)
        };
        let mut projected = json!({
            "pageUrl":url,"status":outcome,"score":row["score"],"message":row["message"],
            "details":row["details"],"recommendation":finding_recommendation(row, self.id, rule_name, advisory),
        });
        if row["scoringRole"].is_string() {
            projected["scoringRole"] = row["scoringRole"].clone();
        }
        if advisory {
            projected["advisory"] = json!(true);
            projected["reason"] = row["reason"].clone();
            projected["weight"] = row["weight"].clone();
        }
        let projected = evidence.redactions.value(&projected);
        serde_json::to_writer(&mut self.rows, &projected)?;
        self.rows.write_all(b"\n")?;
        evidence.row_count += 1;
        Ok(())
    }

    fn finish(
        mut self,
        result: &Value,
        mode: Option<&str>,
        redactions: &mut Redactions,
    ) -> Result<Option<ExportIssue>> {
        let stored_fix = super::summary::repair_queue(&result["reportSummary"])
            .unwrap_or_default()
            .iter()
            .find(|fix| fix["ruleId"] == self.id);
        // A recorded scored issue takes precedence for a rule with mixed historical rows.
        let advisory =
            stored_fix.is_none() && self.scored.row_count == 0 && self.advisory.summary.is_some();
        let evidence = if advisory {
            &mut self.advisory
        } else {
            &mut self.scored
        };
        let observation = evidence.summary.take();
        let summary_only = observation.is_none();
        let Some(mut summary) = stored_fix.cloned().or_else(|| observation.clone()) else {
            return Ok(None);
        };
        let historical = result["coverage"]["detail"] == "aggregated" || evidence.has_samples;
        let exact_single =
            mode == Some("single") || (mode.is_none() && result["crawledPages"] == 1);
        let fallback_url = if evidence.missing_urls && exact_single && !historical {
            result["url"].as_str().filter(|url| !url.is_empty())
        } else {
            None
        };
        if let Some(url) = fallback_url {
            evidence.distinct += usize::from(evidence.urls.insert(0, 0, None, url)?);
        }
        let legacy_affected = observation
            .as_ref()
            .and_then(|row| row["affectedUrls"].as_u64());
        if let Some(targets) = observation
            .as_ref()
            .filter(|row| row["targetScope"] == "site")
        {
            for key in ["targetScope", "affectedUrls", "checkedUrls"] {
                summary[key] = targets[key].clone();
            }
        } else if let Some(count) = legacy_affected.filter(|_| historical) {
            summary["affectedUrls"] = json!(count);
        } else if !historical && !summary_only || summary["affectedUrls"].is_null() {
            summary["affectedUrls"] = json!(evidence.distinct);
        }
        let coverage =
            if historical || summary_only || evidence.missing_urls && fallback_url.is_none() {
                if evidence.distinct == 0 && (!advisory || evidence.row_count == 0) {
                    "unavailable"
                } else {
                    "samples"
                }
            } else {
                "per-page"
            };
        redactions.count += evidence.redactions.count;
        Ok(Some(ExportIssue {
            summary: redactions.value(&summary),
            coverage,
            affected_urls: evidence.distinct,
            evidence_rows: evidence.row_count,
            advisory,
            fallback_url: fallback_url.map(|url| redactions.text(url)),
            rows: self.rows.into_inner()?,
        }))
    }
}

fn finding_recommendation(row: &Value, rule: &str, name: &str, advisory: bool) -> String {
    if advisory {
        ["recommendation", "suggestion"]
            .into_iter()
            .map(|field| s(&row["details"], field))
            .find(|guidance| !guidance.trim().is_empty())
            .unwrap_or_default()
            .to_owned()
    } else {
        suggested_fix(row, rule, name)
    }
}

fn adverse(row: &Value, outcome: &str) -> bool {
    matches!(outcome, "fail" | "warn")
        && row["advisory"] != true
        && row["scoringRole"]
            .as_str()
            .is_none_or(|role| matches!(role, "measured" | "diagnostic"))
}

#[derive(Default)]
struct Redactions {
    count: usize,
}

impl Redactions {
    fn value(&mut self, value: &Value) -> Value {
        match value {
            Value::String(value) => self.text(value).into(),
            Value::Array(values) => {
                Value::Array(values.iter().map(|value| self.value(value)).collect())
            }
            Value::Object(object) => {
                let sensitive_pair = ["header", "name", "key"].into_iter().any(|key| {
                    object
                        .get(key)
                        .and_then(Value::as_str)
                        .is_some_and(sensitive_key)
                });
                let mut projected = Map::with_capacity(object.len());
                let mut collisions = HashMap::new();
                for (key, value) in object {
                    let value = if sensitive_key(key) || sensitive_pair && key == "value" {
                        self.count += usize::from(!value.is_null());
                        if value.is_null() {
                            Value::Null
                        } else {
                            json!("[redacted]")
                        }
                    } else {
                        self.value(value)
                    };
                    let name = self.text(key);
                    if projected.contains_key(&name) {
                        // Distinct recorded URLs can become identical after masking their credentials.
                        let index = collisions.entry(name.clone()).or_insert(1);
                        loop {
                            *index += 1;
                            let candidate = format!("{name} (record {index})");
                            if !projected.contains_key(&candidate)
                                && !object.contains_key(&candidate)
                            {
                                projected.insert(candidate, value);
                                break;
                            }
                        }
                    } else {
                        projected.insert(name, value);
                    }
                }
                Value::Object(projected)
            }
            value => value.clone(),
        }
    }

    fn text(&mut self, value: &str) -> String {
        static URLS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"(?i)(?:https?://|//)[^\s"'<>]+"#).unwrap());
        static PARAMETER: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"(^|[?#]|&(?:amp;)?)([\w%+.-]+)=([^\s"'<>&#]*)"#).unwrap()
        });
        static HEADER: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?i)\b((?:proxy-)?authorization|set-cookie|cookie|x-api-key):[ \t]*[^\r\n]+",
            )
            .unwrap()
        });
        let urls = URLS.replace_all(value, |parts: &regex::Captures<'_>| {
            let url = &parts[0];
            let authority_start = url.find("//").map_or(0, |position| position + 2);
            let end = url[authority_start..]
                .find(['/', '?', '#'])
                .map_or(url.len(), |position| authority_start + position);
            if let Some(position) = url[authority_start..end].rfind('@') {
                self.count += 1;
                format!(
                    "{}{}",
                    &url[..authority_start],
                    &url[authority_start + position + 1..]
                )
            } else {
                url.to_owned()
            }
        });
        let parameters = PARAMETER.replace_all(&urls, |parts: &regex::Captures<'_>| {
            let key = url::form_urlencoded::parse(parts[2].as_bytes())
                .next()
                .map(|(key, _)| key);
            if key.as_deref().is_some_and(|key| {
                sensitive_key(key)
                    || matches!(
                        key.to_ascii_lowercase().as_str(),
                        "email" | "otp" | "verification_code"
                    )
            }) {
                self.count += 1;
                format!("{}{}=[redacted]", &parts[1], &parts[2])
            } else {
                parts[0].to_owned()
            }
        });
        HEADER
            .replace_all(&parameters, |parts: &regex::Captures<'_>| {
                self.count += 1;
                format!("{}: [redacted]", &parts[1])
            })
            .into_owned()
    }
}

fn sensitive_key(key: &str) -> bool {
    let key = key
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|byte| byte.to_ascii_lowercase() as char)
        .collect::<String>();
    matches!(
        key.as_str(),
        "authorization"
            | "proxyauthorization"
            | "cookie"
            | "setcookie"
            | "cookies"
            | "password"
            | "passwd"
            | "credential"
            | "credentials"
            | "apikey"
            | "xapikey"
            | "secret"
            | "clientsecret"
            | "token"
            | "authtoken"
            | "accesstoken"
            | "refreshtoken"
            | "idtoken"
            | "sessionid"
            | "sessiontoken"
            | "session"
            | "jwt"
            | "signature"
            | "sig"
            | "keypairid"
            | "awsaccesskeyid"
            | "xamzsignature"
            | "xamzcredential"
            | "xamzsecuritytoken"
            | "xgoogsignature"
            | "xgoogcredential"
            | "xgoogsecuritytoken"
            | "csrf"
            | "xsrf"
            | "rawhtml"
            | "html"
            | "body"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_urls_are_masked_in_values_and_keys_without_losing_evidence() {
        let input = json!({
            "path":"/asset?sig=azure-private&X-Goog-Signature=google-private&amp;X-Amz-Security-Token=aws-private",
            "query":"token=search-private",
            "resources": {
                "https://example.test/asset?token=first-private": 200,
                "https://example.test/asset?token=second-private": 403,
            }
        });
        let output = Redactions::default().value(&input);
        assert!(!output.to_string().contains("-private"));
        assert_eq!(
            output["path"],
            "/asset?sig=[redacted]&X-Goog-Signature=[redacted]&amp;X-Amz-Security-Token=[redacted]"
        );
        assert_eq!(
            output["resources"]["https://example.test/asset?token=[redacted]"],
            200
        );
        assert_eq!(
            output["resources"]["https://example.test/asset?token=[redacted] (record 2)"],
            403
        );
    }

    #[test]
    fn inventory_reuses_raw_filtering_before_sanitizing_selected_values() {
        let report = json!({
            "url":"https://demo.test/", "timestamp":"2026-11-30T12:00:00Z", "overallScore":87,
            "run":{"crawl":true,"maxPages":10,"effectiveConfig":{"password":"never-export-config"}},
            "categoryResults":[{"categoryId":"core","score":87,"results":[]}],
            "coverage":{"attempted":3,"measured":2,"notFetched":1},
            "extras":{"crawlIndex":{
                "scope":{"entry":"https://demo.test/","mode":"list","seeds":["https://private-seed.test/"]},
                "coverage":{"attempted":3,"measured":2},
                "rows":[
                    {"url":"https://demo.test/a?id=1&token=secret-a","status":200,"wordCount":8,"title":"=SUM(A1:A5)"},
                    {"url":"https://demo.test/b?id=2&token=secret-b","status":200,"wordCount":9},
                    {"url":"https://demo.test/c?id=3","status":null,"measurement":"not-fetched"},
                ],
                "details":{"https://demo.test/":{"private":"never-export-graph"}},
            }},
        });
        let filters = vec![
            ("q".into(), "/a?id=1&token=secret-a".into()),
            ("offset".into(), "10".into()),
        ];
        let selection = InventoryQuery::parse(|name| {
            filters
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value): &(String, String)| value.as_str())
        })
        .unwrap();
        let filtered = || ExportInventory::Filtered {
            selection: &selection,
            filters: &filters,
        };
        let exported = ExportReport::read(
            serde_json::to_vec(&report).unwrap().as_slice(),
            None,
            filtered(),
        )
        .unwrap();
        let in_memory = ExportReport::from_value(&report, None, filtered()).unwrap();
        assert_eq!(exported.header, in_memory.header);
        assert_eq!(
            exported.inventory.as_ref().map(Inventory::snapshot),
            in_memory.inventory.as_ref().map(Inventory::snapshot)
        );
        assert_eq!(exported.header["scope"]["mode"], "list");
        assert_eq!(exported.header["scope"]["kind"], "inventory");
        assert!(exported.header["scope"]["filters"]["offset"].is_null());
        assert_eq!(
            exported.header["scope"]["filters"]["q"],
            "/a?id=1&token=[redacted]"
        );
        let inventory = exported.inventory.unwrap().snapshot();
        assert_eq!(inventory["total"], 3);
        assert_eq!(inventory["selected"], 1);
        assert_eq!(
            inventory["rows"][0]["url"],
            "https://demo.test/a?id=1&token=[redacted]"
        );
        assert_eq!(inventory["rows"][0]["title"], "=SUM(A1:A5)");
        let combined = format!("{} {inventory}", exported.header);
        for secret in [
            "secret-a",
            "secret-b",
            "never-export-config",
            "never-export-graph",
            "private-seed",
        ] {
            assert!(
                !combined.contains(secret),
                "{secret} was included in export data"
            );
        }
        let pdf = ExportReport::read(
            serde_json::to_vec(&report).unwrap().as_slice(),
            None,
            ExportInventory::Omit,
        )
        .unwrap();
        assert_eq!(pdf.header["scope"]["mode"], "list");
        assert!(pdf.inventory.is_none());
    }

    #[test]
    fn exact_issue_exports_every_recorded_row_without_overwriting_duplicate_urls() {
        let rule = "core-title-present";
        let result = |i| {
            json!({"ruleId":rule,"status":"fail","score":0,"weight":1,
            "message":format!("Finding {i}: https://user:private@example.test/a?token=hidden"),
            "details":{"pageUrl":format!("https://example.test/a/{i}"),"value":i,
                       "recommendation":format!("Fix page {i}"),"authorization":"private-info"}})
        };
        let mut rows = (0..10_000).map(result).collect::<Vec<_>>();
        let mut duplicate = result(9_999);
        duplicate["details"]["value"] = json!("Second recorded observation");
        rows.push(duplicate);
        rows.push(json!({"ruleId":rule,"status":"fail","weight":0,"details":{"pageUrl":"https://example.test/zero-weight"}}));
        rows.push(json!({"ruleId":rule,"status":"fail","advisory":true,"details":{"pageUrl":"https://example.test/advisory"}}));
        rows.push(json!({"ruleId":rule,"status":"warn","overridden":{"priority":"ignore"},"details":{"pageUrl":"https://example.test/ignored"}}));
        let report = json!({"url":"https://example.test/","run":{"crawl":true},"coverage":{"detail":"per-page"},
         "categoryResults":[{"categoryId":"core","results":rows}]});
        let bytes = serde_json::to_vec(&json!({"result":report})).unwrap();
        let export =
            ExportReport::read(bytes.as_slice(), Some(rule), ExportInventory::Omit).unwrap();
        let issue = export.issue.unwrap();
        assert_eq!(issue.summary["affectedUrls"], 10_001);
        assert_eq!(issue.affected_urls, 10_001);
        assert_eq!(issue.evidence_rows, 10_002);
        assert_eq!(issue.coverage, "per-page");
        let mut count = 0;
        issue
            .for_each_row(|row| {
                if count == 0 {
                    assert_eq!(row["pageUrl"], "https://example.test/a/0");
                    assert_eq!(
                        row["message"],
                        "Finding 0: https://example.test/a?token=[redacted]"
                    );
                    assert_eq!(row["details"]["authorization"], "[redacted]");
                    assert_eq!(row["recommendation"], "Fix page 0");
                }
                if count == 10_000 {
                    assert_eq!(row["pageUrl"], "https://example.test/a/9999");
                    assert_eq!(row["details"]["value"], "Second recorded observation");
                }
                if count == 10_001 {
                    assert_eq!(row["pageUrl"], "https://example.test/ignored");
                }
                count += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(count, 10_002);
        assert!(export.header["redactedFields"].as_u64().unwrap() > 0);
        assert!(!export.header.to_string().contains("private-info"));
    }

    #[test]
    fn legacy_issue_samples_are_never_claimed_to_be_complete() {
        let report = json!({ "url":"https://example.test/", "coverage":{"detail":"aggregated"},
            "crawledPages":10, "categoryResults":[{"categoryId":"core","results":[
                {"ruleId":"core-title-present","status":"fail","message":"Missing title","affectedPages":7,
                "details":{"pageUrl":"https://example.test/a","found":false},"samplePages":[
                    {"pageUrl":"https://example.test/a","status":"fail","message":"Missing title"},
                    {"pageUrl":"https://example.test/a","status":"fail","message":"Missing title","details":{"title":"Distinct archived observation"}},
                    {"pageUrl":"https://example.test/b","status":"warn","message":"Title warning"},
                    {"pageUrl":"https://example.test/c","status":"pass","message":"Has a title"},
                ]},
                {"ruleId":"core-description-present","status":"pass","message":"Has description"},
            ]}]
        });
        let export =
            |rule| ExportReport::from_value(&report, Some(rule), ExportInventory::Omit).unwrap();
        let issue = export("core-title-present").issue.unwrap();
        assert_eq!(issue.coverage, "samples");
        assert_eq!(issue.summary["affectedUrls"], 7);
        assert_eq!(issue.affected_urls, 2);
        assert_eq!(issue.evidence_rows, 3);
        let mut distinct = false;
        issue
            .for_each_row(|row| {
                distinct |= row["details"]["title"] == "Distinct archived observation";
                Ok(())
            })
            .unwrap();
        assert!(distinct);
        assert!(export("not-in-the-report").issue.is_none());
        let no_issues = export("core-description-present").issue.unwrap();
        assert_eq!(no_issues.evidence_rows, 0);
        assert_eq!(no_issues.summary["status"], "pass");
    }

    pub(super) const ADVISORY_RULE: &str = "geo-llms-txt";

    pub(super) fn advisory_fixture() -> Value {
        json!({
            "url":"https://example.test/","run":{"crawl":true,"scoringVersion":9},
            "coverage":{"detail":"per-page"},"overallScore":null,"crawledPages":3,
            "categoryResults":[{"categoryId":"geo","score":null,"results":[
                {"ruleId":ADVISORY_RULE,"status":"pass","advisory":true,"weight":0,
                    "message":"Markdown H1 detected","details":{"pageUrl":"https://example.test/first"}},
                {"ruleId":ADVISORY_RULE,"status":"warn","advisory":true,"weight":0,
                    "message":"Reference returned an HTML fallback",
                    "details":{"pageUrl":"https://example.test/second","suggestion":"Review the referenced URL."}},
                {"ruleId":ADVISORY_RULE,"status":"not-measured","advisory":true,"weight":0,
                    "message":"No file observed","reason":"not-applicable",
                    "details":{"pageUrl":"https://example.test/third","state":"html-fallback"}},
                {"ruleId":ADVISORY_RULE,"status":"fail","advisory":true,"weight":0,
                    "message":"Another observation for the same URL",
                    "details":{"pageUrl":"https://example.test/second","authorization":"private-fixture-value","note":"<details>"}}
            ]}]
        })
    }

    #[test]
    fn professional_headers_retain_unavailable_scored_scope() {
        let mut result = advisory_fixture();
        result["run"]["scoringRulesSelected"] = json!(true);
        result["categoryResults"]
            .as_array_mut()
            .unwrap()
            .push(json!({"categoryId":"core","score":null,"results":[]}));
        let mut replayed = result.clone();
        replayed["scoringRulesSelected"] = replayed["run"]
            .as_object_mut()
            .unwrap()
            .remove("scoringRulesSelected")
            .unwrap();
        for result in [&result, &replayed] {
            let bytes = serde_json::to_vec(result).unwrap();
            for export in [
                ExportReport::read(bytes.as_slice(), None, ExportInventory::Omit),
                ExportReport::from_value(result, None, ExportInventory::Omit),
            ] {
                let header = export.unwrap().header;
                assert_eq!(header["scoringRulesSelected"], true);
                assert_eq!(super::super::score_label(&header), "Unavailable");
            }
        }
    }

    #[test]
    fn advisory_exports_keep_all_recorded_outcomes_with_reasons_and_guidance() {
        let result = advisory_fixture();
        let bytes = serde_json::to_vec(&result).unwrap();
        for export in [
            ExportReport::read(bytes.as_slice(), Some(ADVISORY_RULE), ExportInventory::Omit),
            ExportReport::from_value(&result, Some(ADVISORY_RULE), ExportInventory::Omit),
        ] {
            let issue = export.unwrap().issue.unwrap();
            assert!(issue.advisory());
            assert_eq!(issue.summary["recommendation"], "");
            assert_eq!(issue.affected_urls, 3);
            assert_eq!(issue.evidence_rows, 4);
            assert_eq!(issue.coverage, "per-page");
            let mut rows = Vec::new();
            issue
                .for_each_row(|row| {
                    rows.push(row.clone());
                    Ok(())
                })
                .unwrap();
            assert_eq!(
                rows.iter().map(|row| s(row, "status")).collect::<Vec<_>>(),
                ["pass", "warn", "not-measured", "fail"]
            );
            assert!(rows.iter().all(|row| row["advisory"] == true
                && row["score"].is_null()
                && row["weight"] == 0));
            assert_eq!(rows[0]["recommendation"], "");
            assert_eq!(rows[1]["recommendation"], "Review the referenced URL.");
            assert_eq!(rows[2]["reason"], "not-applicable");
            assert_eq!(rows[2]["details"]["state"], "html-fallback");
            assert_eq!(rows[3]["details"]["authorization"], "[redacted]");
            assert_eq!(rows[1]["pageUrl"], rows[3]["pageUrl"]);
        }
    }

    #[test]
    fn legacy_advisory_samples_keep_positive_and_unmeasured_evidence() {
        let report = json!({"url":"https://example.test/","crawledPages":10,
        "categoryResults":[{"categoryId":"geo","results":[
            {"ruleId":ADVISORY_RULE,"status":"warn","advisory":true,
                "message":"Broken reference","details":{"pageUrl":"https://example.test/first"},
                "samplePages":[
                    {"pageUrl":"https://example.test/first","status":"warn","message":"Broken reference"},
                    {"pageUrl":"https://example.test/second","status":"pass","weight":0,"message":"File observed"},
                    {"pageUrl":"https://example.test/third","status":"not-measured","reason":"not-applicable"},
                ]}
        ]}]});
        let issue = ExportReport::from_value(&report, Some(ADVISORY_RULE), ExportInventory::Omit)
            .unwrap()
            .issue
            .unwrap();
        assert!(issue.advisory());
        assert_eq!(issue.coverage, "samples");
        assert_eq!(issue.evidence_rows, 3);
        let mut statuses = Vec::new();
        issue
            .for_each_row(|row| {
                assert_eq!(row["advisory"], true);
                statuses.push(s(row, "status").to_owned());
                Ok(())
            })
            .unwrap();
        assert_eq!(statuses, ["warn", "pass", "not-measured"]);
    }
}
