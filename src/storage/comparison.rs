//! Compare measured issues at the exact URL, independently of changes in crawl size.
use super::{Store, audit_history_row};
use anyhow::Result;
use rusqlite::params;
use serde_json::{Value, json};

impl Store {
    pub(crate) fn compare_findings(
        &self,
        current: &str,
        previous: &str,
        filter: &str,
        offset: usize,
    ) -> Result<Value> {
        let mut db = self.connection()?;
        let snapshot = db.transaction()?;
        let before = audit_history_row(&snapshot, previous)?;
        let after = audit_history_row(&snapshot, current)?;
        let same_model = before["scoringVersion"].is_number()
            && before["scoringVersion"] == after["scoringVersion"]
            && before["scoringMethod"] == after["scoringMethod"];
        let ids = [
            before["id"].as_i64().unwrap(),
            after["id"].as_i64().unwrap(),
        ];
        let indexed: usize = snapshot.query_row(
            "SELECT count(*) FROM audits WHERE id IN (?1,?2) AND extras_json ->> '$._rulePageRows'=1",
            ids, |row| row.get(0))?;
        if indexed != 2 {
            return Ok(json!({"available":false}));
        }
        // Group the compact keys once. A join by page alone would scan every
        // check on that URL again for every issue. Fetch messages only for the
        // requested page. Treat duplicate observations as ambiguous.
        // scoring_role codes 3–5 in SCORE_ROLES cannot confirm a measurement.
        let mut pairs = snapshot.prepare(
            "WITH observations AS (
                SELECT id, audit_id, page_url, rule_id,
                    CASE WHEN (scoring_role IS NULL AND weight=0 AND advisory IS NOT 1)
                           OR scoring_role IN (3,4,5) THEN 'not-measured' ELSE status END AS outcome
                FROM audit_results WHERE audit_id IN (?1,?2)
            )
            SELECT page_url, rule_id,
                CASE WHEN count(*) FILTER (WHERE audit_id=?1)=1 THEN max(id) FILTER (WHERE audit_id=?1) END,
                CASE WHEN count(*) FILTER (WHERE audit_id=?2)=1 THEN max(id) FILTER (WHERE audit_id=?2) END,
                max(outcome) FILTER (WHERE audit_id=?1), max(outcome) FILTER (WHERE audit_id=?2)
            FROM observations GROUP BY page_url,rule_id
            HAVING max(outcome IN ('warn','fail'))=1 ORDER BY page_url,rule_id",
        )?;
        let mut evidence = snapshot.prepare(
            "SELECT substr(message,1,1000),rule_name,reason FROM audit_results WHERE id=?1",
        )?;
        let mut read = |(id, status): (Option<i64>, Option<&str>)| -> Result<Value> {
            let Some(id) = id else { return Ok(Value::Null) };
            let entry = evidence.query_row([id], |row| {
                Ok(json!({"status":status, "message":row.get_ref(0)?.as_str()?,
                    "ruleName":row.get_ref(1)?.as_str()?, "reason":row.get::<_,Option<String>>(2)?}))
            })?;
            Ok(entry)
        };
        let mut results = Vec::new();
        let mut matched = 0;
        let mut rows = pairs.query(params![ids[0], ids[1]])?;
        while let Some(row) = rows.next()? {
            let rule = row.get_ref(1)?.as_str()?;
            // Site observations repeated on every page aren't independent issues.
            if crate::reports::summary::site_targets(rule, &Value::Null).is_some() {
                continue;
            }
            let previous = (row.get(2)?, row.get_ref(4)?.as_str_or_null()?);
            let current = (row.get(3)?, row.get_ref(5)?.as_str_or_null()?);
            let status = |&(id, value): &(Option<i64>, Option<&str>)| match (id, value) {
                (Some(_), Some("fail" | "warn")) => Some(true),
                (Some(_), Some("pass")) => Some(false),
                _ => None,
            };
            let change = match (status(&previous), status(&current)) {
                (Some(true), Some(true)) if same_model => "persistent",
                (Some(true), Some(false)) if same_model => "resolved",
                (Some(true), _) => "unverified",
                (Some(false), Some(true)) if same_model => "new",
                _ => "unconfirmed",
            };
            if filter.is_empty() || filter == change {
                if matched >= offset && results.len() < 25 {
                    results.push(json!({"url":row.get_ref(0)?.as_str()?,"ruleId":rule,
                        "change":change,"previous":read(previous)?,"current":read(current)?}));
                }
                matched += 1;
            }
        }
        Ok(json!({"available":true,"total":matched,"rows":results}))
    }
}

#[test]
fn malformed_json_ld_cannot_resolve_an_entity_warning() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::at(dir.path().join("compare.db"))?;
    let url = "https://example.test/";
    let save = |script: &str| {
        let mut page = crate::context::Context::from_html(
            url,
            &format!(r#"<script type="application/ld+json">{script}</script>"#),
        );
        let rule = "schema-entity-id";
        page.active_rule_ids = Some([rule.to_owned()].into_iter().collect());
        let mut row = crate::rules::group2::run(&page)
            .into_iter()
            .find(|r| r["ruleId"] == rule)
            .unwrap();
        row["details"]["pageUrl"] = json!(url);
        store.save(
            &json!({"url":url,"timestamp":"2026-11-24T00:00:00.000Z",
            "run":{"scoringVersion":11,"crawl":true},"crawledPages":1,
            "categoryResults":[{"categoryId":"schema","results":[row]}]}),
            "cli",
        )
    };
    let old = save(r##"{"@type":"LocalBusiness","@id":"#store"}"##)?;
    let invalid = save(r#"{"@type":"#)?;
    let fixed = save(r#"{"@type":"LocalBusiness","@id":"https://example.test/#store"}"#)?;
    for (current, change) in [(invalid, "unverified"), (fixed, "resolved")] {
        let result = store.compare_findings(&current, &old, "", 0)?;
        assert_eq!(result["rows"][0]["change"], change, "{result}");
    }
    Ok(())
}

#[test]
fn only_a_measured_pass_resolves_a_previous_url_issue() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::at(dir.path().join("compare.db"))?;
    let save = |id: &str, version: u64, statuses: &[&str]| {
        let rows:Vec<_> = statuses.iter().enumerate().map(|(index,status)|
            json!({"ruleId":"core-title-present","status":status,"score":0,"weight":10,
                "message":format!("{id} {index}"),"details":{"pageUrl":format!("https://example.test/a{index}")}})
        ).collect();
        let report = json!({"url":"https://example.test/","timestamp":"2026-11-24T00:00:00.000Z",
            "run":{"scoringVersion":version,"crawl":true},"crawledPages":rows.len(),
            "categoryResults":[{"categoryId":"core","results":rows}]});
        store.save_record(id, &report, "cli", None, None)
    };
    save(
        "old",
        11,
        &["warn", "pass", "fail", "warn", "not-measured", "fail"],
    )?;
    save("new", 11, &["pass", "fail", "warn", "not-measured", "fail"])?;
    let all = store.compare_findings("new", "old", "", 0)?;
    assert_eq!(all["total"], 6, "{all}");
    for (i, expected) in [
        "resolved",
        "new",
        "persistent",
        "unverified",
        "unconfirmed",
        "unverified",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(all["rows"][i]["change"], *expected);
    }
    let filtered = store.compare_findings("new", "old", "unverified", 1)?;
    assert_eq!(filtered["total"], 2);
    assert_eq!(filtered["rows"][0]["previous"]["message"], "old 5");
    assert!(filtered["rows"][0]["current"].is_null());
    save("other-model", 10, &["pass"])?;
    assert_eq!(
        store.compare_findings("other-model", "old", "resolved", 0)?["total"],
        0
    );
    Ok(())
}
