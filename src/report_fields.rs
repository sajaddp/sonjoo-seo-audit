//! Stable fields shared by rule output, report projections and saved history.
use serde_json::{Value, json};

pub(crate) enum Outcome {
    Pass,
    Warn,
    Fail,
    NotMeasured,
}

pub(crate) struct FindingFields<'a> {
    pub rule_id: &'a str,
    pub status: &'a str,
    pub message: &'a str,
}

impl<'a> FindingFields<'a> {
    pub fn read(row: &'a Value) -> Self {
        Self {
            rule_id: row["ruleId"].as_str().unwrap_or_default(),
            status: Self::report_status(row),
            message: row["message"].as_str().unwrap_or_default(),
        }
    }

    pub fn report_status(row: &Value) -> &str {
        // A missing role and zero weight used to identify an unmeasured rule.
        if row.get("scoringRole").is_none()
            && row["advisory"] != true
            && row["weight"].as_f64() == Some(0.)
        {
            "not-measured"
        } else {
            row["status"].as_str().unwrap_or_default()
        }
    }

    pub fn result(rule_id: &str, outcome: Outcome, message: &str, details: Value) -> Value {
        let (status, score) = match outcome {
            Outcome::Pass => ("pass", 100),
            Outcome::Warn => ("warn", 50),
            Outcome::Fail => ("fail", 0),
            Outcome::NotMeasured => ("not-measured", 50),
        };
        let fields = FindingFields {
            rule_id,
            status,
            message,
        };
        let mut row = json!({"ruleId":fields.rule_id,"status":fields.status,"message":fields.message,"score":score});
        if !details.is_null() {
            row["details"] = details;
        }
        row
    }
}

pub(crate) struct ScoreMetadata {
    pub version: Option<u64>,
    pub overall: Option<u64>,
}

impl ScoreMetadata {
    pub fn version(row: &Value) -> Option<u64> {
        row["run"]["scoringVersion"]
            .as_u64()
            .or_else(|| row["scoringVersion"].as_u64())
    }

    pub fn read(row: &Value) -> Self {
        Self {
            version: Self::version(row),
            overall: row["overallScore"].as_u64(),
        }
    }

    pub fn observed_history(row: &Value) -> Option<i64> {
        let metadata = Self::read(row);
        let score = i64::try_from(metadata.overall?).ok()?;
        let empty = ["passedCount", "warningCount", "failedCount"]
            .into_iter()
            .all(|key| row[key].as_u64() == Some(0));
        (!is_unmeasured_zero(score, metadata.version, empty)).then_some(score)
    }

    pub fn provisional(row: &Value) -> bool {
        match row["scoreReliability"]["state"]
            .as_str()
            .or(row["scoreState"].as_str())
        {
            Some("incomplete") => true,
            Some("measured" | "unavailable") => false,
            _ => row["completionState"] == "completed-with-gaps",
        }
    }

    pub fn withheld(row: &Value) -> bool {
        row["scoreHeadlineAvailable"] == false
    }
}

// These saved models wrote zero even when no scoring rule had an outcome.
pub(crate) fn is_unmeasured_zero(score: i64, version: Option<u64>, empty: bool) -> bool {
    score == 0 && empty && matches!(version, Some(8..=9))
}
