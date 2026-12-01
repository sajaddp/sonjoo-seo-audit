//! Local crawl schedules and their persistent outcomes.
use crate::{
    engine::AuditOptions,
    storage::{self, Store},
};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs::{File, OpenOptions, TryLockError};

const GRACE_SECONDS: i64 = 5 * 60;
const HISTORY_LIMIT: i64 = 5;

pub(crate) const SCHEMA: &str = r"
CREATE TABLE IF NOT EXISTS crawl_schedules (
    id INTEGER PRIMARY KEY,
    domain TEXT NOT NULL UNIQUE,
    url TEXT NOT NULL,
    options TEXT NOT NULL,
    source_audit_id TEXT REFERENCES audits(audit_id) ON DELETE SET NULL,
    interval_hours INTEGER NOT NULL CHECK(interval_hours IN (24,168)),
    enabled INTEGER NOT NULL DEFAULT 1,
    next_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS crawl_schedule_runs (
    id INTEGER PRIMARY KEY,
    schedule_id INTEGER NOT NULL REFERENCES crawl_schedules(id),
    due_at INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('running','completed','missed','interrupted','cancelled','failed')),
    missed_count INTEGER,
    finished_at INTEGER,
    audit_id TEXT REFERENCES audits(audit_id) ON DELETE SET NULL,
    baseline_id TEXT REFERENCES audits(audit_id) ON DELETE SET NULL,
    score_delta INTEGER,
    regressed_rules INTEGER,
    error TEXT,
    UNIQUE(schedule_id,due_at)
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_schedule_one_run
    ON crawl_schedule_runs(schedule_id) WHERE status='running';
CREATE INDEX IF NOT EXISTS idx_schedules_due ON crawl_schedules(enabled,next_at);
";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Create {
    pub audit_id: String,
    pub interval_hours: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Update {
    pub enabled: Option<bool>,
    pub interval_hours: Option<i64>,
}

pub(crate) struct Claimed {
    pub id: i64,
    pub options: AuditOptions,
}

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Coordinate dashboard audits across every process using this store. The OS
/// releases the lock even after a hard exit, so the next process can recover.
pub(crate) fn audit_lock(store: &Store) -> Result<Option<File>> {
    let mut open = OpenOptions::new();
    open.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600);
    }
    let lock = open.open(store.path.with_extension("dashboard.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(crate) enum CreateOutcome {
    Created,
    Existing,
    ReportMissing,
    ListReport,
}

pub(crate) fn create(store: &Store, request: Create, now: i64) -> Result<CreateOutcome> {
    ensure!(
        matches!(request.interval_hours, 24 | 168),
        "Choose a daily or weekly schedule."
    );
    let connection = store.connection()?;
    let Some((url, profile, mode)) = connection
        .query_row(
            "SELECT a.start_url,a.run_json,json_extract(n.result,'$.extras.crawlIndex.scope.mode')
             FROM audits a JOIN native_audits n USING(audit_id)
             WHERE a.audit_id=?1 AND a.status='completed'",
            [&request.audit_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(CreateOutcome::ReportMissing);
    };
    if mode.as_deref() == Some("list") {
        return Ok(CreateOutcome::ListReport);
    }
    let domain = storage::domain_for_url(&url)?;
    let profile: Value = serde_json::from_str(profile.as_deref().unwrap_or("{}"))?;
    let mut options = AuditOptions {
        url,
        crawl: true,
        ..AuditOptions::default()
    };
    if profile["crawl"] == true {
        if let Some(max_pages) = profile["maxPages"].as_f64() {
            options.max_pages = max_pages.ceil() as usize;
        }
        if let Some(concurrency) = profile["concurrency"].as_f64() {
            options.concurrency = concurrency.ceil() as usize;
        }
    }
    if let Some(timeout) = profile["timeout"].as_f64() {
        options.timeout = timeout as u64;
    }
    if let Some(duration) = profile["maxDuration"].as_u64() {
        options.max_duration = Some(duration);
    }
    if let Some(categories) = profile["categories"].as_array() {
        options.categories = categories
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    options.measure_cwv = profile["measureCwv"] == true || profile["discoverJavascript"] == true;
    options.discover_sitemaps = profile["discoverSitemaps"].as_bool();
    options.staging = profile["staging"] == true;
    options
        .validate()
        .context("Saved audit settings are invalid")?;
    let created = connection.execute(
        "INSERT INTO crawl_schedules(domain,url,options,source_audit_id,interval_hours,next_at)
         VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(domain) DO NOTHING",
        params![
            domain,
            options.url,
            serde_json::to_string(&options)?,
            request.audit_id,
            request.interval_hours,
            now + request.interval_hours * 3600
        ],
    )?;
    Ok(if created == 1 {
        CreateOutcome::Created
    } else {
        CreateOutcome::Existing
    })
}

pub(crate) fn update(store: &Store, id: i64, update: Update, now: i64) -> Result<bool> {
    let rows = store.connection()?.execute(
        "UPDATE crawl_schedules SET
            next_at=CASE WHEN (enabled=0 AND ?1=1) OR ?2<>interval_hours
                         THEN MAX(?3, COALESCE((SELECT MAX(due_at) FROM crawl_schedule_runs
                             WHERE schedule_id=?4), ?3)) + COALESCE(?2,interval_hours)*3600
                         ELSE next_at END,
            enabled=COALESCE(?1,enabled),
            interval_hours=COALESCE(?2,interval_hours)
         WHERE id=?4",
        params![update.enabled, update.interval_hours, now, id],
    )?;
    Ok(rows == 1)
}

/// Called only while holding the workspace audit lock. Old due dates are
/// compressed into one outcome and the schedule stays aligned to its cadence.
pub(crate) fn claim_due(store: &Store, now: i64) -> Result<Option<Claimed>> {
    let mut conn = store.connection()?;
    let pending: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM crawl_schedules WHERE enabled AND next_at<=?1)
            OR EXISTS(SELECT 1 FROM crawl_schedule_runs WHERE status='running')",
        [now],
        |row| row.get(0),
    )?;
    if !pending {
        return Ok(None);
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE crawl_schedule_runs SET status='interrupted',finished_at=?1,error='Sonjoo closed before this run finished.'
         WHERE status='running'",
        [now],
    )?;
    let mut stale = tx.prepare(
        "SELECT id,next_at,interval_hours*3600 FROM crawl_schedules
         WHERE enabled AND next_at<=?1",
    )?;
    let cutoff = now - GRACE_SECONDS;
    let expired = stale
        .query_map([cutoff], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stale);
    for (id, due_at, period) in expired {
        let missed = 1 + (cutoff - due_at) / period;
        let last_missed = due_at + (missed - 1) * period;
        tx.execute(
            "INSERT INTO crawl_schedule_runs(schedule_id,due_at,status,missed_count,finished_at)
             VALUES(?1,?2,'missed',?3,?4)",
            params![id, last_missed, missed, now],
        )?;
        tx.execute(
            "UPDATE crawl_schedules SET next_at=?1 WHERE id=?2",
            params![last_missed + period, id],
        )?;
    }
    let due = tx
        .query_row(
            "SELECT id,next_at,interval_hours*3600,options FROM crawl_schedules
             WHERE enabled AND next_at<=?1 ORDER BY next_at,id LIMIT 1",
            [now],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let claim = if let Some((schedule_id, due_at, period, options)) = due {
        let options = serde_json::from_str(&options)?;
        tx.execute(
            "INSERT INTO crawl_schedule_runs(schedule_id,due_at,status) VALUES(?1,?2,'running')",
            params![schedule_id, due_at],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE crawl_schedules SET next_at=?1 WHERE id=?2",
            params![due_at + period, schedule_id],
        )?;
        Some(Claimed { id, options })
    } else {
        None
    };
    tx.commit()?;
    Ok(claim)
}

pub(crate) fn fail_run(store: &Store, id: i64, status: &str, error: &str) -> Result<()> {
    store.connection()?.execute(
        "UPDATE crawl_schedule_runs SET status=?1,error=?2,finished_at=?3 WHERE id=?4 AND status='running'",
        params![status, error, now(), id],
    )?;
    Ok(())
}

pub(crate) fn save_result(store: &Store, id: i64, result: &Value) -> Result<String> {
    let mut conn = store.connection()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let audit_id = storage::id();
    storage::insert_record(&tx, &audit_id, result, "schedule", None, None)?;
    let regression = compare(&tx, id, &audit_id, result)?;
    let (baseline, delta, rules) = match regression {
        Some((baseline, delta, rules)) => (Some(baseline), Some(delta), Some(rules)),
        None => (None, None, None),
    };
    let rows = tx.execute(
        "UPDATE crawl_schedule_runs SET status='completed',finished_at=?1,audit_id=?2,
            baseline_id=?3,score_delta=?4,regressed_rules=?5 WHERE id=?6 AND status='running'",
        params![now(), audit_id, baseline, delta, rules, id],
    )?;
    if rows != 1 {
        bail!("This scheduled run is no longer active");
    }
    tx.commit()?;
    Ok(audit_id)
}

fn compare(
    conn: &Connection,
    id: i64,
    audit_id: &str,
    result: &Value,
) -> Result<Option<(String, i64, i64)>> {
    if result["completionState"] != "completed" {
        return Ok(None);
    }
    let Some((baseline, score, profile)) = conn.query_row(
        "SELECT a.audit_id,a.overall_score,a.run_json
         FROM crawl_schedule_runs this JOIN crawl_schedules schedule ON schedule.id=this.schedule_id
         JOIN audits a ON a.audit_id=COALESCE((
             SELECT earlier.audit_id FROM crawl_schedule_runs earlier JOIN native_audits n ON n.audit_id=earlier.audit_id
             WHERE earlier.schedule_id=this.schedule_id AND earlier.due_at<this.due_at AND earlier.status='completed'
                 AND json_extract(n.result,'$.completionState')='completed'
             ORDER BY earlier.due_at DESC LIMIT 1
         ), schedule.source_audit_id)
         JOIN native_audits n ON n.audit_id=a.audit_id
         WHERE this.id=?1 AND json_extract(n.result,'$.completionState')='completed'",
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
    ).optional()? else {
        return Ok(None);
    };
    let profile: Value = serde_json::from_str(&profile)?;
    if !storage::compare_run_profiles(&profile, &result["run"]).is_empty() {
        return Ok(None);
    }
    let observed_regressions = conn.query_row(
        "SELECT COUNT(DISTINCT current.rule_id)
         FROM audits curr JOIN audit_results current ON current.audit_id=curr.id
         JOIN audits prev ON prev.audit_id=?2
         JOIN audit_results previous ON previous.audit_id=prev.id
             AND previous.rule_id=current.rule_id AND previous.page_url_hash=current.page_url_hash
             AND previous.page_url=current.page_url
         WHERE curr.audit_id=?1
             AND COALESCE(current.advisory,0)=0 AND COALESCE(previous.advisory,0)=0
             AND COALESCE(current.weight,1)>0 AND COALESCE(previous.weight,1)>0
             AND ((current.status='fail' AND previous.status IN ('pass','warn'))
                  OR (current.status='warn' AND previous.status='pass'))",
        params![audit_id, baseline],
        |r| r.get(0),
    )?;
    Ok(Some((
        baseline,
        result["overallScore"].as_i64().unwrap_or_default() - score,
        observed_regressions,
    )))
}

pub(crate) fn list(store: &Store) -> Result<Vec<Value>> {
    let conn = store.connection()?;
    let mut schedules = conn.prepare(
        "SELECT id,domain,url,interval_hours,enabled,next_at FROM crawl_schedules ORDER BY domain",
    )?;
    let mut runs = conn.prepare(
        "SELECT due_at,status,missed_count,finished_at,audit_id,baseline_id,score_delta,regressed_rules,error
         FROM crawl_schedule_runs WHERE schedule_id=?1 ORDER BY due_at DESC LIMIT ?2",
    )?;
    let mut results = Vec::new();
    let rows = schedules.query_map([], |row| {
        let id = row.get::<_, i64>(0)?;
        Ok((
            id,
            json!({
                "id":id,"domain":row.get::<_,String>(1)?,"url":row.get::<_,String>(2)?,
                "intervalHours":row.get::<_,i64>(3)?,"enabled":row.get::<_,bool>(4)?,
                "nextAt":date(row.get(5)?),
            }),
        ))
    })?;
    for row in rows {
        let (id, mut schedule) = row?;
        let outcomes = runs.query_map(params![id, HISTORY_LIMIT], |row| {
            Ok(json!({
                "dueAt":date(row.get(0)?),"status":row.get::<_,String>(1)?,
                "missedCount":row.get::<_,Option<i64>>(2)?,"finishedAt":date(row.get(3)?),
                "auditId":row.get::<_,Option<String>>(4)?,"baselineId":row.get::<_,Option<String>>(5)?,
                "scoreDelta":row.get::<_,Option<i64>>(6)?,"regressedRules":row.get::<_,Option<i64>>(7)?,
                "error":row.get::<_,Option<String>>(8)?,
            }))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        schedule["runs"] = json!(outcomes);
        results.push(schedule);
    }
    Ok(results)
}

fn date(seconds: Option<i64>) -> Option<String> {
    chrono::DateTime::from_timestamp(seconds?, 0)
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_790_000_000;
    const DAY: i64 = 86_400;

    struct Fixture {
        store: Store,
        dir: std::path::PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("sonjoo-schedule-{}", storage::id()));
            let store = Store::at(dir.join("audits.db")).unwrap();
            Self { store, dir }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn report(status: &str, score: i64) -> Value {
        json!({
            "url":"https://example.com/",
            "crawledPages":2, "overallScore":score, "completionState":"completed",
            "run":AuditOptions { crawl:true, ..AuditOptions::default() }.profile(),
            "categoryResults":[{
                "categoryId":"core", "score":score,
                "results":[
                    {"ruleId":"core-title-present", "status":status, "details":{"pageUrl":"https://example.com/"}},
                    {"ruleId":"core-title-present", "status":"fail", "details":{"pageUrl":"https://example.com/already-failing"}}
                ],
            }],
        })
    }

    fn create_daily(store: &Store) -> String {
        let baseline = store.save(&report("pass", 93), "dashboard").unwrap();
        assert!(matches!(
            create(
                store,
                Create {
                    audit_id: baseline.clone(),
                    interval_hours: 24
                },
                START
            )
            .unwrap(),
            CreateOutcome::Created
        ));
        baseline
    }

    #[test]
    fn a_schedule_keeps_sitemap_discovery_from_its_source_report() {
        let fixture = Fixture::new();
        let mut baseline = report("pass", 93);
        baseline["run"]["discoverSitemaps"] = json!(true);
        baseline["run"]["discoverJavascript"] = json!(true);
        let audit_id = fixture.store.save(&baseline, "dashboard").unwrap();
        assert!(matches!(
            create(
                &fixture.store,
                Create {
                    audit_id,
                    interval_hours: 24,
                },
                START,
            )
            .unwrap(),
            CreateOutcome::Created
        ));
        let next = claim_due(&fixture.store, START + 24 * 3600)
            .unwrap()
            .unwrap();
        assert_eq!(next.options.discover_sitemaps, Some(true));
        assert!(next.options.measure_cwv);
    }

    #[test]
    fn a_schedule_skips_stale_slots_and_recovers_interrupted_runs() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let seed = create_daily(store);
        assert!(matches!(
            create(
                store,
                Create {
                    audit_id: seed,
                    interval_hours: 168
                },
                START
            )
            .unwrap(),
            CreateOutcome::Existing
        ));
        let lease = audit_lock(store).unwrap().unwrap();
        assert!(audit_lock(store).unwrap().is_none());
        let due = START + 3 * DAY;
        let new_run = claim_due(store, due + 10).unwrap().unwrap();
        let rows = list(store).unwrap();
        let schedule = &rows[0];
        assert_eq!(schedule["nextAt"], json!(date(Some(due + DAY))));
        assert_eq!(schedule["runs"][0]["status"], "running");
        assert_eq!(schedule["runs"][1]["missedCount"], 2);
        assert_eq!(schedule["runs"][1]["dueAt"], json!(date(Some(due - DAY))));
        assert_eq!(new_run.options.url, "https://example.com/");
        assert_eq!(new_run.options.max_pages, 10);

        drop(lease);
        let _lease = audit_lock(store).unwrap().unwrap();
        assert!(claim_due(store, due + 20).unwrap().is_none());
        let rows = list(store).unwrap();
        assert_eq!(rows[0]["runs"][0]["status"], "interrupted");

        let id = schedule["id"].as_i64().unwrap();
        assert!(update(
            store,
            id,
            Update {
                enabled: Some(false),
                interval_hours: None
            },
            due + 30
        )
        .unwrap());
        assert!(claim_due(store, due + 3 * DAY).unwrap().is_none());
        assert!(update(
            store,
            id,
            Update {
                enabled: Some(true),
                interval_hours: Some(168)
            },
            due + 3 * DAY
        )
        .unwrap());
        let rows = list(store).unwrap();
        assert_eq!(rows[0]["nextAt"], json!(date(Some(due + 10 * DAY))));
        assert_eq!(rows[0]["intervalHours"], 168);
        assert_eq!(rows[0]["runs"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn one_commit_saves_the_audit_and_observed_regressions() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let baseline = create_daily(store);
        let _lease = audit_lock(store).unwrap().unwrap();
        let first = claim_due(store, START + DAY).unwrap().unwrap();
        let affected = report("fail", 81);
        let id = save_result(store, first.id, &affected).unwrap();
        assert_eq!(store.raw(&id).unwrap()["overallScore"], 81);
        assert_eq!(store.report(&id).unwrap()["audit"]["source"], "schedule");
        let rows = list(store).unwrap();
        let run = &rows[0]["runs"][0];
        assert_eq!(run["auditId"], id);
        assert_eq!(run["baselineId"], baseline);
        assert_eq!(run["regressedRules"], 1);
        assert_eq!(run["scoreDelta"], -12);
        assert!(save_result(store, first.id, &affected).is_err());
        assert_eq!(store.list(None, 10, 0).unwrap().len(), 2);

        let second = claim_due(store, START + DAY * 2).unwrap().unwrap();
        let unchanged = save_result(store, second.id, &affected).unwrap();
        let rows = list(store).unwrap();
        let run = &rows[0]["runs"][0];
        assert_eq!(run["auditId"], unchanged);
        assert_eq!(run["baselineId"], id);
        assert_eq!(run["regressedRules"], 0);
    }
}
