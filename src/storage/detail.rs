//! Saved audit detail and comparison projections. Consume findings in their
//! recorded order and retain only the public per-rule aggregates.
use super::rank;
use crate::reports::{Deferred, download};
use crate::{crawl_store::DiscardJson, engine, reports::summary};
use anyhow::Result;
use rusqlite::{Connection, Statement, params};
use serde::{
    Deserializer,
    de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, fmt, io::Read};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Projection {
    Dashboard,
    Comparison,
}

#[derive(Default)]
struct Rules {
    order: Vec<String>,
    groups: HashMap<String, Rule>,
    // Intern each source once per category, not once per check.
    sources: HashMap<String, usize>,
}

#[derive(Default)]
struct Rule {
    total: usize,
    measured: usize,
    affected: usize,
    targets: Option<summary::TargetScope>,
    failed: usize,
    warned: usize,
    by_source: Vec<u8>,
    incomplete: bool,
    worst_rank: u8,
    worst: Value,
    samples: Vec<(u8, Value)>,
}

impl Rules {
    fn record(&mut self, id: &str, row: &Value, projection: Projection) {
        self.collect(id, row, projection, None);
    }

    fn collect(
        &mut self,
        id: &str,
        row: &Value,
        projection: Projection,
        mut retained: Option<&mut crate::resource::OwnedDocument>,
    ) -> bool {
        // The dashboard projection is optional. Fall back to the full archive if
        // a peer message is abbreviated or its representatives cannot be retained.
        if retained.is_some() && crate::peers::evidence::message(&row["details"]).is_some() {
            return false;
        }
        let mut reserve = || {
            retained
                .as_mut()
                .is_none_or(|lease| serde_json::to_writer(lease, row).is_ok())
        };
        let rule = match self.groups.get_mut(id) {
            Some(rule) => rule,
            None => {
                self.order.push(id.to_owned());
                self.groups.entry(id.to_owned()).or_default()
            }
        };
        // A diagnostic can be unscored and still retain a literal failure in
        // the evidence sample. Keep its recorded status separate from coverage.
        let status = &row["status"];
        let status_rank = rank(status.as_str().unwrap_or(""));
        if rule.total == 0
            || status_rank > rule.worst_rank
            || (status_rank == rule.worst_rank
                && row["scoringRole"] == "measured"
                && rule.worst["scoringRole"] != "measured")
        {
            if !reserve() {
                return false;
            }
            rule.worst = match projection {
                Projection::Dashboard => row.clone(),
                Projection::Comparison => {
                    json!({"ruleId":id,"status":status,"message":row["message"],"advisory":row["advisory"],
                        "scoringRole":row["scoringRole"]})
                }
            };
            rule.worst_rank = status_rank;
        }
        let measured = if row["scoringRole"].as_str().is_none() {
            status != "not-measured" && (row["weight"] != 0 || row["advisory"] == true)
        } else {
            matches!(status.as_str(), Some("pass" | "warn" | "fail"))
        };
        summary::TargetScope::record(&mut rule.targets, row);
        if row.get("samplePages").is_some() || row.get("affectedPages").is_some() {
            rule.incomplete = true;
        } else if let Some(url) = row["details"]["pageUrl"].as_str().filter(|s| !s.is_empty()) {
            let index = match self.sources.get(url) {
                Some(index) => *index,
                None => {
                    let index = self.sources.len();
                    self.sources.insert(url.to_owned(), index);
                    index
                }
            };
            if rule.by_source.len() <= index {
                rule.by_source.resize(index + 1, 0);
            }
            let state = if !measured
                || matches!(
                    row["scoringRole"].as_str(),
                    Some("not-applicable" | "unmeasured" | "unknown-applicability")
                ) {
                1
            } else {
                1 + status_rank
            };
            rule.by_source[index] = rule.by_source[index].max(state);
        } else {
            rule.incomplete = true;
        }
        rule.total += 1;
        rule.measured += usize::from(measured);
        rule.affected += usize::from(measured && status != "pass");
        rule.failed += usize::from(measured && status == "fail");
        rule.warned += usize::from(measured && status == "warn");
        if projection == Projection::Comparison {
            return true;
        }
        // Insert after equal severities to preserve the original stable sort.
        let position = rule
            .samples
            .partition_point(|(rank, _)| *rank >= status_rank);
        if position < 5 {
            if !reserve() {
                return false;
            }
            let details = &row["details"];
            let mut sample = json!({
                "pageUrl":details["pageUrl"],"status":status,"message":row["message"],
            });
            for key in ["scoringRole", "reason"] {
                if let Some(value) = row[key].as_str() {
                    sample[key] = json!(value);
                }
            }
            if ["pageType", "access", "direct"]
                .iter()
                .any(|key| details.get(key).is_some())
            {
                sample["details"] = details.clone();
            }
            if row["advisory"] == true {
                sample["advisory"] = json!(true);
            }
            if rule.samples.len() == 5 {
                rule.samples.pop();
            }
            rule.samples.insert(position, (status_rank, sample));
        }
        true
    }

    fn finish_sources(&mut self) {
        self.sources = HashMap::new();
        for rule in self.groups.values_mut() {
            if !rule.incomplete && rule.targets.is_none() {
                let count = |min| rule.by_source.iter().filter(|&&state| state >= min).count();
                rule.worst["pageReach"] =
                    json!({"total":count(1),"measured":count(2),"affected":count(3)});
            }
            rule.by_source = Vec::new();
        }
    }

    fn finish(mut self, projection: Projection) -> Vec<Value> {
        self.order
            .into_iter()
            .map(|id| {
                let rule = self.groups.remove(&id).expect("rule was recorded");
                let mut worst = rule.worst;
                worst["ruleName"] = json!(
                    engine::rule_definition(&id).map_or(id.as_str(), |rule| rule.name.as_str())
                );
                if let Some(scope) = rule.targets {
                    scope.apply(&mut worst);
                    worst["affectedPages"] = json!(scope.affected);
                    worst["measuredPages"] = json!(scope.checked);
                    worst["totalPages"] = json!(rule.total);
                    worst["notMeasured"] = json!(rule.measured == 0);
                    if projection == Projection::Dashboard {
                        // Pages repeating a site check are not examples of affected targets.
                        worst["samplePages"] = json!([]);
                    }
                    return worst;
                }
                if projection == Projection::Comparison {
                    worst["totalPages"] = json!(rule.total);
                    worst["affectedPages"] = json!(rule.affected);
                    worst["notMeasured"] = json!(rule.measured == 0);
                    return worst;
                }
                if worst["scoringRole"].is_null() {
                    worst["weight"] = json!(if rule.measured == 0 || worst["advisory"] == true {
                        0
                    } else {
                        1
                    });
                }
                worst["totalPages"] = json!(rule.total);
                worst["measuredPages"] = json!(rule.measured);
                worst["affectedPages"] = json!(rule.affected);
                worst["failedPages"] = json!(rule.failed);
                worst["warningPages"] = json!(rule.warned);
                worst["notMeasured"] = json!(rule.measured == 0);
                worst["samplePages"] =
                    Value::Array(rule.samples.into_iter().map(|(_, row)| row).collect());
                worst
            })
            .collect()
    }
}

fn finish_category(category: &mut Value, rules: Rules, projection: Projection) {
    let mut rules = rules;
    if !rules.sources.is_empty() {
        rules.finish_sources();
    }
    category["results"] = Value::Array(rules.finish(projection));
    category.as_object_mut().unwrap().remove("advisoryCount");
}

fn finish_dashboard(raw: &mut Value) {
    let (health, coverage) = crate::reports::assessment(raw);
    raw["auditHealth"] = json!(health);
    raw["auditCoverage"] = json!(coverage);
    let impacts = crate::reports::scoring_impacts(raw).clone();
    for row in raw["categoryResults"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .flat_map(|category| category["results"].as_array_mut().into_iter().flatten())
    {
        let points = if row["scoringRole"]
            .as_str()
            .is_none_or(|role| role == "measured")
        {
            row["ruleId"]
                .as_str()
                .and_then(|id| impacts[id].as_f64())
                .or_else(|| row["points"].as_f64())
        } else {
            None
        };
        row["priority"] = json!(crate::reports::finding_priority(row, &impacts));
        row["points"] = json!(points);
    }
}

fn mark_aggregated(raw: &mut Value) {
    if raw["coverage"]["detail"] == "aggregated" {
        for row in raw["categoryResults"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .flat_map(|category| category["results"].as_array_mut().into_iter().flatten())
        {
            if let Some(fields) = row.as_object_mut() {
                fields.remove("pageReach");
            }
        }
    }
    raw["coverage"]["detail"] = json!("aggregated");
}

pub(super) fn aggregate(raw: &mut Value) {
    let categories = raw["categoryResults"].as_array_mut().unwrap();
    for category in categories {
        let mut rules = Rules::default();
        for row in category["results"].as_array().unwrap() {
            rules.record(row["ruleId"].as_str().unwrap(), row, Projection::Dashboard);
        }
        finish_category(category, rules, Projection::Dashboard);
    }
    finish_dashboard(raw);
    mark_aggregated(raw);
}

pub(super) struct DashboardIndex {
    groups: Vec<Rules>,
    summary: summary::ReportSummary,
    retained: crate::resource::OwnedDocument,
}

impl DashboardIndex {
    pub(super) fn new(report: &engine::SpooledAudit) -> Self {
        Self {
            groups: (0..report.header["categoryResults"].as_array().unwrap().len())
                .map(|_| Rules::default())
                .collect(),
            summary: Default::default(),
            retained: crate::resource::OwnedDocument::new(report.budget.clone()),
        }
    }

    pub(super) fn record(&mut self, index: usize, id: &str, row: &Value) -> bool {
        if index > 0 && !self.groups[index - 1].sources.is_empty() {
            self.groups[index - 1].finish_sources();
        }
        if !self.groups[index].collect(id, row, Projection::Dashboard, Some(&mut self.retained)) {
            return false;
        }
        self.summary.record_optional_url(index, row, None);
        true
    }
}

pub(super) fn spooled(
    report: &engine::SpooledAudit,
    deferred: &mut Deferred,
    mut indexed: Option<&mut DashboardIndex>,
) -> Result<Value> {
    let fields = report.header.as_object().expect("spooled audit header");
    let mut raw = Value::Object(
        fields
            .iter()
            .map(|(key, value)| {
                let projected = if let ("extras", Some(extras)) = (key.as_str(), value.as_object())
                {
                    Value::Object(
                        extras
                            .iter()
                            .map(|(name, item)| {
                                let item = if name == "crawlIndex" {
                                    crawl_index(item)
                                } else {
                                    item.clone()
                                };
                                (name.clone(), item)
                            })
                            .collect(),
                    )
                } else {
                    value.clone()
                };
                (key.clone(), projected)
            })
            .collect(),
    );
    // Replace the known large slots even for a non-staged, inline value.
    // The response writer only follows ranges in these schema positions.
    if let Some(value) = raw.get_mut("gate") {
        *value = deferred.capture(|out| {
            if report.staged_gate {
                serde_json::to_writer(out, &report.lists.section(value, "failedCiRules"))?;
            } else {
                serde_json::to_writer(out, value)?;
            }
            Ok(())
        })?;
    }
    if let Some(value) = raw["extras"].get_mut("custom") {
        *value = deferred.capture(|out| {
            if value.is_object() {
                serde_json::to_writer(out, &report.lists.section(value, "extractions"))?;
            } else {
                serde_json::to_writer(out, value)?;
            }
            Ok(())
        })?;
    }
    if let Some(covered) = &report.covered {
        raw["coverage"]["pages"] =
            deferred.capture(|out| Ok(serde_json::to_writer(out, covered)?))?;
    } else if let Some(value) = raw["coverage"].get_mut("pages") {
        *value = deferred.capture(|out| Ok(serde_json::to_writer(out, value)?))?;
    }
    if let Some(scores) = &report.scores {
        raw["extras"]["linkScores"] =
            deferred.capture(|out| Ok(serde_json::to_writer(out, scores)?))?;
    } else if let Some(value) = raw["extras"].get_mut("linkScores") {
        *value = deferred.capture(|out| Ok(serde_json::to_writer(out, value)?))?;
    }
    if !raw["reportSummary"]["fixQueue"].is_array() {
        raw["reportSummary"] = if let Some(cache) = &mut indexed {
            std::mem::take(&mut cache.summary).try_finish(&raw, |index| report.row_count(index))?
        } else {
            report.report_summary.clone()
        };
    }
    let categories = raw["categoryResults"]
        .as_array_mut()
        .expect("spooled audit categories");
    for (index, category) in categories.iter_mut().enumerate() {
        let rules = if let Some(cache) = &mut indexed {
            std::mem::take(&mut cache.groups[index])
        } else {
            let mut rules = Rules::default();
            let mut rows = report.rows(index)?;
            while let Some(row) = rows.next_compact()? {
                let id = row["ruleId"].as_str().expect("spooled rule ID");
                rules.record(id, &row, Projection::Dashboard);
            }
            rules
        };
        finish_category(category, rules, Projection::Dashboard);
        for row in category["results"].as_array_mut().unwrap() {
            let lists = report
                .peers
                .as_deref()
                .map_or(crate::peers::Lists::Inline, crate::peers::Lists::Live);
            defer_lists(deferred, row, lists)?;
            for sample in row["samplePages"].as_array_mut().into_iter().flatten() {
                defer_lists(deferred, sample, lists)?;
            }
        }
    }
    finish_dashboard(&mut raw);
    mark_aggregated(&mut raw);
    Ok(raw)
}

fn defer_lists(
    deferred: &mut Deferred,
    row: &mut Value,
    lists: crate::peers::Lists<'_>,
) -> Result<()> {
    let Some(details) = row.get_mut("details") else {
        return Ok(());
    };
    for (field, value) in details.as_object_mut().into_iter().flatten() {
        if Deferred::external(field) {
            *value = deferred.capture(|out| {
                if crate::peers::LIST_FIELDS.contains(&field.as_str())
                    && value.get("_sonjooList").is_some()
                {
                    serde_json::to_writer(out, &crate::peers::Urls(value, lists))?;
                } else {
                    serde_json::to_writer(out, value)?;
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

pub(super) struct StoredDetail {
    pub(super) raw: Value,
    pub(super) finding_count: usize,
}

/// Exact sets for comparing coverage. SQLite's temporary database is private
/// to the comparison and spills past its bounded page cache.
pub(super) fn coverage_database() -> Result<Connection> {
    let db = crate::resource::temporary_database()?;
    db.execute_batch(
        "PRAGMA journal_mode=OFF;
         CREATE TABLE coverage_pages (
           side INTEGER NOT NULL, url TEXT NOT NULL, PRIMARY KEY (side, url)
         ) WITHOUT ROWID;",
    )?;
    Ok(db)
}

pub(super) struct CoveragePages<'db> {
    db: &'db Connection,
    insert: Statement<'db>,
    side: i64,
    count: Option<usize>,
}

impl<'db> CoveragePages<'db> {
    pub(super) fn new(db: &'db Connection, side: i64) -> Result<Self> {
        Ok(Self {
            db,
            side,
            count: None,
            insert: db.prepare("INSERT OR IGNORE INTO coverage_pages(side,url) VALUES (?1,?2)")?,
        })
    }

    fn reset(&mut self, array: bool) -> Result<()> {
        self.db
            .execute("DELETE FROM coverage_pages WHERE side=?1", [self.side])?;
        self.count = array.then_some(0);
        Ok(())
    }

    fn push(&mut self, url: Option<&str>) -> Result<()> {
        if let (Some(count), Some(url)) = (&mut self.count, url) {
            *count += self.insert.execute(params![self.side, url])?;
        } else {
            self.count = None;
        }
        Ok(())
    }

    pub(super) fn count(&self) -> Option<usize> {
        self.count
    }
}

pub(super) fn page_sets_differ(
    db: &Connection,
    current: Option<usize>,
    previous: Option<usize>,
) -> Result<bool> {
    let Some((current, previous)) = current.zip(previous) else {
        return Ok(false);
    };
    if current != previous {
        return Ok(true);
    }
    // Both sets have the same size, so one exact containment check suffices.
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM coverage_pages AS current WHERE current.side=0
         AND NOT EXISTS(SELECT 1 FROM coverage_pages AS previous
                        WHERE previous.side=1 AND previous.url=current.url))",
        [],
        |row| row.get(0),
    )?)
}

pub(super) fn read(
    input: impl Read,
    projection: Projection,
    pages: Option<&mut CoveragePages<'_>>,
) -> Result<StoredDetail> {
    read_with_fields(input, projection, pages, None)
}

pub(super) fn read_with_fields<'a>(
    input: impl Read,
    projection: Projection,
    pages: Option<&'a mut CoveragePages<'_>>,
    deferred: Option<&'a mut Deferred>,
) -> Result<StoredDetail> {
    let mut scan = Scan::new(projection, engine::rule_count(), pages);
    scan.deferred = deferred;
    let mut parser = serde_json::Deserializer::from_reader(crate::resource::json::input(input));
    let mut raw = Seed {
        scan: &mut scan,
        part: Part::Report,
    }
    .deserialize(&mut parser)?;
    parser.end()?;
    let finding_count = scan.counts.iter().sum();
    if projection == Projection::Dashboard {
        if !raw["ruleCoverage"].is_object() {
            raw["ruleCoverage"] = scan.coverage.finish();
        }
        if !raw["reportSummary"]["fixQueue"].is_array() {
            raw["reportSummary"] = scan.summary.try_finish(&raw, |index| scan.counts[index])?;
        }
    }
    let categories = raw["categoryResults"]
        .as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("Audit categories are missing"))?;
    for (category, rules) in categories.iter_mut().zip(scan.rules) {
        finish_category(category, rules, projection);
    }
    if projection == Projection::Dashboard {
        finish_dashboard(&mut raw);
    }
    mark_aggregated(&mut raw);
    Ok(StoredDetail { raw, finding_count })
}

struct Scan<'a, 'db> {
    deferred: Option<&'a mut Deferred>,
    projection: Projection,
    rules: Vec<Rules>,
    counts: Vec<usize>,
    coverage: summary::RuleCoverage,
    summary: summary::ReportSummary,
    pages: Option<&'a mut CoveragePages<'db>>,
}

impl<'a, 'db> Scan<'a, 'db> {
    fn new(
        projection: Projection,
        catalog_size: usize,
        pages: Option<&'a mut CoveragePages<'db>>,
    ) -> Self {
        Self {
            projection,
            deferred: None,
            rules: Vec::new(),
            counts: Vec::new(),
            coverage: summary::RuleCoverage::new(catalog_size, None),
            summary: summary::ReportSummary::default(),
            pages,
        }
    }
}

#[derive(Clone, Copy)]
enum Part {
    Report,
    Categories,
    Category,
    Rows,
    Extras,
    CrawlIndex,
    Coverage,
    CoveredPages,
}

struct Seed<'s, 'a, 'db> {
    scan: &'s mut Scan<'a, 'db>,
    part: Part,
}

impl<'de> DeserializeSeed<'de> for Seed<'_, '_, '_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        match self.part {
            Part::Categories | Part::Rows => deserializer.deserialize_seq(self),
            Part::Extras | Part::CrawlIndex | Part::Coverage | Part::CoveredPages => {
                deserializer.deserialize_any(self)
            }
            _ => deserializer.deserialize_map(self),
        }
    }
}

impl<'de> Visitor<'de> for Seed<'_, '_, '_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a stored audit")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let mut fields = Map::new();
        let mut header = crate::resource::json::Record::default();
        while let Some(key) = map.next_key::<String>()? {
            if let Some(deferred) = self.scan.deferred.as_deref_mut()
                && matches!(
                    (self.part, key.as_str()),
                    (Part::Report, "gate")
                        | (Part::Extras, "linkScores" | "custom")
                        | (Part::Coverage, "pages")
                )
            {
                fields.insert(key, download::defer_field(deferred, &mut map)?);
                continue;
            }
            let part = match (self.part, key.as_str()) {
                (Part::Report, "categoryResults") => Some(Part::Categories),
                (Part::Category, "results") => Some(Part::Rows),
                (Part::Report, "extras") if self.scan.projection == Projection::Dashboard => {
                    Some(Part::Extras)
                }
                (Part::Extras, "crawlIndex") => Some(Part::CrawlIndex),
                (Part::Report, "coverage")
                    if self.scan.projection == Projection::Comparison
                        || self.scan.deferred.is_some() =>
                {
                    Some(Part::Coverage)
                }
                (Part::Coverage, "pages") if self.scan.pages.is_some() => Some(Part::CoveredPages),
                _ => None,
            };
            if let Some(part) = part {
                if matches!(part, Part::Coverage | Part::CoveredPages)
                    && let Some(pages) = &mut self.scan.pages
                {
                    pages.reset(false).map_err(M::Error::custom)?;
                }
                if matches!(part, Part::Categories | Part::Rows) && fields.contains_key(&key) {
                    return Err(M::Error::custom("Duplicate results in stored audit"));
                }
                fields.insert(
                    key,
                    map.next_value_seed(Seed {
                        scan: self.scan,
                        part,
                    })?,
                );
            } else if match self.part {
                Part::CrawlIndex => matches!(key.as_str(), "scope" | "coverage"),
                Part::Coverage => {
                    self.scan.projection == Projection::Dashboard
                        || matches!(key.as_str(), "measured" | "detail")
                }
                Part::CoveredPages => false,
                Part::Report if self.scan.projection == Projection::Comparison => {
                    matches!(
                        key.as_str(),
                        "run"
                            | "coverage"
                            | "scoreReliability"
                            | "scoringCategoryWeights"
                            | "scoringVersion"
                    )
                }
                _ => true,
            } {
                fields.insert(key, map.next_value_seed(&mut header)?);
            } else {
                map.next_value::<DiscardJson>()?;
            }
        }
        let raw = Value::Object(fields);
        Ok(if matches!(self.part, Part::CrawlIndex) {
            crawl_index(&raw)
        } else {
            raw
        })
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut input: S) -> Result<Value, S::Error> {
        match self.part {
            Part::Categories => {
                let mut categories = Vec::new();
                while let Some(category) = input.next_element_seed(Seed {
                    scan: self.scan,
                    part: Part::Category,
                })? {
                    if category.get("results").is_none() {
                        return Err(S::Error::custom("Audit category results are missing"));
                    }
                    categories.push(category);
                }
                Ok(Value::Array(categories))
            }
            Part::Rows => {
                let index = self.scan.rules.len();
                let mut rules = Rules::default();
                let mut count = 0;
                let mut record = crate::resource::json::Record::default();
                while let Some(row) = if self.scan.deferred.is_some()
                    || self.scan.projection == Projection::Comparison
                {
                    download::read_row(
                        &mut input,
                        false,
                        self.scan.deferred.as_deref_mut(),
                        &mut record,
                    )?
                } else {
                    record.next(&mut input)?
                } {
                    let id = row["ruleId"]
                        .as_str()
                        .ok_or_else(|| S::Error::custom("Stored rule ID is missing"))?;
                    rules.record(id, &row, self.scan.projection);
                    if self.scan.projection == Projection::Dashboard {
                        self.scan.coverage.record(&row);
                        // Attribution is finished after the root URL is read.
                        self.scan.summary.record_optional_url(index, &row, None);
                    }
                    count += 1;
                }
                rules.finish_sources();
                self.scan.rules.push(rules);
                self.scan.counts.push(count);
                Ok(Value::Array(Vec::new()))
            }
            Part::CoveredPages => {
                let pages = self.scan.pages.as_mut().expect("comparison coverage sets");
                pages.reset(true).map_err(S::Error::custom)?;
                let mut record = crate::resource::json::Record::default();
                while let Some(url) = record.next(&mut input)? {
                    pages.push(url.as_str()).map_err(S::Error::custom)?;
                }
                Ok(Value::Null)
            }
            Part::Coverage => {
                while input.next_element::<DiscardJson>()?.is_some() {}
                Ok(Value::Null)
            }
            _ => Err(S::Error::custom("Invalid stored audit layout")),
        }
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(if matches!(self.part, Part::CrawlIndex) {
            crawl_index(&Value::Null)
        } else {
            Value::Null
        })
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Value, E> {
        if matches!(self.part, Part::Coverage | Part::CoveredPages) {
            return Ok(Value::Null);
        }
        Err(E::custom("Invalid stored audit layout"))
    }

    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Value, E> {
        self.visit_bool(false)
    }

    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Value, E> {
        self.visit_bool(false)
    }

    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Value, E> {
        self.visit_bool(false)
    }

    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Value, E> {
        self.visit_bool(false)
    }
}

fn crawl_index(index: &Value) -> Value {
    json!({"available":true,"coverage":index["coverage"],"scope":{"mode":index["scope"]["mode"]}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::detail;

    #[test]
    fn dashboard_keeps_reasons_paired_with_their_own_page() {
        let mut rules = Rules::default();
        for (role, reason) in [
            ("unmeasured", "could-not-verify"),
            ("not-applicable", "needs-crawl"),
        ] {
            let row = json!({"status":"not-measured","scoringRole":role,"reason":reason,
                "message":reason,"details":{"pageUrl":format!("https://example.test/{role}")}});
            rules.record("schema-entity-conflict", &row, Projection::Dashboard);
        }
        let result = rules.finish(Projection::Dashboard);
        assert_eq!(result[0]["reason"], "could-not-verify");
        assert_eq!(result[0]["samplePages"][0]["scoringRole"], "unmeasured");
        assert_eq!(result[0]["samplePages"][1]["reason"], "needs-crawl");
    }

    #[test]
    fn dashboard_keeps_site_targets_separate_from_page_samples() {
        let mut rules = Rules::default();
        let id = "crawl-sitemap-non-200";
        for page in 0..9 {
            let row = json!({"ruleId":id,"status":"fail","details":{
                "pageUrl":format!("https://example.test/{page}"),"checkedCount":9,
                "clientErrorCount":1,"serverErrorCount":0,"redirectCount":0}});
            rules.record(id, &row, Projection::Dashboard);
        }
        let result = rules.finish(Projection::Dashboard);
        assert_eq!(result[0]["affectedUrls"], 1);
        assert_eq!(result[0]["checkedUrls"], 9);
        assert_eq!(result[0]["samplePages"], json!([]));
    }

    #[test]
    fn rejects_ambiguous_results_and_invalid_extras() {
        for raw in [
            r#"{"categoryResults":[],"categoryResults":[]}"#,
            r#"{"categoryResults":[{"results":[],"results":[]}]}"#,
            r#"{"categoryResults":[],"extras":[]}"#,
            r#"{"categoryResults":[],"extras":{"crawlIndex":true}}"#,
        ] {
            assert!(read(raw.as_bytes(), Projection::Dashboard, None).is_err());
        }
    }

    #[test]
    fn discarded_comparison_fields_keep_full_json_validation() {
        for field in [
            br#"{"key":"\uD800"}"#.as_slice(),
            br#"{"\uD800":"value"}"#,
            br#"[1e999]"#,
            b"[\"\xff\"]",
        ] {
            let mut raw = br#"{"categoryResults":[],"ignored":"#.to_vec();
            raw.extend_from_slice(field);
            raw.push(b'}');
            assert!(serde_json::from_slice::<Value>(&raw).is_err());
            assert!(read(raw.as_slice(), Projection::Comparison, None).is_err());
        }
    }

    #[test]
    fn reach_uses_distinct_measured_sources_and_rejects_samples() {
        let mut data = json!({"categoryResults":[{"results":[
            {"ruleId":"a","status":"pass","details":{"pageUrl":"one"}},
            {"ruleId":"a","status":"warn","details":{"pageUrl":"two"}},
            {"ruleId":"a","status":"pass","details":{"pageUrl":"one"}},
            {"ruleId":"a","status":"pass","scoringRole":"unmeasured","details":{"pageUrl":"three"}},
            {"ruleId":"b","status":"fail","affectedPages":50,"details":{"pageUrl":"one"}},
            {"ruleId":"c","status":"warn","samplePages":[{"pageUrl":"one"}]},
            {"ruleId":"d","status":"fail","details":{}}
        ]}]});
        let mut sample = data.clone();
        sample["coverage"]["detail"] = json!("aggregated");
        let archive = serde_json::to_vec(&sample).unwrap();
        for projection in [Projection::Comparison, Projection::Dashboard] {
            let loaded = read(archive.as_slice(), projection, None).unwrap();
            assert!(
                loaded.raw["categoryResults"][0]["results"][0]
                    .get("pageReach")
                    .is_none()
            );
        }
        aggregate(&mut data);
        let rows = data["categoryResults"][0]["results"].as_array().unwrap();
        assert_eq!(
            rows[0]["pageReach"],
            json!({"total":3,"measured":2,"affected":1})
        );
        assert!(rows[1..].iter().all(|row| row.get("pageReach").is_none()));
    }

    #[test]
    fn stored_projection_preserves_early_ties_weight_rules_and_late_report_url() {
        let own = "https://example.test/a";
        let peer = "https://example.test/b";
        let raw = json!({
            "categoryResults": [{
                "categoryId":"core","score":43,"passCount":1,"warnCount":1,"failCount":3,
                "results":[
                    {"ruleId":"core-title-present","status":"warn","message":"first warning",
                        "details":{"pageUrl":own}},
                    {"ruleId":"custom-first","status":"not-measured","weight":0,
                        "reason":"z-reason","message":"unmeasured"},
                    {"ruleId":"core-title-present","status":"fail","message":"first failure",
                        "details":{"pageUrl":peer,"pageType":"measured","precise":0.123456}},
                    {"ruleId":"core-title-present","status":"fail","message":"second failure",
                        "details":{"unrelated":"preserve in the raw saved result"}},
                    {"ruleId":"core-title-present","status":"fail","weight":0,
                        "message":"third failure without score","details":{"pageUrl":own}},
                    {"ruleId":"custom-first","status":"not-measured","weight":0,
                        "reason":"a-reason","message":"do not replace first"},
                    {"ruleId":"core-title-present","status":"pass","message":"first passing check"},
                    {"ruleId":"core-title-present","status":"pass","message":"outside sample"}
                ]
            }],
            "extras":{"crawlIndex":{"rows":[{"url":own}],"links":[{"targetUrl":peer}],
                "coverage":{"measured":2},"scope":{"mode":"linked"}}, "custom": {"active":true}},
            "run":{"scoringVersion":9},
            "url":own
        });
        let stream = serde_json::to_vec(&raw).unwrap();
        let aggregate = read(stream.as_slice(), Projection::Dashboard, None).unwrap();
        assert_eq!(aggregate.finding_count, 8);
        let expected = detail(raw, Value::Null);
        assert_eq!(aggregate.raw, expected["result"]);
        let rule = &aggregate.raw["categoryResults"][0]["results"][0];
        let messages: Vec<_> = rule["samplePages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sample| sample["message"].as_str().unwrap())
            .collect();
        assert_eq!(
            messages,
            [
                "first failure",
                "second failure",
                "third failure without score",
                "first warning",
                "first passing check"
            ]
        );
        assert_eq!(rule["message"], "first failure");
        assert_eq!(rule["measuredPages"], 5);
        assert_eq!(rule["affectedPages"], 3);
        assert_eq!(rule["samplePages"][0]["details"]["pageType"], "measured");
        assert_eq!(
            aggregate.raw["categoryResults"][0]["results"][1]["reason"],
            "z-reason"
        );
        assert_eq!(
            aggregate.raw["reportSummary"]["fixQueue"][0]["affectedUrls"],
            2
        );
    }

    #[test]
    fn historical_coverage_uses_exact_sets_and_legacy_array_validity() {
        let mut db = coverage_database().unwrap();
        let tx = db.transaction().unwrap();
        let mut a = CoveragePages::new(&tx, 0).unwrap();
        let mut b = CoveragePages::new(&tx, 1).unwrap();
        let load = |pages: &[Value], into: &mut CoveragePages<'_>| {
            let raw = json!({
                "categoryResults":[],
                "coverage":{"pages":pages,"measured":2},
                "run":{"scoringVersion":9}
            });
            let body = serde_json::to_vec(&raw).unwrap();
            let projected = read(body.as_slice(), Projection::Comparison, Some(into)).unwrap();
            assert!(projected.raw["coverage"]["pages"].is_null());
            assert_eq!(projected.raw["coverage"]["measured"], 2);
        };
        load(
            &[
                json!("https://example.test/a"),
                json!("https://example.test/界"),
            ],
            &mut a,
        );
        load(
            &[
                json!("https://example.test/界"),
                json!("https://example.test/a"),
                json!("https://example.test/界"),
            ],
            &mut b,
        );
        assert!(!page_sets_differ(&tx, a.count(), b.count()).unwrap());
        load(
            &[
                json!("https://example.test/界"),
                json!("https://example.test/b"),
            ],
            &mut b,
        );
        assert!(page_sets_differ(&tx, a.count(), b.count()).unwrap());
        load(&[json!("https://example.test/界"), json!(null)], &mut b);
        assert!(!page_sets_differ(&tx, a.count(), b.count()).unwrap());
        assert_eq!(b.count(), None);
    }
}
