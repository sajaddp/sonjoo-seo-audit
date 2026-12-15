//! Recheck recorded issues using the normal audit engine and a fixed baseline.
pub(crate) mod compare;
pub(crate) mod plan;

mod index;
use crate::storage::Store;
pub(crate) use index::Index;
use plan::{Plan, Scope};
use serde::Deserialize;
use serde_json::{Value, json};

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
        let config = baseline.config.unwrap_or_else(|| {
            if matches!(baseline.source.as_deref(), Some("dashboard" | "schedule")) {
                crate::config::default_config()
            } else {
                Value::Null
            }
        });
        let mut plan = plan::build_indexed(
            &baseline.report,
            target.rule_id.as_deref(),
            target.url.as_deref(),
            baseline.index,
            &config,
            |visit| {
                store.validation_evidence(baseline.number, &rules, target.url.as_deref(), visit)
            },
        )
        .map_err(|error| {
            if error.is::<rusqlite::Error>() || error.is::<std::io::Error>() {
                PrepareError::Internal(error)
            } else {
                PrepareError::Unavailable(error.to_string())
            }
        })?;
        if execute
            && plan.scope == Scope::SiteCrawl
            && !baseline.report["coverage"]["pages"].is_array()
        {
            let (coverage, crawl) = store.archived_validation_coverage(id, &plan.index)?;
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
                for rule in &peers {
                    plan.index
                        .0
                        .execute("DELETE FROM observations WHERE side=0 AND rule=?", [rule])
                        .map_err(anyhow::Error::from)?;
                }
                store.validation_evidence(baseline.number, &peers, None, &mut |row| {
                    plan.index.observation(0, row)
                })?;
            }
        }
        let current_engine = concat!("rust-", env!("CARGO_PKG_VERSION"));
        plan.baseline_comparable &= baseline.engine_version.as_deref() == Some(current_engine);
        Ok(Self {
            baseline_id: id.into(),
            baseline: baseline.report,
            plan,
        })
    }

    pub(crate) fn finish(&self, report: &mut crate::engine::SpooledAudit) -> anyhow::Result<()> {
        // The comparator only needs the selected rules and document identity.
        // Keep graph edges, scores, unrelated findings and peer cohorts on disk.
        let index = &self.plan.index;
        let current = &report.header;
        index.inline(1, current)?;
        if let Some(pages) = &report.covered {
            pages.visit(|url| index.cover(1, url))?;
        }
        if let Some(inventory) = &report.inventory {
            let mut lease = report.budget.acquire("validation inventory", 0)?;
            inventory.visit("rows", |_, raw| {
                lease.cover_json(raw.as_bytes())?;
                index.document(1, &serde_json::from_str(raw)?)
            })?;
        }
        if current["coverage"]["detail"] == "per-page" {
            for category in 0..current["categoryResults"].as_array().map_or(0, Vec::len) {
                let mut rows = report.rows(category)?;
                while let Some(row) = rows.next_compact()? {
                    if self.plan.rule_ids.iter().any(|id| row["ruleId"] == *id) {
                        index.observation(1, &row)?;
                    }
                }
            }
        }
        let outcome = compare::indexed(&self.baseline, current, &self.plan, &report.budget)?;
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
