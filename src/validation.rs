//! Recheck recorded issues using the normal audit engine and a fixed baseline.
pub(crate) mod compare;
pub(crate) mod plan;

use crate::resource::OwnedDocument;
use crate::storage::Store;
use plan::{Plan, Scope};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Target {
    pub rule_id: Option<String>,
    pub url: Option<String>,
}

pub(crate) enum PrepareError {
    Missing,
    Unavailable(String),
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for PrepareError {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error)
    }
}

pub(crate) struct Prepared {
    _retained: OwnedDocument,
    pub baseline_id: String,
    baseline: Value,
    pub plan: Plan,
}

impl Prepared {
    pub(crate) fn prepare(
        store: &Store,
        id: &str,
        target: &Target,
        execute: bool,
    ) -> Result<Self, PrepareError> {
        if target.rule_id.is_none() && target.url.is_none() {
            return Err(PrepareError::Unavailable(
                "Choose a rule or an affected URL from this report.".into(),
            ));
        }
        let Some(mut baseline) = store.validation_record(id)? else {
            return Err(PrepareError::Missing);
        };
        if baseline.source.as_deref() == Some("mcp") {
            return Err(PrepareError::Unavailable(
                "The original MCP network policy is not available in this report. Run a dashboard audit to establish a validation baseline.".into(),
            ));
        }
        if !baseline.exact {
            return Err(PrepareError::Unavailable(
                "This report does not retain exact rule evidence for each page. Run a fresh audit to establish a validation baseline.".into(),
            ));
        }
        let rules: Vec<_> = target.rule_id.as_deref().into_iter().collect();
        let mut evidence = store.validation_evidence(
            &mut baseline.retained,
            baseline.number,
            &rules,
            target.url.as_deref(),
        )?;
        let config = baseline.config.unwrap_or_else(|| {
            if matches!(baseline.source.as_deref(), Some("dashboard" | "schedule")) {
                crate::config::default_config()
            } else {
                Value::Null
            }
        });
        let mut plan = plan::build(
            &baseline.report,
            target.rule_id.as_deref(),
            target.url.as_deref(),
            &evidence,
            &config,
        )
        .map_err(|error| PrepareError::Unavailable(error.to_string()))?;
        if execute
            && plan.scope == Scope::SiteCrawl
            && !baseline.report["coverage"]["pages"].is_array()
        {
            let (coverage, crawl) = store.archived_validation_coverage(id)?;
            serde_json::to_writer(&mut baseline.retained, &(&coverage, &crawl))
                .map_err(anyhow::Error::from)?;
            baseline.report["coverage"] = coverage;
            baseline.report["extras"]["crawl"] = crawl;
        }
        if execute && plan.scope == Scope::SiteCrawl && target.url.is_some() {
            let peers: Vec<_> = plan
                .rule_ids
                .iter()
                .map(String::as_str)
                .filter(|rule| plan::requires_site(rule))
                .collect();
            if !peers.is_empty() {
                evidence.retain(|row| {
                    row["ruleId"]
                        .as_str()
                        .is_none_or(|rule| !peers.contains(&rule))
                });
                evidence.extend(store.validation_evidence(
                    &mut baseline.retained,
                    baseline.number,
                    &peers,
                    None,
                )?);
            }
        }
        let current_engine = concat!("rust-", env!("CARGO_PKG_VERSION"));
        plan.baseline_comparable &= baseline.engine_version.as_deref() == Some(current_engine);
        baseline.report["categoryResults"] = json!([{}]);
        baseline.report["categoryResults"][0]["results"] = Value::Array(evidence);
        Ok(Self {
            _retained: baseline.retained,
            baseline_id: id.into(),
            baseline: baseline.report,
            plan,
        })
    }

    pub(crate) fn finish(&self, report: &mut crate::engine::SpooledAudit) -> anyhow::Result<()> {
        // The comparator only needs the selected rules and document identity.
        // Keep graph edges, scores, unrelated findings and peer cohorts on disk.
        let mut retained = OwnedDocument::new(report.budget.clone());
        let mut current = report.header.clone();
        if report.covered.is_some() {
            let mut pages = Vec::new();
            report.visit_covered_pages(|url| {
                serde_json::to_writer(&mut retained, &[url])?;
                pages.push(Value::String(url.into()));
                Ok(())
            })?;
            current["coverage"]["pages"] = Value::Array(pages);
        }
        if let Some(index) = &report.inventory {
            let mut pages = Vec::new();
            let mut lease = report.budget.acquire("validation page", 0)?;
            index.visit("rows", |_, raw| {
                lease.cover_json(raw.as_bytes())?;
                let row: Value = serde_json::from_str(raw)?;
                let page = json!({
                    "url":row["url"], "finalUrl":row["finalUrl"],
                    "status":row["status"], "finalStatus":row["finalStatus"]
                });
                serde_json::to_writer(&mut retained, &page)?;
                pages.push(page);
                Ok(())
            })?;
            current["extras"]["crawlIndex"]["rows"] = Value::Array(pages);
        }
        for (index, category) in current["categoryResults"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mut selected = Vec::new();
            let mut rows = report.rows(index)?;
            while let Some(row) = rows.next_compact()? {
                if self.plan.rule_ids.iter().any(|id| row["ruleId"] == *id) {
                    serde_json::to_writer(&mut retained, &row)?;
                    selected.push(row);
                }
            }
            category["results"] = Value::Array(selected);
        }
        let outcome = compare::compare(&self.baseline, &current, &self.plan);
        let result = &mut report.header;
        if !result["extras"].is_object() {
            result["extras"] = json!({});
        }
        result["extras"]["fixValidation"] = json!({
            "baselineAuditId": self.baseline_id, "plan": self.preview(), "outcome": outcome,
        });
        Ok(())
    }

    pub(crate) fn preview(&self) -> Value {
        let mut preview = self.plan.preview();
        preview["baselineHasInventory"] =
            json!(self.baseline["extras"]["crawlIndex"]["rows"].is_array());
        preview
    }
}
