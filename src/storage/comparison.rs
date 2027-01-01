//! Compare measured issues at the exact URL, independently of changes in crawl size.
use super::{Store, audit_history_row};
use anyhow::Result;
use rusqlite::params;
use serde_json::{Value, json};

impl Store {
    // Native rows retain the crawl summary even when the evidence is compressed.
    // Read just the counters, anchored at the selected report (never newer runs).
    pub(crate) fn crawl_metrics(&self, id: &str) -> Result<Value> {
        let db = self.connection()?;
        let mut stmt = db.prepare(
            "SELECT a.audit_id,a.started_at,a.start_url,a.engine_version,a.run_json,
                json_extract(n.result,'$.coverage.measured','$.coverage.attempted',
                    '$.extras.crawlIndex.coverage.statusClass','$.extras.crawlIndex.coverage.indexability',
                    '$.completionState','$.scoreReliability.crawlScopeLimited','$.crawledPages','$.extras.crawlIndex.scope')
             FROM audits anchor JOIN audits a ON a.domain=anchor.domain
             LEFT JOIN native_audits n ON n.audit_id=a.audit_id
             WHERE anchor.audit_id=?1 AND anchor.source IS NOT 'validation'
                AND a.status='completed' AND a.source IS NOT 'validation'
                AND (a.started_utc,a.id)<=(anchor.started_utc,anchor.id)
             ORDER BY a.started_utc DESC,a.id DESC LIMIT 10")?;
        let mut rows = stmt.query([id])?;
        let mut results = Vec::new();
        let mut reference = None;
        while let Some(row) = rows.next()? {
            let url: String = row.get(2)?;
            let version: Option<String> = row.get(3)?;
            let parse = |i| -> Result<Value> {
                Ok(row
                    .get::<_, Option<String>>(i)?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?
                    .unwrap_or(Value::Null))
            };
            let run = parse(4)?;
            let values = parse(5)?;
            let (start, engine, settings, scope) = reference.get_or_insert_with(|| {
                (url.clone(), version.clone(), run.clone(), values[7].clone())
            });
            let state = if values.is_null()
                || !run["crawl"].is_boolean()
                || !settings["crawl"].is_boolean()
            {
                "missing"
            } else if url != *start
                || version != *engine
                || version.is_none()
                || values[7] != *scope
                || run["evidenceScope"] != settings["evidenceScope"]
                || super::compare_run_profiles(settings, &run)
                    .iter()
                    .any(|d| d["material"] == true || super::scope_setting(d))
            {
                "incompatible"
            } else if values[4] == "completed-with-gaps" || values[5] == true {
                "limited"
            } else {
                "observed"
            };
            let single = run["crawl"] == false;
            let checked = if single { &values[6] } else { &values[0] };
            let attempted = if single { &values[6] } else { &values[1] };
            results.push(json!({"auditId":row.get::<_,String>(0)?,"date":super::iso(row.get_ref(1)?.as_str()?),
                "state":state,"checked":checked,"attempted":attempted,"statusClass":values[2],"indexability":values[3]}));
        }
        results.reverse();
        Ok(Value::Array(results))
    }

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
        let mut counts = std::collections::BTreeMap::from([
            ("new", 0usize),
            ("persistent", 0),
            ("resolved", 0),
            ("unverified", 0),
            ("unconfirmed", 0),
        ]);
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
            *counts.entry(change).or_default() += 1;
            if filter.is_empty() || filter == change {
                if matched >= offset && results.len() < 25 {
                    results.push(json!({"url":row.get_ref(0)?.as_str()?,"ruleId":rule,
                        "change":change,"previous":read(previous)?,"current":read(current)?}));
                }
                matched += 1;
            }
        }
        Ok(json!({"available":true,"total":matched,"counts":counts,"rows":results}))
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
    assert_eq!(
        all["counts"],
        json!({"new":1,"resolved":1,"persistent":1,"unconfirmed":1,"unverified":2})
    );
    assert_eq!(filtered["counts"], all["counts"]);
    assert_eq!(filtered["rows"][0]["previous"]["message"], "old 5");
    assert!(filtered["rows"][0]["current"].is_null());
    save("other-model", 10, &["pass"])?;
    assert_eq!(
        store.compare_findings("other-model", "old", "resolved", 0)?["total"],
        0
    );
    Ok(())
}
// The same rule can fail twice and still affect far fewer pages. Compare
// observations independently of score eligibility and never label a URL fixed.
pub(super) fn rule_changes(
    previous: &Value,
    current: &Value,
    compatible: bool,
    population: u64,
) -> Value {
    let mut pairs = std::collections::BTreeMap::new();
    for (side, report) in [previous, current].into_iter().enumerate() {
        for rule in super::audit_categories(report)
            .iter()
            .flat_map(|category| category["results"].as_array().into_iter().flatten())
        {
            let Some(id) = rule["ruleId"].as_str() else {
                continue;
            };
            if crate::reports::summary::site_targets(id, &Value::Null).is_none() {
                pairs.entry(id).or_insert([None, None])[side] = Some(rule);
            }
        }
    }
    let mut changes = Vec::with_capacity(pairs.len());
    for (id, pair) in pairs {
        let [before, after] = pair.map(|rule| rule.map_or(&Value::Null, |row| &row["pageReach"]));
        let counts = [before, after].map(|reach| {
            reach["affected"]
                .as_i64()
                .filter(|_| reach["measured"].as_u64().unwrap_or(0) > 0)
        });
        let mut delta = None;
        let mut percent = None;
        let change = match counts {
            [None, _] | [_, None] => "unmeasured",
            _ if !compatible => "incompatible",
            _ if [before, after]
                .iter()
                .any(|r| r["measured"] != population || r["total"] != population) =>
            {
                "incomplete"
            }
            [Some(old), Some(new)] => {
                let difference = new - old;
                delta = Some(difference);
                if old > 0 {
                    percent = Some(100.0 * difference as f64 / old as f64);
                }
                match difference.cmp(&0) {
                    std::cmp::Ordering::Equal => "unchanged",
                    std::cmp::Ordering::Less => "decreased",
                    std::cmp::Ordering::Greater if old == 0 => "new",
                    std::cmp::Ordering::Greater => "increased",
                }
            }
        };
        let name = pair
            .into_iter()
            .rev()
            .flatten()
            .find_map(|r| r["ruleName"].as_str())
            .unwrap_or(id);
        changes.push(json!({"ruleId":id,"ruleName":name,
            "previousRecorded":pair[0].is_some(),"currentRecorded":pair[1].is_some(),
            "previous":counts[0],"current":counts[1],"previousMeasured":before["measured"],
            "currentMeasured":after["measured"],"change":change,"delta":delta,"percent":percent}));
    }
    Value::Array(changes)
}

#[test]
fn rule_changes_reconcile_with_saved_url_evidence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::at(dir.path().join("changes.db"))?;
    let save = |id: &str, counts: &[usize], n: usize| {
        let urls: Vec<_> = (0..n)
            .map(|i| format!("https://example.test/{i}"))
            .collect();
        let mut rows = vec![];
        for (rule, count) in counts.iter().enumerate() {
            for (i, url) in urls.iter().enumerate() {
                let status = if rule == 5 || (rule == 6 && i == 0) {
                    "not-measured"
                } else if i < *count {
                    "fail"
                } else {
                    "pass"
                };
                rows.push(
                    json!({"ruleId":format!("rule-{rule}"),"status":status,"score":0,"weight":10,
                   "message":"fixture","details":{"pageUrl":url}}),
                );
            }
        }
        let report = json!({"url":"https://example.test/","timestamp":"2026-11-24T00:00:00.000Z",
          "run":{"scoringVersion":11,"crawl":true,"maxPages":if id=="limited"{7}else{10},
          "evidenceScope":(id=="offline").then_some("Offline snapshot")},"coverage":{"pages":urls,"measured":n},
          "crawledPages":n,"categoryResults":[{"categoryId":"core","results":rows}]});
        store.save_record(id, &report, "cli", None, None)
    };
    save("before", &[7, 3, 4, 0, 0, 0, 2], 7)?;
    save("after", &[3, 6, 0, 4, 0, 0, 1], 7)?;
    let result = store.compare_dashboard("after", Some("before"))?;
    let rows = &result["ruleChanges"];
    assert_eq!(
        format!("{:.2}", rows[0]["percent"].as_f64().unwrap()),
        "-57.14"
    );
    assert_eq!(rows[0]["delta"], -4);
    assert_eq!(rows[1]["percent"], 100.0);
    assert_eq!(rows[2]["percent"], -100.0);
    for (i, change) in ["new", "unchanged", "unmeasured", "incomplete"]
        .iter()
        .enumerate()
    {
        assert_eq!(rows[i + 3]["change"], *change);
        assert!(rows[i + 3]["percent"].is_null());
    }
    assert!(rows[5]["current"].is_null());
    let evidence = store.compare_findings("after", "before", "", 0)?;
    for side in ["previous", "current"] {
        let affected = evidence["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["ruleId"] == "rule-0" && r[side]["status"] == "fail")
            .count();
        assert_eq!(rows[0][side], affected);
    }
    save("limited", &[3], 7)?;
    assert_eq!(
        store.compare_dashboard("limited", Some("before"))?["ruleChanges"][0]["change"],
        "incompatible"
    );
    save("offline", &[3], 7)?;
    assert_eq!(
        store.compare_dashboard("offline", Some("before"))?["ruleChanges"][0]["change"],
        "incompatible"
    );
    save("smaller", &[3], 6)?;
    let changed = store.compare_dashboard("smaller", Some("before"))?;
    assert_eq!(changed["ruleChanges"][0]["change"], "incompatible");
    assert!(changed["ruleChanges"][0]["delta"].is_null());
    Ok(())
}

#[test]
fn crawl_metrics_are_anchored_bounded_and_exclude_validation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::at(dir.path().join("metrics.db"))?;
    for i in 1..=15 {
        let mut report = json!({"url":if i==12 {"https://other.test/"}else{"https://example.test/"},
            "timestamp":format!("2026-11-{i:02}T00:00:00.000Z"), "crawledPages":3,
            "categoryResults":[], "coverage":{"measured":3,"attempted":3},
            "run":{"crawl":true,"maxPages":if i==9 {20} else {10}},
            "extras":{"crawlIndex":{"coverage":{"statusClass":{"2xx":3},"indexability":{"indexable":3}}}}});
        if i == 5 {
            report["coverage"]["measured"] = Value::Null;
        }
        if i == 6 {
            report["run"]["evidenceScope"] = json!("Offline snapshot");
        }
        if i == 7 {
            report["extras"]["crawlIndex"]["scope"] = json!({"mode":"list"});
        }
        if i == 10 {
            report.as_object_mut().unwrap().remove("run");
        }
        if i == 8 {
            report["completionState"] = json!("completed-with-gaps");
        }
        if i == 14 {
            report["extras"]["crawlIndex"]["coverage"]["statusClass"] = json!({"2xx":2,"5xx":1});
        }
        store.save_record(
            &format!("run-{i}"),
            &report,
            if i == 13 { "validation" } else { "cli" },
            None,
            None,
        )?;
        if i == 1 {
            assert_eq!(store.crawl_metrics("run-1")?.as_array().unwrap().len(), 1);
        }
    }
    let history = store.crawl_metrics("run-14")?;
    let rows = history.as_array().unwrap();
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[9]["auditId"], "run-14");
    assert_eq!(rows[9]["statusClass"]["5xx"], 1);
    assert_eq!(rows[8]["auditId"], "run-11");
    assert_eq!(rows[7]["state"], "missing");
    assert_eq!(rows[6]["state"], "incompatible");
    assert_eq!(rows[5]["state"], "limited");
    assert_eq!(rows[4]["state"], "incompatible");
    assert_eq!(rows[3]["state"], "incompatible");
    assert!(rows[2]["checked"].is_null());
    assert_eq!(rows[1]["state"], "observed");
    assert_eq!(store.crawl_metrics("run-13")?, json!([]));
    Ok(())
}
