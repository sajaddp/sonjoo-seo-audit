//! Store observations once per origin. Only the active policy and one list
//! matcher are resident. Readers reserve space before loading a body.
use super::{CrawlOptions, RobotsMatcher, robots_lines};
use crate::{
    context::{Context, Fetcher, RequestOptions},
    resource::{MemoryBudget, Reservation},
};
use anyhow::{Result, anyhow, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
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
    pub(super) fn new(body: &str, agent: &str, budget: &MemoryBudget) -> Result<Self> {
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

// The fetched resource remains the only source of evidence for public SEO rules.
const LOCAL_LIMIT: usize = 64 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Simulation {
    pub origin: String,
    pub text: String,
    authorized: bool,
}

fn local_policy(text: &str) -> Result<()> {
    ensure!(
        text.len() <= LOCAL_LIMIT && !text.contains('\0') && parser_cost(text)? <= 32 * 1024 * 1024,
        "Use robots.txt text up to 64 KiB within the local matcher budget"
    );
    Ok(())
}

impl Simulation {
    pub fn configured(crawler: &Value) -> Result<Option<Self>> {
        let Some(value) = crawler.get("robots_simulation") else {
            return Ok(None);
        };
        let simulation = Self::deserialize(value)?;
        ensure!(
            simulation.authorized && crawler["respect_robots"] != false,
            "Explicitly authorize the local robots.txt policy and keep robots enforcement enabled"
        );
        ensure!(
            crate::context::validate_url(&simulation.origin)?
                .origin()
                .ascii_serialization()
                == simulation.origin,
            "Set the authorized origin without a path"
        );
        local_policy(&simulation.text)?;
        Ok(Some(simulation))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PolicyTest {
    url: String,
    original: Option<String>,
    simulated: String,
    agent: Option<String>,
}
impl PolicyTest {
    pub fn compare(self) -> Result<Value> {
        let url = crate::context::validate_url(&self.url)?;
        let agent = self.agent.as_deref().unwrap_or(crate::AUDIT_USER_AGENT);
        ensure!(
            agent.len() <= 512 && !agent.trim().is_empty() && !agent.chars().any(char::is_control),
            "Invalid crawler user agent"
        );
        let test = |text: &str| -> Result<Value> {
            local_policy(text)?;
            let matcher = if super::diagnostics::POLICY_PROFILES
                .iter()
                .any(|(token, _)| token.eq_ignore_ascii_case(agent))
            {
                RobotsMatcher::for_product(text, agent)
            } else {
                RobotsMatcher::new(text, agent)
            };
            let mut decision = super::diagnostics::permission(&matcher, &url);
            decision["crawlDelaySeconds"] = json!(matcher.crawl_delay_seconds);
            Ok(decision)
        };
        let original = self
            .original
            .as_deref()
            .map(test)
            .transpose()?
            .unwrap_or_else(|| json!({"state":"unavailable"}));
        let simulated = test(&self.simulated)?;
        Ok(
            json!({"localOnly":true,"agent":agent,"url":url,"original":original,"simulated":simulated,"changed":self.original.is_some().then(||original["state"]!=simulated["state"])}),
        )
    }
}

pub(super) fn comparison(
    resource: &RobotsResource,
    live: Option<&RobotsMatcher>,
    text: &str,
    effective: &RobotsMatcher,
    start: &Url,
    index: &super::Inventory,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Value> {
    let original = resource.body.as_deref().unwrap_or_default();
    let baseline = live.filter(|_| {
        matches!(resource.status, Some(404 | 410))
            || resource.status == Some(200)
                && !original.contains('\u{fffd}')
                && !original.trim_start().starts_with('<')
    });
    let mut total = 0usize;
    let mut allowed = 0usize;
    let mut gained = 0usize;
    let mut lost = 0usize;
    let mut changed = Vec::new();
    let mut unchanged = Vec::new();
    let origin = start.origin();
    index.visit(super::SOURCES,|raw,_|{
        super::stopped(cancel)?;
        let url=Url::parse(raw)?;
        if url.origin()!=origin{return Ok(());}
        total+=1;
        let after=effective.is_allowed(raw);
        let before=baseline.map(|matcher|matcher.is_allowed(raw));
        allowed+=usize::from(after);
        gained+=usize::from(after && before==Some(false));
        lost+=usize::from(!after && before==Some(true));
        let examples=if before.is_some_and(|b|b!=after){&mut changed}else{&mut unchanged};
        if examples.len()<20 && raw.len()<=4096{
            examples.push(json!({"url":raw,"original":baseline.map(|matcher|super::diagnostics::permission(matcher,&url)),
                "simulated":super::diagnostics::permission(effective,&url)}));
        }
        Ok(())
    })?;
    changed.extend(unchanged.into_iter().take(20 - changed.len()));
    Ok(
        json!({"origin":origin.ascii_serialization(),"originalStatus":resource.status,
        "original":resource.body.as_ref().map(|s|&s[..s.floor_char_boundary(LOCAL_LIMIT.min(s.len()))]),
        "originalTruncated":original.len()>LOCAL_LIMIT,"simulated":text,
        "originalMatchedGroup":baseline.and_then(|m|m.matched_agent.as_ref()),"simulatedMatchedGroup":effective.matched_agent,
        "originalDelaySeconds":baseline.and_then(|m|m.crawl_delay_seconds),"simulatedDelaySeconds":effective.crawl_delay_seconds,
        "discovered":total,"simulatedAllowed":allowed,"originalAllowed":baseline.map(|_|allowed+lost-gained),
        "newlyAllowed":baseline.map(|_|gained),"newlyBlocked":baseline.map(|_|lost),"examples":changed}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regional_tests_keep_missing_policy_distinct_from_empty_policy() -> Result<()> {
        for (token, _) in super::super::diagnostics::POLICY_PROFILES {
            let comparison=PolicyTest {
                url:"https://site.test/shop/item".into(), original:None,
                simulated:format!("User-agent: *\nDisallow: /\nUser-agent: {token}\nDisallow: /shop\nAllow: /shop/item"),
                agent:Some(token.to_string()),
            }.compare()?;
            assert_eq!(comparison["original"]["state"], "unavailable");
            assert!(comparison["changed"].is_null());
            assert_eq!(comparison["simulated"]["state"], "allowed");
            assert_eq!(comparison["simulated"]["directive"]["line"], 5);
        }
        Ok(())
    }

    #[test]
    fn local_comparison_reports_group_line_and_permissions_without_authorizing_override()
    -> Result<()> {
        let test = PolicyTest {
            url: "https://site.test/a".into(),
            original: Some("User-agent: *\nDisallow: /".into()),
            simulated: "User-agent: Sonjoo\nAllow: /a\nDisallow: /".into(),
            agent: None,
        };
        let result = test.compare()?;
        assert_eq!(result["original"]["state"], "disallowed");
        assert_eq!(result["simulated"]["matchedGroup"], "sonjoo");
        assert_eq!(result["simulated"]["directive"]["line"], 2);
        assert_eq!(result["changed"], true);
        let mut crawler = json!({"robots_simulation":{"origin":"https://site.test","text":"","authorized":false}});
        assert!(Simulation::configured(&crawler).is_err());
        crawler["robots_simulation"]["authorized"] = json!(true);
        assert!(Simulation::configured(&crawler)?.is_some());
        crawler["robots_simulation"]["text"] = json!("a".repeat(LOCAL_LIMIT + 1));
        assert!(Simulation::configured(&crawler).is_err());
        Ok(())
    }
}
