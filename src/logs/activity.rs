use super::identity::{Checks, Identity, identify};
use super::*;
use std::collections::BTreeMap;

const PAGE: usize = 50;

#[derive(Default, Clone, Copy, Debug, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    #[default]
    Bot,
    Ip,
    Url,
}

#[derive(Default, Deserialize, clap::Args)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Query {
    #[arg(long, value_enum, default_value = "bot")]
    group: Group,
    /// Exact crawler product (or Unknown).
    #[arg(long)]
    bot: Option<String>,
    /// Project-specific IP identifier from the IP view.
    #[arg(long)]
    client: Option<String>,
    #[arg(long)]
    status: Option<u16>,
    #[arg(long, value_enum)]
    identity: Option<Identity>,
    /// Continue after the last group key on the previous page.
    #[arg(long)]
    after: Option<String>,
    /// Allow downloads of supported provider IP lists.
    #[arg(long)]
    verify: bool,
    /// Include private addresses or host and path in local results.
    #[arg(long)]
    reveal: bool,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Activity {
    events: u64,
    #[serde(skip)]
    first: i64,
    #[serde(skip)]
    last: i64,
    outcomes: BTreeMap<String, u64>,
    identities: BTreeMap<Identity, u64>,
    address_sources: BTreeMap<&'static str, u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

fn token(salt: &[u8], kind: &str, value: &str) -> String {
    let digest = Sha256::new()
        .chain_update(salt)
        .chain_update(kind)
        .chain_update(value)
        .finalize();
    format!("{kind}-{}", hex::encode(&digest[..12]))
}

impl Project {
    pub(super) fn crawlers(&self, query: &Query, cancel: &AtomicBool) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown log project");
        ensure!(
            [&query.bot, &query.client, &query.after]
                .into_iter()
                .flatten()
                .all(|v| v.len() <= 64)
                && query.status.is_none_or(|s| (100..=599).contains(&s)),
            "Invalid crawler filter"
        );
        let db = Connection::open(&self.path)?;
        crate::resource::configure_database(&db)?;
        db.execute_batch(CLIENTS)?;
        let (salt, state): (Vec<u8>, String) =
            db.query_row("SELECT salt,state FROM project", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let mut checks = Checks::new(
            self.path.parent().context("Missing log directory")?,
            query.verify,
        );
        let mut groups = BTreeMap::<String, Activity>::new();
        let mut more = false;
        let mut matched = 0_u64;
        let start = Instant::now();
        let mut stmt = db.prepare(
            "SELECT agent,at_us,status,host,target,
                CASE WHEN p.source IS NULL THEN e.ip ELSE p.client END, p.source IS NOT NULL
            FROM events e LEFT JOIN proxy_clients p USING(source,line)",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            ensure!(
                !cancel.load(Ordering::Relaxed),
                "Crawler analysis cancelled"
            );
            ensure!(
                start.elapsed() < Duration::from_secs(60),
                "Crawler report time limit reached"
            );
            let status = row.get::<_, Option<u16>>(2)?;
            if query.status.is_some() && query.status != status {
                continue;
            }
            let bot = identify(row.get_ref(0)?.as_str_or_null()?.unwrap_or_default());
            if query
                .bot
                .as_ref()
                .is_some_and(|s| !bot.eq_ignore_ascii_case(s))
            {
                continue;
            }
            let ip = row
                .get_ref(5)?
                .as_str_or_null()?
                .and_then(|v| v.parse::<std::net::IpAddr>().ok())
                .map(|v| v.to_canonical());
            let client =
                || ip.map_or_else(|| "missing".into(), |v| token(&salt, "ip", &v.to_string()));
            if query.client.as_ref().is_some_and(|s| *s != client()) {
                continue;
            }
            let identity = checks.check(bot, ip);
            if query.identity.is_some_and(|s| s != identity) {
                continue;
            }
            matched += 1;
            let (key, detail) = match query.group {
                Group::Bot => (bot.to_owned(), None),
                Group::Ip => (
                    client(),
                    if query.reveal {
                        ip.map(|v| v.to_string())
                    } else {
                        None
                    },
                ),
                Group::Url => {
                    let host = row.get_ref(3)?.as_str_or_null()?.unwrap_or_default();
                    let target = row.get_ref(4)?.as_str()?;
                    let url = format!("{host}{target}");
                    (token(&salt, "url", &url), query.reveal.then_some(url))
                }
            };
            if query.after.as_ref().is_some_and(|s| key <= *s) {
                continue;
            }
            // Retain only the smallest page of keys beyond the cursor. An evicted
            // key cannot re-enter as the upper bound only decreases.
            if groups.len() == PAGE && &key > groups.last_key_value().unwrap().0 {
                more = true;
                continue;
            }
            let at = row.get::<_, i64>(1)?;
            let entry = groups.entry(key).or_insert_with(|| Activity {
                first: at,
                last: at,
                detail,
                ..Default::default()
            });
            entry.events += 1;
            entry.first = entry.first.min(at);
            entry.last = entry.last.max(at);
            let status = status.map_or_else(|| "missing".into(), |v| v.to_string());
            *entry.outcomes.entry(status).or_default() += 1;
            *entry.identities.entry(identity).or_default() += 1;
            let provenance = match (row.get::<_, bool>(6)?, ip.is_some()) {
                (true, true) => "trustedProxy",
                (true, false) => "unresolvedProxy",
                (false, true) => "peer",
                (false, false) => "missing",
            };
            *entry.address_sources.entry(provenance).or_default() += 1;
            if groups.len() > PAGE {
                groups.pop_last();
                more = true;
            }
        }

        let next = more.then(|| groups.last_key_value().unwrap().0.clone());
        let mut page = Vec::with_capacity(groups.len());
        for (key, activity) in groups {
            let mut item = serde_json::to_value(&activity)?;
            item["key"] = json!(key);
            item["first"] = json!(jiff::Timestamp::from_microsecond(activity.first)?.to_string());
            item["last"] = json!(jiff::Timestamp::from_microsecond(activity.last)?.to_string());
            page.push(item);
        }
        Ok(
            json!({"state":"complete","importState":state,"group":query.group,"matched":matched,
            "rows":page,"next":next,"verification":checks.summary()}),
        )
    }
}
