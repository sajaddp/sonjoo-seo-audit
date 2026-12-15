//! Domain history uses a single read snapshot. Only the current summary is owned.
use super::{
    history_row, iso, observed_history_score, Store, AUDIT_HISTORY_BOUNDS, AUDIT_HISTORY_SELECT,
    INCOMPARABLE_SCORE_DELTA,
};
use crate::resource::{json::Record, JsonCost, OwnedDocument};
use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::io::Write;

impl Store {
    /// Explicitly owned convenience result. Use write_domains to stream large portfolios.
    pub fn domains(&self) -> Result<Vec<Value>> {
        let mut admission = OwnedDocument::default();
        let mut domains = Vec::new();
        self.visit_domains(|domain| {
            serde_json::to_writer(&mut admission, &domain)?;
            domains.push(domain);
            Ok(())
        })?;
        Ok(domains)
    }

    pub fn write_domains(&self, out: &mut impl Write) -> Result<()> {
        out.write_all(b"[")?;
        let mut first = true;
        self.visit_domains(|domain| {
            if !first {
                out.write_all(b",")?;
            }
            first = false;
            serde_json::to_writer(&mut *out, &domain)?;
            Ok(())
        })?;
        out.write_all(b"]")?;
        Ok(())
    }

    fn visit_domains(&self, mut visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        let mut connection = self.connection()?;
        let db = connection.transaction()?;
        // History chooses the latest row by the stored timestamp. Portfolio order
        // uses the normalized UTC timestamp, including legacy offset timestamps.
        db.execute_batch("CREATE TEMP TABLE domain_order(
            stamp TEXT NOT NULL, latest INTEGER NOT NULL, domain TEXT NOT NULL, total INTEGER NOT NULL,
            PRIMARY KEY(stamp, latest)) WITHOUT ROWID")?;
        let mut memory = Record::default();
        {
            let mut keys = db.prepare(
                "SELECT d.domain, d.total, a.started_at, a.id FROM (
                   SELECT domain, count(*) AS total FROM audits INDEXED BY idx_completed_domains
                   WHERE status='completed' AND source IS NOT 'validation' GROUP BY domain
                 ) d JOIN audits a ON a.id=(
                   SELECT id FROM audits WHERE domain=d.domain AND status='completed'
                   AND source IS NOT 'validation' ORDER BY started_at DESC,id DESC LIMIT 1
                 )",
            )?;
            let mut insert = db.prepare("INSERT INTO domain_order VALUES(?1,?2,?3,?4)")?;
            let mut rows = keys.query([])?;
            while let Some(row) = rows.next()? {
                memory.reset();
                let stamp = row.get_ref(2)?.as_str()?;
                memory.charge(stamp.len().saturating_mul(6))?;
                insert.execute(params![
                    iso(stamp),
                    row.get::<_, i64>(3)?,
                    row.get_ref(0)?.as_str()?,
                    row.get::<_, i64>(1)?
                ])?;
            }
        }
        let mut ordered = db.prepare(
            "SELECT domain,total,latest FROM domain_order ORDER BY stamp DESC,latest DESC",
        )?;
        let mut recent = db.prepare(&format!(
            "{AUDIT_HISTORY_SELECT}, CASE WHEN id=?2 THEN {AUDIT_HISTORY_BOUNDS} END
             FROM audits WHERE domain=?1 AND status='completed' AND source IS NOT 'validation'
             ORDER BY started_at DESC,id DESC LIMIT 10"
        ))?;
        let mut baseline = db.prepare(&format!(
            "{AUDIT_HISTORY_SELECT}, NULL FROM audits WHERE id=?1 AND domain=?2
             AND status='completed' AND source IS NOT 'validation'"
        ))?;
        let mut comparisons = db.prepare("SELECT CASE WHEN curr.overall_score >= 0 AND prev.overall_score >= 0
                             AND (curr.run_json ->> '$.scoringVersion') IS (prev.run_json ->> '$.scoringVersion')
                             AND (curr.extras_json ->> '$.scoringMethod') IS (prev.extras_json ->> '$.scoringMethod')
                             THEN c.score_delta END,
                        c.new_issues_count,c.fixed_issues_count,
                        ((curr.run_json ->> '$.scoringVersion') IS NOT (prev.run_json ->> '$.scoringVersion')
                          OR (curr.extras_json ->> '$.scoringMethod') IS NOT (prev.extras_json ->> '$.scoringMethod')),
                        prev.id
                 FROM audit_comparisons c JOIN audits curr ON curr.id=c.current_audit_id
                 JOIN audits prev ON prev.id=c.previous_audit_id
                 WHERE c.current_audit_id=?1 ORDER BY c.id DESC LIMIT 1")?;
        let mut groups = ordered.query([])?;
        while let Some(group) = groups.next()? {
            memory.reset();
            let domain = group.get_ref(0)?.as_str()?;
            let total: i64 = group.get(1)?;
            let id: i64 = group.get(2)?;
            let mut rows = recent.query(params![domain, id])?;
            let latest = summary(
                rows.next()?.context("Missing latest domain audit")?,
                &mut memory,
            )?;
            let mut sparkline = Vec::new();
            if latest["scoreScopeComparable"] != false {
                sparkline.extend(observed_history_score(&latest));
                while let Some(row) = rows.next()? {
                    let prior = summary(row, &mut memory)?;
                    if prior["scoringVersion"] != latest["scoringVersion"]
                        || prior["scoringMethod"] != latest["scoringMethod"]
                        || prior["scoreScopeComparable"] == false
                    {
                        break;
                    }
                    sparkline.extend(observed_history_score(&prior));
                }
            }
            sparkline.reverse();

            // The saved baseline may fall outside the ten most recent rows.
            let comparison = comparisons
                .query_row([id], |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, bool>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                })
                .optional()?;
            let mut delta = None;
            if let Some((Some(score), _, _, _, previous)) = comparison {
                if score != INCOMPARABLE_SCORE_DELTA && observed_history_score(&latest).is_some() {
                    let mut history = baseline.query(params![previous, domain])?;
                    if let Some(row) = history.next()? {
                        delta = observed_history_score(&summary(row, &mut memory)?).map(|_| score);
                    }
                }
            }
            let mut item = json!({"domain":domain,"auditCount":total,"latest":null,
                "scoreDelta":delta,"regressedRules":comparison.and_then(|v|v.1),
                "improvedRules":comparison.and_then(|v|v.2),"sparkline":sparkline,
                "scoringModelChanged":comparison.is_some_and(|v|v.3)});
            item["latest"] = latest;
            visit(item)?;
        }
        Ok(())
    }
}

fn summary(row: &rusqlite::Row<'_>, memory: &mut Record) -> Result<Value> {
    // Charge variable-size history fields before copying strings or decoding bounds.
    for index in 0..row.as_ref().column_count() {
        if let rusqlite::types::ValueRef::Text(text) = row.get_ref(index)? {
            memory.charge(if index == 21 {
                JsonCost::estimate(text)?
            } else {
                text.len().saturating_mul(6)
            })?;
        }
    }
    Ok(history_row(row)?)
}
