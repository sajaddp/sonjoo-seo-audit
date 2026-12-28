//! Local crawl schedules and their persistent outcomes.
use crate::{
    config,
    engine::AuditOptions,
    profiles::{self, Profile},
    storage::{self, Store},
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs::{File, OpenOptions, TryLockError};

mod monitor;
pub(crate) use monitor::run as run_monitor;

const GRACE_SECONDS: i64 = 5 * 60;
const HISTORY_LIMIT: i64 = 5;

const SCHEDULE_COLUMNS: &str = r"(
    id INTEGER PRIMARY KEY,
    domain TEXT NOT NULL,
    origin TEXT NOT NULL UNIQUE,
    url TEXT NOT NULL,
    options TEXT NOT NULL,
    source_audit_id TEXT REFERENCES audits(audit_id) ON DELETE SET NULL,
    interval_hours INTEGER NOT NULL CHECK(interval_hours IN (24,168)),
    enabled INTEGER NOT NULL DEFAULT 1,
    next_at INTEGER NOT NULL
);";

const SCHEMA: &str = r"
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
CREATE TABLE IF NOT EXISTS schedule_monitors(
    schedule_id INTEGER PRIMARY KEY REFERENCES crawl_schedules(id) ON DELETE CASCADE,
    minutes INTEGER NOT NULL CHECK(minutes BETWEEN 15 AND 720),
    retry_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS monitor_observations(
    run_id INTEGER PRIMARY KEY REFERENCES crawl_schedule_runs(id) ON DELETE CASCADE,
    flags INTEGER NOT NULL,
    summary TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS schedule_delivery(
    schedule_id INTEGER PRIMARY KEY REFERENCES crawl_schedules(id) ON DELETE CASCADE,
    sheet TEXT NOT NULL, score INTEGER NOT NULL, issues INTEGER NOT NULL, status TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS schedule_thresholds(
    schedule_id INTEGER PRIMARY KEY REFERENCES crawl_schedules(id) ON DELETE CASCADE,
    settings TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS schedule_alerts(
    run_id INTEGER PRIMARY KEY REFERENCES crawl_schedule_runs(id) ON DELETE CASCADE,
    evidence TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS clear_deleted_schedule_comparison
AFTER UPDATE OF audit_id,baseline_id ON crawl_schedule_runs
WHEN (OLD.audit_id IS NOT NULL AND NEW.audit_id IS NULL)
  OR (OLD.baseline_id IS NOT NULL AND NEW.baseline_id IS NULL)
BEGIN
    DELETE FROM schedule_alerts WHERE run_id=NEW.id;
    UPDATE crawl_schedule_runs SET score_delta=NULL, regressed_rules=NULL WHERE id=NEW.id;
END;
CREATE UNIQUE INDEX IF NOT EXISTS idx_schedule_one_run
    ON crawl_schedule_runs(schedule_id) WHERE status='running';
CREATE INDEX IF NOT EXISTS idx_schedules_due ON crawl_schedules(enabled,next_at);
CREATE TABLE IF NOT EXISTS crawl_schedule_profiles (
    schedule_id INTEGER PRIMARY KEY REFERENCES crawl_schedules(id) ON DELETE CASCADE,
    mode TEXT NOT NULL CHECK(mode IN ('frozen','default','named')),
    profile_id INTEGER,
    frozen_config TEXT,
    CHECK((mode='named' AND profile_id IS NOT NULL AND profile_id > 0) OR (mode<>'named' AND profile_id IS NULL))
);
";

pub(crate) fn initialize(connection: &mut Connection) -> Result<()> {
    connection.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS crawl_schedules {SCHEDULE_COLUMNS}"
    ))?;
    let has_origin = |connection: &Connection| {
        connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('crawl_schedules') WHERE name='origin')",
            [],
            |row| row.get::<_, bool>(0),
        )
    };
    if !has_origin(connection)? {
        // SQLite cannot remove the old UNIQUE(domain) constraint in place.
        // Rebuild only the parent table with the same IDs and name, so existing
        // outcome rows keep their references and scheduled dates.
        connection.pragma_update(None, "foreign_keys", false)?;
        let migrated = (|| -> Result<()> {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if !has_origin(&tx)? {
                tx.execute_batch(&format!(
                    "CREATE TABLE crawl_schedules_by_origin {SCHEDULE_COLUMNS}"
                ))?;
                {
                    let mut source =
                        tx.prepare("SELECT id,url FROM crawl_schedules ORDER BY id")?;
                    let mut target = tx.prepare(
                        "INSERT INTO crawl_schedules_by_origin
                         (id,domain,origin,url,options,source_audit_id,interval_hours,enabled,next_at)
                         SELECT id,domain,?1,url,options,source_audit_id,interval_hours,enabled,next_at
                         FROM crawl_schedules WHERE id=?2",
                    )?;
                    let mut rows = source.query([])?;
                    while let Some(row) = rows.next()? {
                        let id: i64 = row.get(0)?;
                        let url: String = row.get(1)?;
                        let origin =
                            profiles::origin(&url).unwrap_or_else(|_| format!("legacy:{id}"));
                        target.execute(params![origin, id])?;
                    }
                }
                tx.execute_batch(
                    "DROP TABLE crawl_schedules;
                     ALTER TABLE crawl_schedules_by_origin RENAME TO crawl_schedules;",
                )?;
            }
            tx.execute_batch(SCHEMA)?;
            for table in ["crawl_schedule_runs", "crawl_schedule_profiles"] {
                let mut check = tx.prepare(&format!("PRAGMA foreign_key_check({table})"))?;
                ensure!(
                    check.query([])?.next()?.is_none(),
                    "Could not preserve schedule references"
                );
            }
            tx.commit()?;
            Ok(())
        })();
        connection.pragma_update(None, "foreign_keys", true)?;
        migrated?;
    } else {
        connection.execute_batch(SCHEMA)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ProfileMode {
    Frozen,
    Default,
    Named,
}

#[derive(Clone, Copy)]
enum Selection {
    Frozen,
    Default,
    Named(i64),
}

impl Selection {
    fn requested(mode: ProfileMode, profile_id: Option<i64>) -> Option<Self> {
        match (mode, profile_id) {
            (ProfileMode::Frozen, None) => Some(Self::Frozen),
            (ProfileMode::Default, None) => Some(Self::Default),
            (ProfileMode::Named, Some(id)) if id > 0 => Some(Self::Named(id)),
            _ => None,
        }
    }

    fn stored(mode: Option<&str>, profile_id: Option<i64>) -> Self {
        match (mode, profile_id) {
            (Some("default"), _) => Self::Default,
            (Some("named"), Some(id)) => Self::Named(id),
            _ => Self::Frozen,
        }
    }

    fn mode(self) -> &'static str {
        match self {
            Self::Frozen => "frozen",
            Self::Default => "default",
            Self::Named(_) => "named",
        }
    }

    fn profile_id(self) -> Option<i64> {
        match self {
            Self::Named(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Deserialize, serde::Serialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(crate) struct Thresholds {
    #[serde(deserialize_with = "score_drop")]
    score_drop: u32,
    affected_pages: u32,
}

fn score_drop<'de, D: serde::Deserializer<'de>>(input: D) -> Result<u32, D::Error> {
    let points = u32::deserialize(input)?;
    if points > 100 {
        return Err(serde::de::Error::custom(
            "Score drop must be between 0 and 100.",
        ));
    }
    Ok(points)
}

fn record_missed(
    tx: &Connection,
    id: i64,
    due_at: i64,
    period: i64,
    cutoff: i64,
    now: i64,
) -> Result<()> {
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
    Ok(())
}

fn configure_alerts(tx: &Connection, id: i64, settings: Option<Thresholds>) -> Result<()> {
    if let Some(settings) = settings {
        if settings.score_drop == 0 && settings.affected_pages == 0 {
            tx.execute("DELETE FROM schedule_thresholds WHERE schedule_id=?", [id])?;
        } else {
            tx.execute("INSERT INTO schedule_thresholds VALUES(?,?) ON CONFLICT(schedule_id) DO UPDATE SET settings=excluded.settings",params![id,serde_json::to_string(&settings)?])?;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Create {
    pub audit_id: String,
    pub interval_hours: i64,
    pub monitor_minutes: Option<i64>,
    pub profile_mode: Option<ProfileMode>,
    pub profile_id: Option<i64>,
    pub alerts: Option<Thresholds>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Update {
    pub enabled: Option<bool>,
    pub interval_hours: Option<i64>,
    pub monitor_minutes: Option<i64>,
    pub profile_mode: Option<ProfileMode>,
    pub profile_id: Option<i64>,
    pub alerts: Option<Thresholds>,
}

pub(crate) struct Claimed {
    pub id: i64,
    pub monitor: bool,
    pub options: AuditOptions,
    pub config: Value,
    pub profile: Option<Value>,
}

pub(crate) fn now() -> i64 {
    jiff::Timestamp::now().as_second()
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
    ProfileUnavailable,
}

pub(crate) enum UpdateOutcome {
    Updated,
    Missing,
    ProfileUnavailable,
}

fn frozen_options(url: String, profile: &Value) -> Result<AuditOptions> {
    let mut options = AuditOptions {
        url,
        crawl: true,
        ..AuditOptions::default()
    };
    if profile["effectiveOptions"].is_object() {
        let mut saved: AuditOptions = serde_json::from_value(profile["effectiveOptions"].clone())?;
        if saved.crawl && saved.seed_urls.is_empty() {
            saved.landing_pages.clear();
            saved.url = options.url;
            saved.save = true;
            saved
                .validate()
                .context("Saved audit settings are invalid")?;
            return Ok(saved);
        }
    }
    if profile["crawl"] == true {
        if let Some(max_pages) = profile.get("maxPages") {
            options.max_pages = crate::config::page_budget(max_pages)?;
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
    options.mobile = options.measure_cwv && profile["mobile"] == true;
    if let Some(budget) = profile.get("mobileBudget") {
        options.mobile_budget = serde_json::from_value(budget.clone())?;
    }
    options.discover_sitemaps = profile["discoverSitemaps"].as_bool();
    options.staging = profile["staging"] == true;
    options.ignore_crawl_delay = profile["ignoreCrawlDelay"] == true;
    options
        .validate()
        .context("Saved audit settings are invalid")?;
    Ok(options)
}

struct Resolved {
    options: AuditOptions,
    config: Value,
    provenance: Value,
}

enum ProfileSettings {
    Frozen,
    Ready(Box<Resolved>),
    Unavailable {
        name: Option<String>,
        reason: &'static str,
    },
}

fn linked_profile(profile: &Profile, url: &str) -> Result<Option<Resolved>> {
    if profiles::origin(url)? != profiles::origin(&profile.url)? {
        return Ok(None);
    }
    let mut options = profiles::apply_options(
        &AuditOptions {
            url: profile.url.clone(),
            ..AuditOptions::default()
        },
        &profile.options,
    )?;
    if !options.crawl || !options.seed_urls.is_empty() {
        return Ok(None);
    }
    options.save = true;
    let mut config = profiles::merge_config(
        &config::default_config(),
        &profile.config,
        &json!({}),
        &options.categories,
    )?;
    if let Some(depth) = profile.options.get("maxDepth") {
        config["crawler"]["max_depth"] = depth.clone();
    }
    let provenance = profile.provenance();
    Ok(Some(Resolved {
        options,
        config,
        provenance,
    }))
}

fn profile_settings(
    connection: &Connection,
    url: &str,
    selection: Selection,
) -> Result<ProfileSettings> {
    if matches!(selection, Selection::Frozen) {
        return Ok(ProfileSettings::Frozen);
    }
    let Some(profile) = profiles::select(connection, url, selection.profile_id())? else {
        return Ok(if matches!(selection, Selection::Default) {
            ProfileSettings::Frozen
        } else {
            ProfileSettings::Unavailable {
                name: None,
                reason: "The selected crawl profile is no longer available for this site.",
            }
        });
    };
    Ok(match linked_profile(&profile, url) {
        Ok(Some(settings)) => ProfileSettings::Ready(Box::new(settings)),
        Ok(None) => ProfileSettings::Unavailable {
            name: Some(profile.name),
            reason: "The selected profile must use a linked website crawl.",
        },
        Err(_) => ProfileSettings::Unavailable {
            name: Some(profile.name),
            reason: "The selected profile settings are no longer valid for this schedule.",
        },
    })
}

fn frozen_config(raw: Option<&str>) -> Result<Value> {
    let mut saved: Value = raw
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_else(|| json!({}));
    if let Some(fields) = saved.as_object_mut() {
        fields.remove("_runtime");
    }
    let mut config = config::merge_configs(&config::default_config(), &saved);
    if saved["crawler"]["discover_sitemaps"].is_null() {
        config["crawler"]["discover_sitemaps"] = json!(false);
    }
    Ok(config)
}

pub(crate) fn create(store: &Store, request: Create, now: i64) -> Result<CreateOutcome> {
    create_scoped(store, request, now, None)
}

pub(crate) fn create_scoped(
    store: &Store,
    request: Create,
    now: i64,
    required_origin: Option<&str>,
) -> Result<CreateOutcome> {
    ensure!(
        matches!(request.interval_hours, 24 | 168),
        "Choose a daily or weekly schedule."
    );
    if let Some(minutes) = request.monitor_minutes {
        ensure!(
            (15..=720).contains(&minutes),
            "Choose a 15–720 minute monitor interval."
        );
    }
    let Some(mut selection) = Selection::requested(
        request.profile_mode.unwrap_or(ProfileMode::Default),
        request.profile_id,
    ) else {
        return Ok(CreateOutcome::ProfileUnavailable);
    };
    let mut connection = store.connection()?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some((url, profile, mode, frozen_config)) = tx
        .query_row(
            "SELECT a.start_url,a.run_json,json_extract(n.result,'$.extras.crawlIndex.scope.mode'),a.config_json
             FROM audits a JOIN native_audits n USING(audit_id)
             WHERE a.audit_id=?1 AND a.status='completed'",
            [&request.audit_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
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
    let origin = profiles::origin(&url)?;
    ensure!(
        required_origin.is_none_or(|site| site == origin),
        "Schedule source does not match the authorized origin."
    );
    let profile: Value = serde_json::from_str(profile.as_deref().unwrap_or("{}"))?;
    let options = frozen_options(url, &profile)?;
    let frozen_config = if let Some(depth) = profile.get("maxDepth") {
        let mut config = self::frozen_config(frozen_config.as_deref())?;
        config["crawler"]["max_depth"] = depth.clone();
        Some(serde_json::to_string(&config)?)
    } else {
        frozen_config
    };
    if matches!(
        profile_settings(&tx, &options.url, selection)?,
        ProfileSettings::Unavailable { .. }
    ) {
        if request.profile_mode.is_some() {
            return Ok(CreateOutcome::ProfileUnavailable);
        }
        selection = Selection::Frozen;
    }
    let created = tx.execute(
        "INSERT INTO crawl_schedules(domain,origin,url,options,source_audit_id,interval_hours,next_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(origin) DO NOTHING",
        params![
            domain,
            origin,
            options.url,
            serde_json::to_string(&options)?,
            request.audit_id,
            request.interval_hours,
            now + request.monitor_minutes.map_or(request.interval_hours * 3600, |m| m * 60)
        ],
    )?;
    if created == 1 {
        let schedule_id = tx.last_insert_rowid();
        if let Some(minutes) = request.monitor_minutes {
            tx.execute(
                "INSERT INTO schedule_monitors(schedule_id,minutes) VALUES(?,?)",
                params![schedule_id, minutes],
            )?;
        }
        configure_alerts(&tx, schedule_id, request.alerts)?;
        tx.execute(
            "INSERT INTO crawl_schedule_profiles(schedule_id,mode,profile_id,frozen_config)
             VALUES(?1,?2,?3,?4)",
            params![
                schedule_id,
                selection.mode(),
                selection.profile_id(),
                frozen_config
            ],
        )?;
    }
    tx.commit()?;
    Ok(if created == 1 {
        CreateOutcome::Created
    } else {
        CreateOutcome::Existing
    })
}

pub(crate) fn update(store: &Store, id: i64, update: Update, now: i64) -> Result<UpdateOutcome> {
    update_scoped(store, id, update, now, None)
}

pub(crate) fn update_scoped(
    store: &Store,
    id: i64,
    update: Update,
    now: i64,
    required_origin: Option<&str>,
) -> Result<UpdateOutcome> {
    let selection = match (update.profile_mode, update.profile_id) {
        (None, None) => None,
        (Some(mode), id) => match Selection::requested(mode, id) {
            Some(selection) => Some(selection),
            None => return Ok(UpdateOutcome::ProfileUnavailable),
        },
        _ => return Ok(UpdateOutcome::ProfileUnavailable),
    };
    let mut connection = store.connection()?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(site) = required_origin {
        ensure!(
            tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM crawl_schedules WHERE id=?1 AND origin=?2)",
                params![id, site],
                |r| r.get::<_, bool>(0)
            )?,
            "Schedule unavailable for this origin."
        );
    }
    if let Some(selection) = selection {
        let Some(url) = tx
            .query_row("SELECT url FROM crawl_schedules WHERE id=?1", [id], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
        else {
            return Ok(UpdateOutcome::Missing);
        };
        if matches!(
            profile_settings(&tx, &url, selection)?,
            ProfileSettings::Unavailable { .. }
        ) {
            return Ok(UpdateOutcome::ProfileUnavailable);
        }
        tx.execute(
            "INSERT INTO crawl_schedule_profiles(schedule_id,mode,profile_id) VALUES(?1,?2,?3)
             ON CONFLICT(schedule_id) DO UPDATE SET mode=excluded.mode,profile_id=excluded.profile_id",
            params![id,selection.mode(),selection.profile_id()],
        )?;
    }
    if let Some(minutes) = update.monitor_minutes {
        ensure!(
            (15..=720).contains(&minutes) && update.interval_hours.is_none(),
            "Choose one monitoring interval."
        );
        tx.execute(
            "INSERT INTO schedule_monitors(schedule_id,minutes)
            SELECT id,?2 FROM crawl_schedules WHERE id=?1
            ON CONFLICT(schedule_id) DO UPDATE SET minutes=excluded.minutes",
            params![id, minutes],
        )?;
    }
    let switched = update.interval_hours.is_some()
        && tx.execute("DELETE FROM schedule_monitors WHERE schedule_id=?", [id])? > 0;
    let rows = tx.execute(
        "UPDATE crawl_schedules SET
            next_at=CASE WHEN (enabled=0 AND ?1=1) OR ?2<>interval_hours OR ?5
                         THEN MAX(COALESCE((SELECT retry_at FROM schedule_monitors WHERE schedule_id=?4),0),
                                  MAX(?3, COALESCE((SELECT MAX(due_at) FROM crawl_schedule_runs
                             WHERE schedule_id=?4), ?3)) + COALESCE((SELECT minutes*60 FROM schedule_monitors WHERE schedule_id=?4), COALESCE(?2,interval_hours)*3600))
                         ELSE next_at END,
            enabled=COALESCE(?1,enabled),
            interval_hours=COALESCE(?2,interval_hours)
         WHERE id=?4",
        params![update.enabled, update.interval_hours, now, id, switched || update.monitor_minutes.is_some()],
    )?;
    if rows == 1 {
        configure_alerts(&tx, id, update.alerts)?;
    }
    tx.commit()?;
    Ok(if rows == 1 {
        UpdateOutcome::Updated
    } else {
        UpdateOutcome::Missing
    })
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
        "SELECT s.id,s.next_at,COALESCE(m.minutes*60,s.interval_hours*3600) FROM crawl_schedules s LEFT JOIN schedule_monitors m ON m.schedule_id=s.id
         WHERE s.enabled AND s.next_at<=?1 AND COALESCE(m.retry_at,0)<=?2",
    )?;
    let cutoff = now - GRACE_SECONDS;
    let expired = stale
        .query_map([cutoff, now], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stale);
    for (id, due_at, period) in expired {
        record_missed(&tx, id, due_at, period, cutoff, now)?;
    }
    let claim = loop {
        let Some((schedule_id, due_at, period, url, options, mode, profile_id, config, monitor)) = tx
            .query_row(
                "SELECT s.id,s.next_at,COALESCE(m.minutes*60,s.interval_hours*3600),s.url,s.options,p.mode,p.profile_id,p.frozen_config,m.minutes IS NOT NULL
                 FROM crawl_schedules s LEFT JOIN crawl_schedule_profiles p ON p.schedule_id=s.id
                 LEFT JOIN schedule_monitors m ON m.schedule_id=s.id
                 WHERE s.enabled AND s.next_at<=?1 AND COALESCE(m.retry_at,0)<=?1 ORDER BY s.next_at,s.id LIMIT 1",
                [now],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<i64>>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, bool>(8)?,
                    ))
                },
            )
            .optional()?
        else {
            break None;
        };
        let selection = Selection::stored(mode.as_deref(), profile_id);
        let settings = if monitor {
            ProfileSettings::Frozen
        } else {
            profile_settings(&tx, &url, selection)?
        };
        tx.execute(
            "UPDATE crawl_schedules SET next_at=?1 WHERE id=?2",
            params![if monitor { now } else { due_at } + period, schedule_id],
        )?;
        let (options, config, profile) = match settings {
            ProfileSettings::Ready(resolved) => {
                (resolved.options, resolved.config, Some(resolved.provenance))
            }
            ProfileSettings::Frozen if monitor => (
                AuditOptions {
                    url,
                    ..AuditOptions::default()
                },
                Value::Null,
                None,
            ),
            ProfileSettings::Frozen => (
                serde_json::from_str(&options)?,
                frozen_config(config.as_deref())?,
                None,
            ),
            ProfileSettings::Unavailable { reason, .. } => {
                tx.execute(
                    "INSERT INTO crawl_schedule_runs(schedule_id,due_at,status,finished_at,error)
                     VALUES(?1,?2,'failed',?3,?4)",
                    params![schedule_id, due_at, now, reason],
                )?;
                continue;
            }
        };
        tx.execute(
            "INSERT INTO crawl_schedule_runs(schedule_id,due_at,status) VALUES(?1,?2,'running')",
            params![schedule_id, due_at],
        )?;
        break Some(Claimed {
            id: tx.last_insert_rowid(),
            monitor,
            options,
            config,
            profile,
        });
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

#[cfg(test)]
pub(crate) fn save_result(
    store: &Store,
    id: i64,
    result: &Value,
    config: &Value,
) -> Result<String> {
    save_report(store, id, result, config, |conn, audit_id| {
        storage::insert_record(conn, audit_id, result, "schedule", None, Some(config))
    })
}

pub(crate) fn save_spooled_result(
    store: &Store,
    id: i64,
    result: &crate::engine::SpooledAudit,
    config: &Value,
) -> Result<String> {
    let saved = save_report(store, id, &result.header, config, |conn, audit_id| {
        storage::insert_spooled_record(conn, audit_id, result, "schedule", None, Some(config))
    })?;
    result.published()?;
    Ok(saved)
}

fn save_report(
    store: &Store,
    id: i64,
    header: &Value,
    config: &Value,
    insert: impl FnOnce(&Connection, &str) -> Result<()>,
) -> Result<String> {
    let mut conn = store.connection()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let audit_id = storage::id();
    insert(&tx, &audit_id)?;
    let regression = compare(&tx, id, &audit_id, header, config)?;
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
    config: &Value,
) -> Result<Option<(String, i64, i64)>> {
    if result["completionState"] != "completed" {
        return Ok(None);
    }
    let Some(current_score) = result["overallScore"].as_i64() else {
        return Ok(None);
    };
    if !storage::has_comparable_history_score_scope(result) {
        return Ok(None);
    }
    let Some((baseline, score, profile, url, baseline_config, no_scored_results, baseline_scope_known, baseline_weighted)) = conn.query_row(
        "SELECT a.audit_id,a.overall_score,a.run_json,a.start_url,a.config_json,
            COALESCE(a.passed_count=0 AND a.warning_count=0 AND a.failed_count=0, 0),
            CASE WHEN (a.run_json ->> '$.scoringVersion') >= 10 THEN COALESCE(
                json_extract(n.result,'$.scoreReliability.state')='measured'
                    AND json_extract(n.result,'$.scoreReliability.notApplicablePages') IS 0
                    AND json_extract(n.result,'$.scoreReliability.crawlScopeLimited') IS NOT 1,0
            ) ELSE 1 END,
            (a.extras_json ->> '$.scoringMethod') IS 'weighted'
         FROM crawl_schedule_runs this JOIN crawl_schedules schedule ON schedule.id=this.schedule_id
         JOIN audits a ON a.audit_id=COALESCE((
             SELECT earlier.audit_id FROM crawl_schedule_runs earlier JOIN native_audits n ON n.audit_id=earlier.audit_id
             WHERE earlier.schedule_id=this.schedule_id AND earlier.due_at<this.due_at AND earlier.status='completed'
                 AND json_extract(n.result,'$.completionState')='completed'
             ORDER BY earlier.due_at DESC LIMIT 1
         ), schedule.source_audit_id)
         JOIN native_audits n ON n.audit_id=a.audit_id
         WHERE this.id=?1 AND json_extract(n.result,'$.coverage.detail') IS NOT 'aggregated' AND json_extract(n.result,'$.completionState')='completed' AND a.source IS NOT 'mcp'",
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, bool>(5)?,
            r.get::<_, bool>(6)?, r.get::<_, bool>(7)?)),
    ).optional()? else {
        return Ok(None);
    };
    let profile: Value = serde_json::from_str(profile.as_deref().unwrap_or("null"))?;
    let baseline_config = frozen_config(baseline_config.as_deref())?;
    if profile["scoringVersion"].as_u64().is_none()
        || result["coverage"]["detail"] == "aggregated"
        || score == storage::UNAVAILABLE_SCORE
        || !baseline_scope_known
        || baseline_weighted != crate::reports::is_weighted_scoring_report(result)
        || storage::is_unmeasured_zero(score, profile["scoringVersion"].as_u64(), no_scored_results)
        || !profile.is_object()
        || result["url"] != url
        || !storage::compare_run_profiles(&profile, &result["run"]).is_empty()
        || [
            "crawler",
            "external_links",
            "rules",
            "rule_options",
            "custom",
        ]
        .iter()
        .any(|key| baseline_config[*key] != config[*key])
    {
        return Ok(None);
    }
    let delta = current_score - score;
    let settings:Option<String>=conn.query_row("SELECT t.settings FROM schedule_thresholds t JOIN crawl_schedule_runs r USING(schedule_id) WHERE r.id=?",[id],|r|r.get(0)).optional()?;
    let mut changes=conn.prepare(
        "WITH changes AS (
            SELECT current.rule_id rule,current.page_url url,previous.status prior,current.status outcome
            FROM audits curr JOIN audit_results current ON current.audit_id=curr.id
            JOIN audits prev ON prev.audit_id=?2
            JOIN audit_results previous ON previous.audit_id=prev.id
                AND previous.rule_id=current.rule_id AND previous.page_url_hash=current.page_url_hash
                AND previous.page_url=current.page_url
            WHERE curr.audit_id=?1
                AND COALESCE(current.advisory,0)=0 AND COALESCE(previous.advisory,0)=0
                AND COALESCE(current.weight,1)>0 AND COALESCE(previous.weight,1)>0
                AND ((current.status='fail' AND previous.status IN ('pass','warn'))
                    OR (current.status='warn' AND previous.status='pass'))
        )
        SELECT count(DISTINCT rule),count(DISTINCT url),
          CASE WHEN ?3 THEN (SELECT json_group_array(json_object('rule',rule,'url',url,'before',prior,'after',outcome,'pages',pages))
           FROM (SELECT *,count(*) OVER(PARTITION BY rule) pages FROM changes
           ORDER BY outcome='fail' DESC,pages DESC,rule,url LIMIT 20)) END
        FROM changes")?;
    let (observed_regressions, pages, samples): (i64, u32, Option<String>) = changes
        .query_row(params![audit_id, baseline, settings.is_some()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    if let Some(settings) = settings {
        let thresholds: Thresholds = serde_json::from_str(&settings)?;
        if (thresholds.score_drop > 0 && delta <= -i64::from(thresholds.score_drop))
            || (thresholds.affected_pages > 0 && pages >= thresholds.affected_pages)
        {
            let samples: Value =
                serde_json::from_str(samples.as_deref().context("Missing regression evidence")?)?;
            let alert = json!({"thresholds":thresholds,"affectedPages":pages,"examples":samples});
            conn.execute(
                "INSERT INTO schedule_alerts VALUES(?,?)",
                params![id, alert.to_string()],
            )?;
        }
    }
    Ok(Some((baseline, delta, observed_regressions)))
}

pub(crate) fn list(store: &Store) -> Result<Vec<Value>> {
    let conn = store.connection()?;
    let mut schedules = conn.prepare(
        "SELECT s.id,s.domain,s.url,s.interval_hours,s.enabled,MAX(s.next_at,COALESCE((SELECT retry_at FROM schedule_monitors WHERE schedule_id=s.id),0)),s.origin,p.mode,p.profile_id,
            (SELECT settings FROM schedule_thresholds WHERE schedule_id=s.id),
            (SELECT minutes FROM schedule_monitors WHERE schedule_id=s.id),
            (SELECT r.finished_at FROM crawl_schedule_runs r JOIN monitor_observations o ON o.run_id=r.id
                WHERE r.schedule_id=s.id ORDER BY r.due_at DESC LIMIT 1)
         FROM crawl_schedules s LEFT JOIN crawl_schedule_profiles p ON p.schedule_id=s.id
         ORDER BY s.domain,s.origin",
    )?;
    let mut runs = conn.prepare(
        "SELECT r.due_at,r.status,r.missed_count,r.finished_at,r.audit_id,r.baseline_id,
                CASE WHEN EXISTS (
                    SELECT 1 FROM audits a WHERE a.audit_id IN (r.audit_id,r.baseline_id)
                    AND json_type(a.run_json,'$.scoringVersion')='integer'
                    AND (a.run_json ->> '$.scoringVersion') IN (8,9)
                    AND a.overall_score=0 AND a.passed_count=0 AND a.warning_count=0 AND a.failed_count=0
                ) THEN NULL ELSE r.score_delta END,r.regressed_rules,r.error,
                CASE WHEN r.baseline_id IS NOT NULL AND r.audit_id IS NOT NULL THEN (SELECT evidence FROM schedule_alerts WHERE run_id=r.id) END,
                (SELECT summary FROM monitor_observations WHERE run_id=r.id)
         FROM crawl_schedule_runs r WHERE r.schedule_id=?1 ORDER BY r.due_at DESC LIMIT ?2",
    )?;
    let mut results = Vec::new();
    let rows = schedules.query_map([], |row| {
        let id = row.get::<_, i64>(0)?;
        let url: String = row.get(2)?;
        let mode: Option<String> = row.get(7)?;
        let selection = Selection::stored(mode.as_deref(), row.get(8)?);
        Ok((
            id,
            url.clone(),
            selection,
            json!({
                "id":id,"domain":row.get::<_,String>(1)?,"url":url,"sourceUrl":url,"origin":row.get::<_,String>(6)?,
                "intervalHours":row.get::<_,i64>(3)?,"enabled":row.get::<_,bool>(4)?,
                "nextAt":date(row.get(5)?),"profileMode":selection.mode(),"profileId":selection.profile_id(),
                "alerts":row.get::<_,Option<String>>(9)?,
                "monitorMinutes":row.get::<_,Option<i64>>(10)?, "lastCheck":date(row.get(11)?),
                "profileName":null,"profileAvailable":false,
            }),
        ))
    })?;
    for row in rows {
        let (id, url, selection, mut schedule) = row?;
        if schedule["monitorMinutes"].is_null() {
            match profile_settings(&conn, &url, selection)? {
                ProfileSettings::Ready(resolved) => {
                    schedule["url"] = json!(resolved.options.url);
                    schedule["profileName"] = resolved.provenance["name"].clone();
                    schedule["profileAvailable"] = json!(true);
                    schedule["profile"] = resolved.provenance;
                }
                ProfileSettings::Unavailable { name, reason } => {
                    schedule["profileName"] = json!(name);
                    schedule["profileError"] = json!(reason);
                }
                ProfileSettings::Frozen => {}
            }
        }
        schedule["alerts"] = serde_json::from_str(schedule["alerts"].as_str().unwrap_or("null"))?;
        let mut outcomes = runs.query_map(params![id, HISTORY_LIMIT], |row| {
            Ok(json!({
                "dueAt":date(row.get(0)?),"status":row.get::<_,String>(1)?,
                "missedCount":row.get::<_,Option<i64>>(2)?,"finishedAt":date(row.get(3)?),
                "auditId":row.get::<_,Option<String>>(4)?,"baselineId":row.get::<_,Option<String>>(5)?,
                "scoreDelta":row.get::<_,Option<i64>>(6)?,"regressedRules":row.get::<_,Option<i64>>(7)?,
                "error":row.get::<_,Option<String>>(8)?,"alert":row.get::<_,Option<String>>(9)?,
                "monitorResult":row.get::<_,Option<String>>(10)?,
            }))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        for run in &mut outcomes {
            run["alert"] = serde_json::from_str(run["alert"].as_str().unwrap_or("null"))?;
        }
        schedule["runs"] = Value::Array(outcomes);
        results.push(schedule);
    }
    Ok(results)
}

fn date(seconds: Option<i64>) -> Option<String> {
    jiff::Timestamp::from_second(seconds?)
        .ok()
        .map(|time| time.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine;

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
        // These synthetic archives predate the score-reliability fields.
        let mut run = AuditOptions {
            crawl: true,
            max_pages: 10,
            measure_cwv: false,
            ..AuditOptions::default()
        }
        .profile();
        run["scoringVersion"] = json!(9);
        json!({
            "url":"https://example.com/",
            "crawledPages":2, "overallScore":score, "completionState":"completed",
            "run":run,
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
            create(store, request(baseline.clone(), 24), START).unwrap(),
            CreateOutcome::Created
        ));
        baseline
    }

    fn request(audit_id: String, interval_hours: i64) -> Create {
        Create {
            audit_id,
            interval_hours,
            monitor_minutes: None,
            profile_mode: None,
            alerts: None,
            profile_id: None,
        }
    }

    fn profile_input(value: Value) -> profiles::ProfileInput {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn scoped_schedule_writes_check_the_source_and_target_before_mutation() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let baseline = store.save(&report("pass", 93), "dashboard").unwrap();
        let wrong = Some("https://other.example");
        assert!(create_scoped(store, request(baseline.clone(), 24), START, wrong).is_err());
        assert!(list(store).unwrap().is_empty());
        assert!(matches!(
            create_scoped(
                store,
                request(baseline, 24),
                START,
                Some("https://example.com")
            )
            .unwrap(),
            CreateOutcome::Created
        ));
        let update = serde_json::from_value(json!({"enabled":false})).unwrap();
        assert!(update_scoped(store, 1, update, START, wrong).is_err());
        assert_eq!(list(store).unwrap()[0]["enabled"], true);
    }

    #[test]
    fn a_schedule_keeps_sitemap_discovery_from_its_source_report() {
        let fixture = Fixture::new();
        let mut baseline = report("pass", 93);
        baseline["run"]["discoverSitemaps"] = json!(true);
        baseline["run"]["discoverJavascript"] = json!(true);
        let audit_id = fixture.store.save(&baseline, "dashboard").unwrap();
        assert!(matches!(
            create(&fixture.store, request(audit_id, 24), START).unwrap(),
            CreateOutcome::Created
        ));
        let next = claim_due(&fixture.store, START + 24 * 3600)
            .unwrap()
            .unwrap();
        assert_eq!(next.options.discover_sitemaps, Some(true));
        assert!(next.options.measure_cwv);
    }

    #[test]
    fn schedules_keep_depth_from_frozen_reports_and_saved_profiles() {
        for mode in [
            ProfileMode::Frozen,
            ProfileMode::Default,
            ProfileMode::Named,
        ] {
            let fixture = Fixture::new();
            let store = &fixture.store;
            let profile = profiles::create(
                store,
                profile_input(json!({
                    "url":"https://example.com/","name":"Bounded","isDefault":true,
                    "options":{"crawl":true,"maxDepth":0}
                })),
            )
            .unwrap();
            let mut baseline = report("pass", 93);
            baseline["run"]["maxDepth"] = json!(2);
            let mut scheduled = request(store.save(&baseline, "dashboard").unwrap(), 24);
            scheduled.profile_mode = Some(mode);
            if matches!(mode, ProfileMode::Named) {
                scheduled.profile_id = Some(profile.id);
            }
            assert!(matches!(
                create(store, scheduled, START).unwrap(),
                CreateOutcome::Created
            ));
            let pending = claim_due(store, START + DAY).unwrap().unwrap();
            let expected = if matches!(mode, ProfileMode::Frozen) {
                2
            } else {
                0
            };
            assert_eq!(
                pending.options.crawl_depth_limit(&pending.config),
                Some(expected)
            );
        }
    }

    #[test]
    fn monitor_skips_gaps_and_only_compares_successful_checks() -> Result<()> {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let mut req = request(store.save(&report("pass", 93), "dashboard")?, 24);
        req.monitor_minutes = Some(15);
        create(store, req, START)?;
        let _lease = audit_lock(store)?.unwrap();
        let tick = |i: i64| START + i * 900;
        assert!(claim_due(store, tick(1) - 1)?.is_none());
        for (i, flags, label) in [(1, 0, "No noindex"), (2, 1, "New"), (3, 1, "Persistent")] {
            let claim = claim_due(store, tick(i))?.unwrap();
            assert!(claim.monitor);
            monitor::finish(store, claim.id, tick(i) + 2, Ok(flags), 0)?;
            assert!(
                list(store)?[0]["runs"][0]["monitorResult"]
                    .as_str()
                    .unwrap()
                    .starts_with(label)
            );
        }
        let claim = claim_due(store, tick(4))?.unwrap();
        monitor::finish(
            store,
            claim.id,
            tick(4) + 2,
            Err(anyhow::anyhow!("HTTP 429")),
            3600,
        )?;
        let rows = list(store)?;
        assert_eq!(rows[0]["lastCheck"], json!(date(Some(tick(3) + 2))));
        assert_eq!(rows[0]["runs"][0]["status"], "failed");
        assert_eq!(rows[0]["nextAt"], json!(date(Some(tick(9)))));
        assert!(claim_due(store, tick(8))?.is_none());
        let next = claim_due(store, tick(9))?.unwrap();
        monitor::finish(store, next.id, tick(10) + 1, Ok(0), 0)?;
        assert!(claim_due(store, tick(10) + 1)?.is_none());
        let rows = list(store)?;
        let runs = rows[0]["runs"].as_array().unwrap();
        assert_eq!(runs[0]["missedCount"], 1);
        assert_eq!(runs[1]["monitorResult"], "Recovered · noindex");
        assert_eq!(runs[2]["missedCount"], 4);
        assert!(claim_due(store, tick(30) + 295)?.is_some());
        assert_eq!(list(store)?[0]["nextAt"], json!(date(Some(tick(31) + 295))));
        assert_eq!(list(store)?[0]["runs"][1]["missedCount"], 19);
        Ok(())
    }

    #[test]
    fn a_schedule_skips_stale_slots_and_recovers_interrupted_runs() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let seed = create_daily(store);
        assert!(matches!(
            create(store, request(seed, 168), START).unwrap(),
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
        assert!(matches!(
            update(
                store,
                id,
                Update {
                    monitor_minutes: None,
                    enabled: Some(false),
                    interval_hours: None,
                    profile_mode: None,
                    alerts: None,
                    profile_id: None,
                },
                due + 30
            )
            .unwrap(),
            UpdateOutcome::Updated
        ));
        assert!(claim_due(store, due + 3 * DAY).unwrap().is_none());
        assert!(matches!(
            update(
                store,
                id,
                Update {
                    monitor_minutes: None,
                    enabled: Some(true),
                    interval_hours: Some(168),
                    profile_mode: None,
                    alerts: None,
                    profile_id: None,
                },
                due + 3 * DAY
            )
            .unwrap(),
            UpdateOutcome::Updated
        ));
        let rows = list(store).unwrap();
        assert_eq!(rows[0]["nextAt"], json!(date(Some(due + 10 * DAY))));
        assert_eq!(rows[0]["intervalHours"], 168);
        assert_eq!(rows[0]["runs"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn deleting_either_report_removes_alert_evidence() -> Result<()> {
        for delete_baseline in [true, false] {
            let fixture = Fixture::new();
            let store = &fixture.store;
            let baseline = create_daily(store);
            let _lease = audit_lock(store)?.unwrap();
            let scheduled = list(store)?[0]["id"].as_i64().unwrap();
            update(
                store,
                scheduled,
                serde_json::from_value(json!({"alerts":{"scoreDrop":3}}))?,
                START,
            )?;
            let run = claim_due(store, START + DAY)?.unwrap();
            let current = save_result(store, run.id, &report("warn", 90), &run.config)?;
            assert!(list(store)?[0]["runs"][0]["alert"].is_object());
            assert!(store.delete(if delete_baseline { &baseline } else { &current })?);
            let row = &list(store)?[0]["runs"][0];
            assert!(
                row["alert"].is_null()
                    && row["regressedRules"].is_null()
                    && row["scoreDelta"].is_null()
            );
            assert!(
                !store
                    .connection()?
                    .prepare("SELECT 1 FROM schedule_alerts")?
                    .exists([])?
            );
        }
        Ok(())
    }

    #[test]
    fn alerts_require_matching_measured_evidence_and_explicit_thresholds() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let baseline = create_daily(store);
        let _lease = audit_lock(store).unwrap().unwrap();
        let scheduled = list(store).unwrap()[0]["id"].as_i64().unwrap();
        let patch = |v: Value| {
            update(
                store,
                scheduled,
                serde_json::from_value(json!({"alerts":v}))?,
                START,
            )
        };
        assert!(patch(json!({"scoreDrop":101})).is_err());
        patch(json!({"affectedPages":1})).unwrap();
        let run = claim_due(store, START + DAY).unwrap().unwrap();
        let id = save_result(store, run.id, &report("warn", 90), &run.config).unwrap();
        let first = &list(store).unwrap()[0]["runs"][0];
        assert_eq!(first["baselineId"], baseline);
        assert_eq!(first["auditId"], id);
        assert_eq!(first["alert"]["affectedPages"], 1);
        assert_eq!(first["alert"]["examples"][0]["rule"], "core-title-present");
        assert_eq!(first["alert"]["examples"][0]["url"], "https://example.com/");
        patch(json!({"scoreDrop":5})).unwrap();
        let run = claim_due(store, START + 2 * DAY).unwrap().unwrap();
        let mut missing = report("fail", 50);
        missing["coverage"] = json!({"detail":"aggregated"});
        save_result(store, run.id, &missing, &run.config).unwrap();
        let second = &list(store).unwrap()[0]["runs"][0];
        assert!(second["alert"].is_null() && second["regressedRules"].is_null());
        patch(json!({})).unwrap();
        assert!(list(store).unwrap()[0]["alerts"].is_null());
    }

    #[test]
    fn one_commit_saves_the_audit_and_observed_regressions() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let baseline = create_daily(store);
        let _lease = audit_lock(store).unwrap().unwrap();
        let first = claim_due(store, START + DAY).unwrap().unwrap();
        let affected = report("fail", 81);
        let id = save_result(store, first.id, &affected, &first.config).unwrap();
        assert_eq!(store.raw(&id).unwrap()["overallScore"], 81);
        assert_eq!(store.report(&id).unwrap()["audit"]["source"], "schedule");
        let rows = list(store).unwrap();
        let run = &rows[0]["runs"][0];
        assert_eq!(run["auditId"], id);
        assert_eq!(run["baselineId"], baseline);
        assert_eq!(run["regressedRules"], 1);
        assert_eq!(run["scoreDelta"], -12);
        assert!(run["alert"].is_null());
        assert!(save_result(store, first.id, &affected, &first.config).is_err());
        assert_eq!(store.list(None, 10, 0).unwrap().len(), 2);

        let second = claim_due(store, START + DAY * 2).unwrap().unwrap();
        let unchanged = save_result(store, second.id, &affected, &second.config).unwrap();
        let rows = list(store).unwrap();
        let run = &rows[0]["runs"][0];
        assert_eq!(run["auditId"], unchanged);
        assert_eq!(run["baselineId"], id);
        assert_eq!(run["regressedRules"], 0);
    }

    #[test]
    fn staged_schedule_save_keeps_findings_and_rolls_back_duplicate_completion() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let mut baseline_report = report("pass", 93);
        let options = AuditOptions {
            url: baseline_report["url"].as_str().unwrap().to_owned(),
            crawl: true,
            ..AuditOptions::default()
        };
        let mut config = config::default_config();
        config["rules"]["enable"] = json!(["core-title-present"]);
        let mut pages = crate::engine::pipeline::PageSpool::new().unwrap();
        pages
            .append(crate::context::Context::from_html(
                &options.url,
                "<html><body>Missing title</body></html>",
            ))
            .unwrap();
        let audit = crate::engine::analyze_spooled_contexts(
            &options,
            &config,
            crate::engine::SpoolCollected {
                pages,
                attempted: 1,
                failures: 0,
                crawl_report: json!({}),
                page_records: crate::crawl_inventory::Inventory::new().unwrap(),
                crawl_snapshot: None,
            },
            std::sync::Arc::default(),
            |_| {},
        )
        .unwrap();
        baseline_report["run"] = audit.header["run"].clone();
        baseline_report["scoringCategoryWeights"] = audit.header["scoringCategoryWeights"].clone();
        baseline_report["scoreReliability"] =
            json!({"state":"measured","measuredPages":2,"notApplicablePages":0});
        let baseline = store
            .save_with(&baseline_report, "dashboard", None, Some(&config))
            .unwrap();
        assert!(matches!(
            create(store, request(baseline.clone(), 24), START).unwrap(),
            CreateOutcome::Created
        ));
        let _lease = audit_lock(store).unwrap().unwrap();
        let claim = claim_due(store, START + DAY).unwrap().unwrap();
        assert_eq!(audit.header["scoreReliability"]["state"], "incomplete");
        assert_eq!(
            audit.header["scoreReliability"]["restrictedRuleSelection"],
            true
        );
        let id = save_spooled_result(store, claim.id, &audit, &claim.config).unwrap();
        assert_eq!(store.raw(&id).unwrap(), audit.to_value().unwrap());
        let history = list(store).unwrap();
        assert_eq!(history[0]["runs"][0]["auditId"], id);
        assert!(history[0]["runs"][0]["baselineId"].is_null());
        assert!(history[0]["runs"][0]["scoreDelta"].is_null());
        assert!(history[0]["runs"][0]["regressedRules"].is_null());
        assert!(save_spooled_result(store, claim.id, &audit, &claim.config).is_err());
        assert_eq!(store.list(None, 10, 0).unwrap().len(), 2);
    }

    #[test]
    fn scheduled_comparison_requires_a_measured_zero_baseline() {
        for (status, fail_count, expected_delta) in
            [("not-measured", 0, Value::Null), ("fail", 1, json!(100))]
        {
            let fixture = Fixture::new();
            let store = &fixture.store;
            let mut baseline = report(status, 0);
            baseline["categoryResults"][0]["results"]
                .as_array_mut()
                .unwrap()
                .truncate(1);
            baseline["categoryResults"][0]["failCount"] = json!(fail_count);
            let baseline = store.save(&baseline, "dashboard").unwrap();
            assert!(matches!(
                create(store, request(baseline.clone(), 24), START).unwrap(),
                CreateOutcome::Created
            ));

            let due = claim_due(store, START + DAY).unwrap().unwrap();
            let mut current = report("pass", 100);
            current["categoryResults"][0]["results"]
                .as_array_mut()
                .unwrap()
                .truncate(1);
            current["categoryResults"][0]["passCount"] = json!(1);
            save_result(store, due.id, &current, &due.config).unwrap();
            let schedules = list(store).unwrap();
            assert_eq!(schedules[0]["runs"][0]["scoreDelta"], expected_delta);
            assert_eq!(store.raw(&baseline).unwrap()["overallScore"], 0);
            if status == "not-measured" {
                let connection = store.connection().unwrap();
                connection
                    .execute(
                        "UPDATE crawl_schedule_runs SET baseline_id=?1, score_delta=100 WHERE id=?2",
                        params![baseline, due.id],
                    )
                    .unwrap();
                let archived_delta: i64 = connection
                    .query_row(
                        "SELECT score_delta FROM crawl_schedule_runs WHERE id=?1",
                        [due.id],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(archived_delta, 100);
                assert!(list(store).unwrap()[0]["runs"][0]["scoreDelta"].is_null());
            }
        }
    }

    #[test]
    fn scheduled_model_ten_comparison_keeps_verified_blocked_zero() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let mut baseline = report("fail", 0);
        baseline["run"]["scoringVersion"] = json!(engine::SCORING_VERSION);
        baseline["scoringCategoryWeights"] = json!({"core":1});
        baseline["categoryResults"][0]["results"][0]["advisory"] = json!(true);
        baseline["categoryResults"][0]["results"][0]["weight"] = json!(0);
        baseline["scoreReliability"] =
            json!({"state":"measured","blockedPages":1,"notApplicablePages":0});
        let id = store.save(&baseline, "dashboard").unwrap();
        assert!(matches!(
            create(store, request(id.clone(), 24), START).unwrap(),
            CreateOutcome::Created
        ));
        let _lease = audit_lock(store).unwrap().unwrap();
        let due = claim_due(store, START + DAY).unwrap().unwrap();
        let mut current = report("pass", 100);
        current["run"]["scoringVersion"] = json!(engine::SCORING_VERSION);
        current["scoringCategoryWeights"] = json!({"core":1});
        current["categoryResults"][0]["passCount"] = json!(1);
        current["scoreReliability"] =
            json!({"state":"measured","measuredPages":2,"notApplicablePages":0});
        save_result(store, due.id, &current, &due.config).unwrap();
        let schedules = list(store).unwrap();
        assert_eq!(schedules[0]["runs"][0]["baselineId"], id);
        assert_eq!(schedules[0]["runs"][0]["scoreDelta"], 100);

        let due = claim_due(store, START + 2 * DAY).unwrap().unwrap();
        let mut excluded = current.clone();
        excluded["scoreReliability"]["notApplicablePages"] = json!(1);
        excluded["scoreReliability"]["measuredPages"] = json!(1);
        save_result(store, due.id, &excluded, &due.config).unwrap();
        assert!(list(store).unwrap()[0]["runs"][0]["scoreDelta"].is_null());

        let due = claim_due(store, START + 3 * DAY).unwrap().unwrap();
        save_result(store, due.id, &current, &due.config).unwrap();
        assert!(list(store).unwrap()[0]["runs"][0]["scoreDelta"].is_null());
    }

    #[test]
    fn default_profile_claims_are_immutable_and_follow_edits_on_the_next_run() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let profile = profiles::create(
            store,
            profile_input(json!({
                "url":"https://example.com/start","name":"Weekday","isDefault":true,
                "options":{"crawl":true,"maxPages":7,"concurrency":2},
                "config":{"crawler":{"exclude":["/private/**"]},"rules":{"enable":["core-title-present"]}}
            })),
        ).unwrap();
        let baseline = create_daily(store);
        assert_eq!(list(store).unwrap()[0]["url"], "https://example.com/start");
        let pending = claim_due(store, START + DAY).unwrap().unwrap();
        assert_eq!(pending.options.url, profile.url);
        assert_eq!(pending.options.max_pages, 7);
        assert_eq!(pending.options.concurrency, 2);
        assert_eq!(pending.config["crawler"]["exclude"], json!(["/private/**"]));
        assert_eq!(pending.profile.as_ref().unwrap()["name"], "Weekday");

        profiles::update(
            store,
            profile.id,
            profile_input(json!({
                "url":"https://example.com/new-entry","name":"Edited",
                "options":{"crawl":true,"maxPages":13,"concurrency":4},
                "config":{"crawler":{"exclude":["/new/**"]}}
            })),
        )
        .unwrap()
        .unwrap();
        let mut affected = report("fail", 81);
        affected["url"] = json!(pending.options.url);
        affected["run"] = pending.options.profile();
        let id = save_result(store, pending.id, &affected, &pending.config).unwrap();
        assert_eq!(
            store
                .validation_record(&id)
                .unwrap()
                .unwrap()
                .config
                .unwrap()["crawler"]["exclude"],
            json!(["/private/**"])
        );
        assert_eq!(store.raw(&baseline).unwrap()["run"]["maxPages"], 10);
        assert_eq!(
            list(store).unwrap()[0]["runs"][0]["baselineId"],
            Value::Null
        );

        let next = claim_due(store, START + 2 * DAY).unwrap().unwrap();
        assert_eq!(next.options.url, "https://example.com/new-entry");
        assert_eq!(next.options.max_pages, 13);
        assert_eq!(next.config["crawler"]["exclude"], json!(["/new/**"]));
        assert_eq!(next.profile.unwrap()["name"], "Edited");
    }

    #[test]
    fn deleting_a_named_profile_fails_closed_without_stalling_another_origin() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let profile = profiles::create(
            store,
            profile_input(json!({
                "url":"https://example.com/","name":"Named",
                "options":{"crawl":true,"maxPages":9}
            })),
        )
        .unwrap();
        let first = store.save(&report("pass", 93), "dashboard").unwrap();
        let mut named = request(first, 24);
        named.profile_mode = Some(ProfileMode::Named);
        named.profile_id = Some(profile.id);
        assert!(matches!(
            create(store, named, START).unwrap(),
            CreateOutcome::Created
        ));

        let mut other = report("pass", 93);
        other["url"] = json!("https://example.com:8443/");
        let other_id = store.save(&other, "dashboard").unwrap();
        let mut wrong = request(other_id.clone(), 24);
        wrong.profile_mode = Some(ProfileMode::Named);
        wrong.profile_id = Some(profile.id);
        assert!(matches!(
            create(store, wrong, START).unwrap(),
            CreateOutcome::ProfileUnavailable
        ));
        assert!(matches!(
            create(store, request(other_id, 24), START).unwrap(),
            CreateOutcome::Created
        ));

        profiles::delete(store, profile.id).unwrap();
        let next = claim_due(store, START + DAY).unwrap().unwrap();
        assert_eq!(next.options.url, "https://example.com:8443/");
        let schedules = list(store).unwrap();
        let failed = &schedules[0];
        assert_eq!(failed["profileMode"], "named");
        assert_eq!(failed["profileId"], profile.id);
        assert_eq!(failed["profileAvailable"], false);
        assert_eq!(failed["runs"][0]["status"], "failed");
        assert_eq!(failed["nextAt"], json!(date(Some(START + 2 * DAY))));
    }

    #[test]
    fn an_ineligible_default_cannot_broaden_scope_and_binding_can_be_repaired() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let profile = profiles::create(
            store,
            profile_input(json!({
                "url":"https://example.com/","name":"Default crawl","isDefault":true,
                "options":{"crawl":true,"maxPages":7}
            })),
        )
        .unwrap();
        create_daily(store);
        profiles::update(
            store,
            profile.id,
            profile_input(json!({
                "options":{"crawl":false}
            })),
        )
        .unwrap()
        .unwrap();
        assert!(claim_due(store, START + DAY).unwrap().is_none());
        let failed = &list(store).unwrap()[0];
        assert_eq!(failed["profileMode"], "default");
        assert_eq!(failed["runs"][0]["status"], "failed");
        assert_eq!(
            failed["profileError"],
            "The selected profile must use a linked website crawl."
        );
        let id = failed["id"].as_i64().unwrap();
        assert!(matches!(
            update(
                store,
                id,
                Update {
                    monitor_minutes: None,
                    enabled: None,
                    interval_hours: None,
                    profile_mode: Some(ProfileMode::Frozen),
                    alerts: None,
                    profile_id: None,
                },
                START + DAY
            )
            .unwrap(),
            UpdateOutcome::Updated
        ));
        assert_eq!(list(store).unwrap()[0]["nextAt"], failed["nextAt"]);
        let next = claim_due(store, START + 2 * DAY).unwrap().unwrap();
        assert_eq!(next.options.max_pages, 10);
        assert!(next.profile.is_none());
    }

    #[test]
    fn legacy_schedule_migration_preserves_ids_and_keeps_settings_frozen() {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let baseline = store.save(&report("pass", 93), "dashboard").unwrap();
        let connection = store.connection().unwrap();
        connection
            .pragma_update(None, "foreign_keys", false)
            .unwrap();
        connection.execute_batch(
            "DROP TABLE crawl_schedules;
             CREATE TABLE crawl_schedules (
                 id INTEGER PRIMARY KEY, domain TEXT NOT NULL UNIQUE, url TEXT NOT NULL,
                 options TEXT NOT NULL, source_audit_id TEXT REFERENCES audits(audit_id) ON DELETE SET NULL,
                 interval_hours INTEGER NOT NULL CHECK(interval_hours IN (24,168)),
                 enabled INTEGER NOT NULL DEFAULT 1,next_at INTEGER NOT NULL);",
        ).unwrap();
        connection.execute(
            "INSERT INTO crawl_schedules VALUES(41,'example.com','https://example.com/',?1,?2,24,1,?3)",
            params![serde_json::to_string(&AuditOptions{url:"https://example.com/".into(), crawl:true,
                 max_pages:12,..AuditOptions::default()}).unwrap(), baseline, START + DAY],
        ).unwrap();
        connection.execute(
            "INSERT INTO crawl_schedule_runs(id,schedule_id,due_at,status,audit_id) VALUES(73,41,?1,'completed',?2)",
            params![START, baseline],
        ).unwrap();
        drop(connection);
        profiles::create(
            store,
            profile_input(json!({
                "url":"https://example.com/new","name":"New default","isDefault":true,
                "options":{"crawl":true,"maxPages":7}
            })),
        )
        .unwrap();
        let schedules = list(store).unwrap();
        assert_eq!(schedules[0]["id"], 41);
        assert_eq!(schedules[0]["origin"], "https://example.com");
        assert_eq!(schedules[0]["profileMode"], "frozen");
        assert_eq!(schedules[0]["runs"][0]["auditId"], baseline);
        let stored = store.connection().unwrap();
        assert_eq!(
            stored
                .query_row(
                    "SELECT id FROM crawl_schedule_runs WHERE schedule_id=41",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            73
        );
        assert!(
            stored
                .query_row("PRAGMA foreign_keys", [], |row| row.get::<_, bool>(0))
                .unwrap()
        );
        let next = claim_due(store, START + DAY).unwrap().unwrap();
        assert_eq!(next.options.url, "https://example.com/");
        assert_eq!(next.options.max_pages, 12);
        assert!(next.profile.is_none());
    }
}
