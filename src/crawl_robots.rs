//! Store observations once per origin. Only the active policy and one list
//! matcher are resident. Readers reserve space before loading a body.
use super::{robots_lines, CrawlOptions, RobotsMatcher};
use crate::{
    context::{Context, Fetcher, RequestOptions},
    resource::{MemoryBudget, Reservation},
};
use anyhow::{anyhow, bail, ensure, Result};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use url::Url;

#[derive(Default)]
pub(super) struct RobotsResource {
    pub body: Option<String>,
    pub status: Option<u16>,
    pub lease: Option<Reservation>,
}

// Allow for group metadata, pattern strings and regex compilation. This is a
// planning estimate, not a bound on regex internals. Ignore comment padding.
fn parser_cost(body: &str) -> Result<usize> {
    let overflow = || anyhow!("resource-exhausted: robots.txt parser size overflow");
    let mut cost = body.len();
    for line in robots_lines(body) {
        let line = line
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('\u{feff}');
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        let field = field.trim();
        let value = value.trim();
        let bytes = if (field.eq_ignore_ascii_case("allow")
            || field.eq_ignore_ascii_case("disallow"))
            && value.starts_with('/')
        {
            value
                .len()
                .checked_mul(256)
                .and_then(|n| n.checked_add(16 * 1024))
                .ok_or_else(overflow)?
        } else if field.eq_ignore_ascii_case("user-agent") {
            512
        } else {
            0
        };
        cost = cost.checked_add(bytes).ok_or_else(overflow)?;
    }
    Ok(cost)
}

// The same matcher can be referenced by multiple in-flight navigations.
#[derive(Clone)]
pub(super) struct Matcher(Arc<Compiled>);

struct Compiled {
    rules: RobotsMatcher,
    _lease: Reservation,
}

impl std::ops::Deref for Matcher {
    type Target = RobotsMatcher;
    fn deref(&self) -> &RobotsMatcher {
        &self.0.rules
    }
}

impl Matcher {
    fn new(body: &str, agent: &str, budget: &MemoryBudget) -> Result<Self> {
        let lease = budget.acquire("robots.txt matcher", parser_cost(body)?)?;
        Ok(Self(Arc::new(Compiled {
            rules: RobotsMatcher::new(body, agent),
            _lease: lease,
        })))
    }
}

impl RobotsResource {
    pub fn matcher(
        &self,
        options: &CrawlOptions,
        budget: &MemoryBudget,
    ) -> Result<Option<Matcher>> {
        options
            .respect_robots
            .then(|| {
                Matcher::new(
                    self.body.as_deref().unwrap_or(""),
                    &options.user_agent,
                    budget,
                )
            })
            .transpose()
    }
}

pub(super) fn load_robots(
    fetcher: &Fetcher,
    start: &Url,
    options: &CrawlOptions,
    budget: &MemoryBudget,
) -> Result<RobotsResource> {
    let request = RequestOptions {
        timeout_ms: Some(options.timeout_ms),
        abandon_deadline: options.deadline,
        retry_rate_limits: false,
        scheduled: false,
        ..Default::default()
    };
    // A response and its UTF-8 conversion may coexist.
    let _response = budget.acquire(
        "robots.txt response",
        request
            .max_bytes
            .checked_mul(4)
            .ok_or_else(|| anyhow!("resource-exhausted: robots.txt response size overflow"))?,
    )?;
    match fetcher.request(start.join("/robots.txt")?.as_str(), request) {
        Ok(page) => {
            let body = (200..300).contains(&page.status).then_some(page.html);
            let lease =
                budget.acquire("robots.txt body", body.as_ref().map_or(0, String::capacity))?;
            Ok(RobotsResource {
                body,
                status: Some(page.status),
                lease: Some(lease),
            })
        }
        Err(error) if fetcher.cancelled() => Err(error),
        Err(_) => Ok(RobotsResource::default()),
    }
}

// Diagnostic comparisons can keep both the RFC and compatibility parse alive.
pub(crate) fn evidence_cost(body: &str) -> Result<usize> {
    parser_cost(body)?
        .checked_mul(2)
        .and_then(|bytes| bytes.checked_add(body.len()))
        .ok_or_else(|| anyhow!("resource-exhausted: robots.txt evidence size overflow"))
}

pub(crate) struct Policies(Mutex<Connection>);

impl Policies {
    pub(super) fn new(checkpoint: Option<&Connection>) -> Result<Self> {
        let db = crate::resource::temporary_database()?;
        db.execute_batch(
            "CREATE TABLE policies(origin TEXT PRIMARY KEY, status INTEGER, body BLOB, cost INTEGER NOT NULL)",
        )?;
        if let Some(checkpoint) = checkpoint {
            checkpoint.execute_batch("CREATE TABLE IF NOT EXISTS audit_robots(origin TEXT PRIMARY KEY, status INTEGER, digest BLOB)")?;
        }
        Ok(Self(Mutex::new(db)))
    }

    // A linked entry redirect replaces the origin for the entire crawl.
    pub(super) fn clear(&self) -> Result<()> {
        self.db()?.execute("DELETE FROM policies", [])?;
        Ok(())
    }

    pub(super) fn insert(
        &self,
        origin: &str,
        policy: &RobotsResource,
        budget: &MemoryBudget,
        checkpoint: Option<&Connection>,
    ) -> Result<()> {
        let body = policy.body.as_deref().map(str::as_bytes);
        let _copy = budget.acquire(
            "robots.txt staging",
            body.map_or(0, |bytes| bytes.len().saturating_mul(2)),
        )?;
        if let Some(db) = checkpoint {
            // Recheck the live policy on restart. A changed policy must
            // never grant stale permissions or rewrite committed evidence.
            let digest = body.map(|bytes| <[u8; 32]>::from(Sha256::digest(bytes)));
            let args = params![origin, policy.status, digest];
            db.execute("INSERT OR IGNORE INTO audit_robots VALUES(?1,?2,?3)", args)?;
            ensure!(
                db.prepare_cached(
                    "SELECT 1 FROM audit_robots WHERE origin=?1 AND status IS ?2 AND digest IS ?3"
                )?
                .exists(args)?,
                "robots.txt changed since the audit checkpoint. Start a new audit."
            );
        }
        self.db()?.execute(
            "INSERT INTO policies VALUES(?1,?2,?3,?4)",
            params![
                origin,
                policy.status,
                body,
                policy
                    .body
                    .as_deref()
                    .map(evidence_cost)
                    .transpose()?
                    .unwrap_or(0)
            ],
        )?;
        Ok(())
    }

    fn db(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.0
            .lock()
            .map_err(|_| anyhow!("Robots policy store lock failed"))
    }

    pub(super) fn matcher(
        &self,
        origin: &str,
        options: &CrawlOptions,
        budget: &MemoryBudget,
    ) -> Result<Option<Matcher>> {
        let db = self.db()?;
        let Some((_, size, _)) = Self::metadata(&db, origin)? else {
            return Ok(None);
        };
        let _lease = budget.acquire("robots.txt read", size)?;
        Self::with_body(&db, origin, |body| {
            Matcher::new(body.unwrap_or(""), &options.user_agent, budget)
        })
        .map(Some)
    }

    fn metadata(db: &Connection, origin: &str) -> Result<Option<(Option<u16>, usize, usize)>> {
        Ok(db
            .prepare_cached(
                "SELECT status,coalesce(length(body),0),cost FROM policies WHERE origin=?1",
            )?
            .query_row([origin], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?)
    }

    fn with_body<T>(
        db: &Connection,
        origin: &str,
        read: impl FnOnce(Option<&str>) -> Result<T>,
    ) -> Result<T> {
        let mut stmt = db.prepare_cached("SELECT body FROM policies WHERE origin=?1")?;
        let mut rows = stmt.query([origin])?;
        let Some(row) = rows.next()? else {
            bail!("Missing staged robots policy")
        };
        read(
            row.get_ref(0)?
                .as_blob_or_null()?
                .map(std::str::from_utf8)
                .transpose()?,
        )
    }

    pub(crate) fn apply(&self, context: &mut Context) -> Result<()> {
        let origin = context.document_url().origin().ascii_serialization();
        let db = self.db()?;
        if let Some((status, size, cost)) = Self::metadata(&db, &origin)? {
            let lease = context
                .capture_lease
                .as_mut()
                .ok_or_else(|| anyhow!("Missing capture reservation"))?;
            let _row = lease.budget.acquire("robots.txt row", size)?;
            if cost > 0 {
                lease.grow("robots.txt evidence", cost)?;
            }
            context.robots_response_status = status;
            context.robots_txt = Self::with_body(&db, &origin, |body| Ok(body.map(str::to_owned)))?;
        }
        Ok(())
    }

    pub(super) fn export_status(&self, index: &crate::crawl_inventory::Inventory) -> Result<()> {
        let db = self.db()?;
        let mut stmt = db.prepare("SELECT origin,status FROM policies")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            index.set(
                "robotsStatus",
                row.get_ref(0)?.as_str()?,
                &serde_json::json!(row.get::<_, Option<u16>>(1)?),
            )?;
        }
        Ok(())
    }
}
