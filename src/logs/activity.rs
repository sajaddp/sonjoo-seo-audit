use super::identity::{Checks, Identity};
use super::*;
use clap::ValueEnum;
use jiff::Timestamp;
use std::collections::BTreeMap;

mod series;
use series::Interval;

const PAGE: usize = 50;
const DAY: i64 = 86_400_000_000;

#[derive(Default, Clone, Copy, Debug, Deserialize, Serialize, clap::ValueEnum, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    #[default]
    Bot,
    Ai,
    Agent,
    Device,
    Country,
    Ip,
    Url,
    Variant,
    Directory,
    Day,
    Hour,
    Source,
    Status,
    Event,
}

#[derive(Default, Clone, Copy, Deserialize, Serialize, clap::ValueEnum, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Sort {
    #[default]
    Key,
    Most,
    Least,
    Bytes,
    Duration,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Permanent,
    Temporary,
    Client,
    Server,
    Missing,
    Other,
}

fn outcome(status: Option<u16>) -> Outcome {
    match status {
        Some(301 | 308) => Outcome::Permanent,
        Some(302 | 303 | 307) => Outcome::Temporary,
        Some(400..=499) => Outcome::Client,
        Some(500..=599) => Outcome::Server,
        None => Outcome::Missing,
        _ => Outcome::Other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
enum Observation {
    Browser,
    Audit,
}

#[derive(Default, Deserialize, clap::Args)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Query {
    /// IANA display time zone. Defaults to project time or UTC.
    #[arg(long)]
    zone: Option<String>,
    /// Case-insensitive match before pagination.
    #[arg(long)]
    search: Option<String>,
    #[arg(long)]
    field: Option<String>,
    #[arg(long, value_enum, default_value = "bot")]
    group: Group,
    /// Crawler names or @groups, comma-separated.
    #[arg(long)]
    bot: Option<String>,
    /// Restrict totals to recognized crawler claims.
    #[arg(long)]
    bots_only: bool,
    /// Project-specific IP identifier from the IP view.
    #[arg(long)]
    client: Option<String>,
    #[arg(long)]
    status: Option<u16>,
    #[arg(long, value_enum)]
    outcome: Option<Outcome>,
    /// Compare one path to an independently recorded observation.
    #[arg(long, value_enum)]
    observation: Option<Observation>,
    #[arg(long)]
    observed_at: Option<String>,
    #[arg(long)]
    observed_status: Option<u16>,
    /// The separate audit explicitly recorded noindex.
    #[arg(long)]
    noindex: bool,
    /// Exact variant from the event view (or "plain" for no query).
    #[arg(long)]
    variant: Option<String>,
    #[arg(long, value_enum)]
    identity: Option<Identity>,
    /// Inclusive start and exclusive end use timestamps with UTC offsets.
    #[arg(long)]
    from: Option<String>,
    #[arg(long)]
    until: Option<String>,
    /// Limit to one numbered input file.
    #[arg(long)]
    source: Option<i64>,
    /// Project-specific URL key.
    #[arg(long)]
    url: Option<String>,
    /// Complete time series over the filtered requests.
    #[arg(long, value_enum)]
    series: Option<Interval>,
    /// Compare up to six URL path keys, comma-separated.
    #[arg(long, value_delimiter = ',')]
    urls: Vec<String>,
    /// Plot one series per selected path.
    #[arg(long)]
    separate: bool,
    /// Keep the group search while listing the underlying events.
    #[arg(long)]
    individual: bool,
    /// Show individual events for this group key.
    #[arg(long)]
    requests_for: Option<String>,
    #[arg(long, value_enum, default_value = "key")]
    sort: Sort,
    /// Continue with the previous page's next token and identical filters.
    #[arg(long)]
    pub(super) after: Option<String>,
    /// Allow HTTPS range downloads and public crawler IP lookups through DNS.
    #[arg(long)]
    verify: bool,
    /// Include private addresses or host and path in local results.
    #[arg(long)]
    reveal: bool,
}

pub(super) fn token(salt: &[u8], kind: &str, value: &str) -> String {
    let digest = Sha256::new()
        .chain_update(salt)
        .chain_update(kind)
        .chain_update(value)
        .finalize();
    format!("{kind}-{}", hex::encode(&digest[..12]))
}

pub(super) fn timestamp(us: i64) -> Result<String> {
    Ok(Timestamp::from_microsecond(us)?.to_string())
}

fn utc_day(day: i64) -> Result<String> {
    Ok(Timestamp::from_microsecond(day * DAY)?
        .strftime("%F")
        .to_string())
}

pub(super) fn bound(value: &Option<String>) -> Result<Option<i64>> {
    value
        .as_ref()
        .map(|s| {
            ensure!(!s.contains('['), "Use a timestamp without annotations");
            let t = s
                .parse::<Timestamp>()
                .context("Expected a timestamp with UTC offset")?;
            ensure!(
                t.subsec_nanosecond() % 1000 == 0,
                "Use microsecond precision or coarser"
            );
            Ok(t.as_microsecond())
        })
        .transpose()
}

// Reject impossible selections before they can turn an inventory into false gaps.
pub(super) fn selection(db: &Connection, source: Option<i64>) -> Result<()> {
    if let Some(id) = source {
        ensure!(
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sources WHERE id=?)",
                [id],
                |r| r.get::<_, bool>(0)
            )?,
            "Unknown log source"
        );
    }
    Ok(())
}

fn directory(url: &str) -> &str {
    url.rfind('/').map_or(url, |i| &url[..=i])
}

impl Project {
    pub(super) fn crawlers(&self, q: &Query, cancel: &AtomicBool) -> Result<Value> {
        self.crawlers_report(q, cancel, None)
    }
    pub(super) fn crawlers_report(
        &self,
        q: &Query,
        cancel: &AtomicBool,
        export: Option<&mut export::Rows>,
    ) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown log project");
        let mut db = Connection::open(&self.path)?;
        crate::resource::configure_database(&db)?;
        schema(&db)?;
        let clock = display::Preferences::load(&db)?.clock(q.zone.as_deref())?;
        let needle = q.search.as_deref().unwrap_or("").trim().to_lowercase();
        let field = q.field.as_deref().unwrap_or("key");
        ensure!(
            needle.len() <= 256
                && matches!(
                    field,
                    "key" | "path" | "status" | "bot" | "country" | "url" | "source" | "ip"
                )
                && (q.reveal || !matches!(field, "path" | "ip")),
            "Invalid search or private fields hidden"
        );
        let (from, until) = (clock.bound(&q.from)?, clock.bound(&q.until)?);
        ensure!(
            [&q.client, &q.after, &q.url, &q.requests_for]
                .into_iter()
                .flatten()
                .all(|v| v.len() <= if q.group == Group::Ai { 512 } else { 64 })
                && q.status.is_none_or(|s| (100..=599).contains(&s))
                && from.zip(until).is_none_or(|(a, b)| a < b),
            "Invalid log filter or interval"
        );
        ensure!(
            q.urls.len() <= 6
                && (!q.separate || !q.urls.is_empty())
                && q.urls
                    .iter()
                    .enumerate()
                    .all(|(i, k)| !q.urls[..i].contains(k)
                        && k.strip_prefix("url-").is_some_and(|s| s.len() == 24
                            && s.bytes()
                                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))),
            "Select up to six distinct URL path keys"
        );
        let countries = if q.group == Group::Country || field == "country" {
            display::Countries::load(self.path.parent().unwrap())?
        } else {
            Default::default()
        };
        let mut observation = match (q.observation, bound(&q.observed_at)?, q.observed_status) {
            (None, None, None) if !q.noindex => Value::Null,
            (Some(source), Some(time), Some(code @ 100..=599))
                if q.url.is_some() && (!q.noindex || source == Observation::Audit) =>
            {
                json!({"source":source,"at":timestamp(time)?,"status":code,"reportedNoindex":q.noindex,
                    "scope":if q.variant.is_some() {"variant"} else {"path"}})
            }
            _ => bail!(
                "Comparison needs a URL key, observation source, timestamp and HTTP status. Only audit evidence can flag noindex."
            ),
        };
        ensure!(
            q.variant
                .as_ref()
                .is_none_or(|v| q.url.is_some() && v.len() <= 24),
            "Choose a URL before a variant"
        );

        selection(&db, q.source)?;
        let catalog = crawlers::Catalog::load(self.path.parent().unwrap())?;
        let selected_bot = catalog.select(q.bot.as_deref(), q.bots_only)?;
        let (salt, state): (Vec<u8>, String) =
            db.query_row("SELECT salt,state FROM project", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let mut checks = Checks::new(
            self.path.parent().context("Missing log directory")?,
            q.verify,
        )?;
        let start = Instant::now();
        let check = || -> Result<()> {
            ensure!(!cancel.load(Ordering::Relaxed), "Log analysis cancelled");
            ensure!(
                start.elapsed() < Duration::from_secs(60),
                "Log report time limit reached"
            );
            Ok(())
        };
        // SQLite spills large groups to private temporary storage. Keep raw paths,
        // IPs and agents out of the scratch table and out of group keys.
        db.execute_batch(
            "PRAGMA temp.max_page_count=262144;
            CREATE TEMP TABLE scope(
                id INTEGER PRIMARY KEY, k TEXT, url TEXT, day INTEGER, bot TEXT,
                identity TEXT, provenance TEXT, source INTEGER, at_us INTEGER,
                status INTEGER, bytes INTEGER, micros INTEGER, variant BLOB, bucket TEXT)",
        )?;
        let tx = db.transaction()?;
        let events = q.individual || q.requests_for.is_some() || q.group == Group::Event;
        let mut insert = tx.prepare("INSERT INTO scope VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
        let mut ai = AiTraffic::default();
        let mut stmt = tx.prepare(
            "SELECT agent,at_us,status,host,target,
                CASE WHEN p.source IS NULL THEN e.ip ELSE p.client END, p.source IS NOT NULL,
                e.event_id,e.source,e.line,bytes,duration_us,variant,coalesce(grouped_variant,variant),referer
            FROM counted e LEFT JOIN proxy_clients p USING(source,line)
            WHERE at_us>=? AND at_us<?",
        )?;
        let mut rows = stmt.query([from.unwrap_or(i64::MIN), until.unwrap_or(i64::MAX)])?;
        while let Some(row) = rows.next()? {
            check()?;
            let source = row.get::<_, i64>(8)?;
            let status = row.get::<_, Option<u16>>(2)?;
            if q.outcome.is_some_and(|o| o != outcome(status))
                || q.status.is_some() && q.status != status
                || q.source.is_some_and(|s| s != source)
            {
                continue;
            }
            let agent = row.get_ref(0)?.as_str_or_null()?.unwrap_or_default();
            let bot = catalog.identify(agent);
            if !selected_bot.matches(bot)
                || (q.group == Group::Agent && bot != "Unknown")
                || (q.group == Group::Device && bot != "Googlebot")
            {
                continue;
            }
            let at = row.get::<_, i64>(1)?;
            let day = clock.day(at)?;
            let host = row.get_ref(3)?.as_str_or_null()?.unwrap_or_default();
            let url = format!("{host}{}", row.get_ref(4)?.as_str()?);
            let url_key = token(&salt, "url", &url);
            if q.url.as_ref().is_some_and(|s| *s != url_key)
                || !q.urls.is_empty() && !q.urls.contains(&url_key)
            {
                continue;
            }
            let variant = row.get_ref(12)?.as_blob_or_null()?;
            if q.variant
                .as_ref()
                .is_some_and(|v| variant.is_none_or(|hash| variant_key(hash) != *v))
            {
                continue;
            }
            let variant = row.get_ref(13)?.as_blob_or_null()?;
            let ip = row
                .get_ref(5)?
                .as_str_or_null()?
                .and_then(|v| v.parse::<std::net::IpAddr>().ok())
                .map(|v| v.to_canonical());
            let client =
                || ip.map_or_else(|| "missing".into(), |v| token(&salt, "ip", &v.to_string()));
            if q.client.as_ref().is_some_and(|s| *s != client()) {
                continue;
            }
            let line = row.get::<_, i64>(9)?;
            let event_key = || format!("{source:010}:{line:010}");
            let raw = row.get_ref(14)?.as_str_or_null()?;
            let referral = raw.and_then(|h| catalog.provider(h).map(|p| (p, h)));
            let key = match q.group {
                Group::Ai => {
                    let label = match (bot, referral) {
                        ("Unknown", Some((provider, host))) if !agent.is_empty() => {
                            format!("{provider} · {host}")
                        }
                        ("Unknown" | "Ambiguous", Some(_)) => {
                            "Unknown agent or conflicting claims".into()
                        }
                        (_, Some(_)) => format!("{bot} · bot with Referer"),
                        (_, None) => catalog
                            .crawler_provider(bot)
                            .map_or_else(|| "Other requests".into(), |p| format!("{p} · {bot}")),
                    };
                    if label == "Other requests" {
                        label
                    } else {
                        format!("{label} · {} · {url_key}", utc_day(day)?)
                    }
                }
                Group::Country => countries.estimate(ip).into(),
                Group::Bot => bot.into(),
                Group::Device => crawlers::device(agent).into(),
                Group::Agent => token(&salt, "agent", agent),
                Group::Ip => client(),
                Group::Url => url_key.clone(),
                Group::Variant => format!(
                    "{}:{}",
                    url_key,
                    variant.map_or_else(|| "unknown".into(), variant_key)
                ),
                Group::Directory => token(&salt, "dir", directory(&url)),
                Group::Day => utc_day(day)?,
                Group::Hour => clock.hour(at)?,
                Group::Source => source.to_string(),
                Group::Status => status.map_or_else(|| "missing".into(), |s| s.to_string()),
                Group::Event => event_key(),
            };
            if q.requests_for.as_ref().is_some_and(|s| *s != key) {
                continue;
            }
            if !needle.is_empty() {
                let value = match field {
                    "path" => url.as_str(),
                    "url" => url_key.as_str(),
                    "country" => countries.estimate(ip),
                    "bot" => bot,
                    "source" => &source.to_string(),
                    "ip" => &ip.map(|i| i.to_string()).unwrap_or_default(),
                    "status" => &status.map_or_else(|| "missing".into(), |s| s.to_string()),
                    _ => key.as_str(),
                };
                if !value.to_lowercase().contains(&needle) {
                    continue;
                }
            }
            let identity = checks.check(bot, ip);
            if q.identity.is_some_and(|s| s != identity) {
                continue;
            }
            if q.group == Group::Ai {
                ai.record(&catalog, bot, agent, raw, referral);
            }
            checks.record_owner(ip);
            let provenance = match (row.get::<_, bool>(6)?, ip.is_some()) {
                (true, true) => "trustedProxy",
                (true, false) => "unresolvedProxy",
                (false, true) => "peer",
                (false, false) => "missing",
            };
            insert.execute(params![
                row.get_ref(7)?,
                if events { event_key() } else { key },
                url_key,
                day,
                bot,
                identity.to_possible_value().unwrap().get_name(),
                provenance,
                source,
                at,
                status,
                row.get_ref(10)?,
                row.get_ref(11)?,
                variant.map(|v| if v.is_empty() { url_key.as_bytes() } else { v }),
                q.series.map(|step| step.label(&clock, at)).transpose()?
            ])?;
        }
        drop(rows);
        drop(stmt);
        drop(insert);
        tx.commit()?;
        check()?;
        let overview = overview(&db, from, until, &clock)?;
        if q.group == Group::Ai {
            ai.filtered_import = db.query_row("SELECT EXISTS(SELECT 1 FROM policies p JOIN sources s ON s.id=p.source WHERE json_extract(p.settings,'$.bot') IS NOT NULL AND (?1 IS NULL OR s.id=?1) AND s.end_us>=?2 AND s.start_us<?3)",params![q.source,from.unwrap_or(i64::MIN),until.unwrap_or(i64::MAX)],|r|r.get(0))?;
        }
        if let Some(code) = q.observed_status {
            let (same, different): (u64, u64) = db.query_row(
                "SELECT count(*) FILTER(WHERE status=?1), count(*) FILTER(WHERE status!=?1)
                 FROM scope",
                [code],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            observation["sameStatus"] = json!(same);
            observation["differentStatus"] = json!(different);
        }
        let series = q
            .series
            .map(|step| step.collect(&db, q, &clock, from, until, &check))
            .transpose()?;
        let group = if events { Group::Event } else { q.group };
        let (page, next) = page(&db, q, group, &salt, &check, &clock, export)?;
        check()?;
        // A mistyped key can contain a raw path or address. Only echo filters
        // that actually matched a project key or recognized product.
        let matched = overview["events"].as_u64().unwrap_or_default();
        let confirmed = |key: &Option<String>| key.as_ref().filter(|_| matched > 0).cloned();
        Ok(json!({
            "state": "complete", "importState": state,
            "thresholds": {"bytes": 1048576, "durationUs": 1000000},
            "advisory": "Recorded requests only. Repeats and costs do not establish crawl budget, indexing or AI citations. Errors do not prove broken links, and differences do not prove cloaking. Server durations are not browser timings.",
            "aiTraffic": (q.group == Group::Ai).then(||ai.report(q)),
            "group": group, "matched": matched,"matchingGroups":db.query_row("SELECT count(DISTINCT k) FROM scope",[],|r|r.get::<_,u64>(0))?,
            "zone":clock.name,"countries":countries.summary(),"searchField":(!needle.is_empty()).then_some(field), "overview": overview, "series":series,
            "observation": observation, "rows": page, "next": next,
            "scope": {
                "group": q.group, "sort": q.sort, "urls":q.urls, "separate":q.separate, "requestsFor": confirmed(&q.requests_for),
                "definitions":catalog.summary(),"bot":selected_bot.names(), "botsOnly": q.bots_only, "status": q.status,
                "outcome": q.outcome, "identity": q.identity, "source": q.source,
                "url": confirmed(&q.url), "variant": confirmed(&q.variant), "client": confirmed(&q.client)
            },
            "verification": checks.summary(), "provenance": self.provenance(&db)?
        }))
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct AiTraffic {
    providers: BTreeMap<String, Provider>,
    filtered_import: bool,
    not_collected: u64,
    missing: u64,
    ambiguous: u64,
    unknown_agent: u64,
    bot_referrals: u64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Provider {
    crawlers: u64,
    referrals: u64,
    requests_per_referral: Option<f64>,
}

impl AiTraffic {
    fn record(
        &mut self,
        catalog: &crawlers::Catalog,
        bot: &str,
        agent: &str,
        raw: Option<&str>,
        referral: Option<(&str, &str)>,
    ) {
        if let Some(name) = catalog.crawler_provider(bot) {
            self.providers.entry(name.into()).or_default().crawlers += 1;
        }
        if let Some((name, _)) = referral {
            let provider = self.providers.entry(name.into()).or_default();
            match bot {
                "Ambiguous" => self.ambiguous += 1,
                "Unknown" if agent.is_empty() => self.unknown_agent += 1,
                "Unknown" => provider.referrals += 1,
                _ => self.bot_referrals += 1,
            }
        } else {
            match raw {
                None => self.not_collected += 1,
                Some("missing") => self.missing += 1,
                Some("other") => (),
                _ => self.ambiguous += 1,
            }
        }
    }
    fn report(mut self, q: &Query) -> Self {
        if !self.filtered_import
            && self.not_collected == 0
            && !q.bots_only
            && q.bot.is_none()
            && q.identity.is_none()
            && q.requests_for.is_none()
            && q.search.as_deref().is_none_or(str::is_empty)
        {
            for p in self.providers.values_mut().filter(|p| p.referrals > 0) {
                p.requests_per_referral = Some(p.crawlers as f64 / p.referrals as f64);
            }
        }
        self
    }
}

// Plain requests use the path identifier as their variant. Query fingerprints
// include the path, so variants on different paths never share a count.
const METRICS: &str = "count(*) n, min(at_us),max(at_us),count(DISTINCT url),
    count(variant),count(DISTINCT variant),count(*) FILTER(WHERE length(variant)=12),
    count(DISTINCT variant) FILTER(WHERE length(variant)=12),
    count(*) FILTER(WHERE status IN (301,308)),count(*) FILTER(WHERE status IN (302,303,307)),
    count(*) FILTER(WHERE status BETWEEN 400 AND 499),count(*) FILTER(WHERE status BETWEEN 500 AND 599),
    count(bytes),min(bytes),avg(bytes),max(bytes),count(*) FILTER(WHERE bytes>=1048576),
    count(micros),min(micros),avg(micros),max(micros),count(*) FILTER(WHERE micros>=1000000)";

// At most a billion events. Each limb fits the SQLite signed accumulator.
fn total_bytes(row: &rusqlite::Row<'_>) -> Result<Value> {
    let Some(high) = row.get::<_, Option<u64>>(24)? else {
        return Ok(Value::Null);
    };
    let total = (u128::from(high) << 32) + u128::from(row.get::<_, u64>(25)?);
    Ok(if total > (1 << 53) - 1 {
        json!(total.to_string())
    } else {
        json!(total as u64)
    })
}

fn metrics(row: &rusqlite::Row<'_>, clock: &display::Clock) -> Result<Value> {
    let count = |i: usize| row.get::<_, u64>(i);
    let time = |i: usize| row.get::<_, Option<i64>>(i)?.map(timestamp).transpose();
    let local = |i: usize| {
        row.get::<_, Option<i64>>(i)?
            .map(|t| clock.display(t))
            .transpose()
    };
    let distribution = |i: usize| -> Result<Value> {
        Ok(
            json!({"samples":count(i)?,"min":row.get::<_,Option<i64>>(i+1)?,
            "average":row.get::<_,Option<f64>>(i+2)?,"max":row.get::<_,Option<i64>>(i+3)?,
            "atOrAbove":count(i+4)?}),
        )
    };
    let (events, known, variants) = (count(0)?, count(4)?, count(5)?);
    Ok(
        json!({"events":events,"first":time(1)?,"last":time(2)?,"localFirst":local(1)?,"localLast":local(2)?,
        "distinctPaths":count(3)?,"distinctUrls":(events==known).then_some(variants),
        "unknownVariants":events-known,"repeatedRequests":known-variants,
        "parameterRequests":count(6)?,"parameterVariants":count(7)?,
        "permanentRedirects":count(8)?,"temporaryRedirects":count(9)?,
        "clientErrors":count(10)?,"serverErrors":count(11)?,
        "bytes":distribution(12)?,"durationUs":distribution(17)?}),
    )
}

fn overview(
    db: &Connection,
    from: Option<i64>,
    until: Option<i64>,
    clock: &display::Clock,
) -> Result<Value> {
    let mut stmt = db.prepare(&format!(
        "SELECT {METRICS},count(DISTINCT source),count(DISTINCT day),sum(bytes >> 32), sum(bytes & 4294967295) FROM scope"
    ))?;
    let mut rows = stmt.query([])?;
    let row = rows.next()?.context("Missing log totals")?;
    let mut totals = metrics(row, clock)?;
    let first = row.get::<_, Option<i64>>(1)?;
    let last = row.get::<_, Option<i64>>(2)?;
    let days = row.get::<_, i64>(23)?;
    let interval = from
        .or(first)
        .zip(until.map(|t| t - 1).or(last))
        .map(|(a, b)| -> Result<_> { Ok((clock.day(a)?, clock.day(b)?)) })
        .transpose()?;
    let missing = interval.map(|(a, b)| b - a + 1 - days);
    let mut gaps = Vec::new();
    if let Some((mut cursor, end)) = interval
        && missing.is_some_and(|n| n > 0)
    {
        let mut stmt = db.prepare("SELECT DISTINCT day FROM scope ORDER BY day")?;
        let dates = stmt.query_map([], |r| r.get::<_, i64>(0))?;
        for day in dates.chain(std::iter::once(Ok(end + 1))) {
            let day = day?;
            if cursor < day {
                gaps.push(json!({"first":utc_day(cursor)?,"last":utc_day(day-1)?}));
                if gaps.len() == 12 {
                    break;
                }
            }
            cursor = day + 1;
        }
    }
    let mut breakdown = BTreeMap::new();
    let mut stmt = db.prepare("SELECT bot,count(*) FROM scope GROUP BY bot")?;
    for pair in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)))? {
        let (bot, n) = pair?;
        breakdown.insert(bot, n);
    }
    totals["botEvents"] = json!(
        breakdown
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "Unknown" | "Ambiguous"))
            .map(|(_, n)| n)
            .sum::<u64>()
    );
    totals["totalBytes"] = total_bytes(row)?;
    totals["sources"] = json!(row.get::<_, u64>(22)?);
    totals["crawlers"] = json!(breakdown);
    totals["from"] = json!(from.map(timestamp).transpose()?);
    totals["until"] = json!(until.map(timestamp).transpose()?);
    totals["observedDays"] = json!(days);
    totals["daysWithoutObservations"] = json!(missing);
    totals["firstMissingRanges"] = json!(gaps);
    Ok(totals)
}

fn page(
    db: &Connection,
    q: &Query,
    group: Group,
    salt: &[u8],
    check: &impl Fn() -> Result<()>,
    clock: &display::Clock,
    mut export: Option<&mut export::Rows>,
) -> Result<(Vec<Value>, Option<String>)> {
    let order = match q.sort {
        Sort::Key => "k",
        Sort::Most => "n DESC,k",
        Sort::Least => "n,k",
        Sort::Bytes => "avg(bytes) DESC,k",
        Sort::Duration => "avg(micros) DESC,k",
    };
    let (after, offset) = match (q.sort, q.after.as_deref()) {
        (Sort::Key, key) => (key.unwrap_or(""), 0),
        (_, Some(cursor)) => ("", cursor.parse::<u32>().context("Invalid ranking cursor")?),
        _ => ("", 0),
    };
    if export.is_some() {
        db.execute_batch(
            "CREATE INDEX scope_key ON scope(k); CREATE INDEX scope_time ON scope(at_us)",
        )?;
    }
    let enrich = |page: &mut Vec<Value>, positions: &BTreeMap<String, usize>| -> Result<()> {
        let keys = serde_json::to_string(&positions.keys().collect::<Vec<_>>())?;
        let mut stmt = db.prepare(
            "SELECT k,status,identity,provenance,count(*) FROM scope
        WHERE k IN (SELECT value FROM json_each(?)) GROUP BY k,status,identity,provenance",
        )?;
        let mut rows = stmt.query([keys])?;
        while let Some(row) = rows.next()? {
            check()?;
            let item = &mut page[positions[row.get_ref(0)?.as_str()?]];
            let status = row
                .get::<_, Option<u16>>(1)?
                .map_or_else(|| "missing".into(), |s| s.to_string());
            for (field, key) in [
                ("outcomes", status.as_str()),
                ("identities", row.get_ref(2)?.as_str()?),
                ("addressSources", row.get_ref(3)?.as_str()?),
            ] {
                let count = &mut item[field][key];
                *count = json!(count.as_u64().unwrap_or_default() + row.get::<_, u64>(4)?);
            }
        }
        if group == Group::Variant {
            let reference = clock.bound(&q.until)?.map(|t| t - 1).or(db.query_row(
                "SELECT max(at_us) FROM scope",
                [],
                |row| row.get(0),
            )?);
            if let Some(end) = reference {
                let day = clock.day(end)?;
                for item in page.iter_mut() {
                    let statuses = item["outcomes"]
                        .as_object()
                        .unwrap()
                        .keys()
                        .filter(|s| *s != "missing")
                        .count();
                    item["inconsistent"] = json!(
                        (!item["key"].as_str().unwrap().ends_with(":unknown"))
                            .then_some(statuses > 1)
                    );
                    item["referenceDate"] = json!(utc_day(day)?);
                    item["daysSinceLastCrawl"] = json!(
                        day - clock.day(
                            item["last"]
                                .as_str()
                                .unwrap()
                                .parse::<Timestamp>()?
                                .as_microsecond()
                        )?
                    );
                    item["latestStatus"] = Value::Null;
                    item["latestStatusAt"] = Value::Null;
                }
                let mut last=db.prepare("SELECT k,status,at_us FROM (
              SELECT k,status,at_us,row_number() OVER(PARTITION BY k ORDER BY at_us DESC,source DESC,id DESC) pos
              FROM scope WHERE status IS NOT NULL AND k IN (SELECT value FROM json_each(?))) WHERE pos=1")?;
                let mut records = last.query([serde_json::to_string(
                    &positions.keys().collect::<Vec<_>>(),
                )?])?;
                while let Some(row) = records.next()? {
                    check()?;
                    let item = &mut page[positions[row.get_ref(0)?.as_str()?]];
                    item["latestStatus"] = json!(row.get::<_, u16>(1)?);
                    item["latestStatusAt"] = json!(timestamp(row.get(2)?)?);
                    item["localLatestStatusAt"] = json!(clock.display(row.get(2)?)?);
                }
            }
        }
        Ok(())
    };
    let mut stmt = db.prepare(&format!(
        "SELECT {METRICS},k,min(id),sum(bytes >> 32), sum(bytes & 4294967295)
        FROM scope WHERE k>? GROUP BY k ORDER BY {order} LIMIT ? OFFSET ?"
    ))?;
    let mut rows = stmt.query(params![
        after,
        if export.is_some() {
            -1
        } else {
            (PAGE + 1) as i32
        },
        offset
    ])?;
    let mut page = Vec::new();
    let mut next = None;
    let mut positions = BTreeMap::new();
    while let Some(row) = rows.next()? {
        check()?;
        if page.len() == PAGE
            && let Some(out) = &mut export
        {
            enrich(&mut page, &positions)?;
            for item in page.drain(..) {
                out.push(item)?;
            }
            positions.clear();
        } else if page.len() == PAGE {
            next = Some(if q.sort == Sort::Key {
                positions.keys().next_back().cloned().unwrap()
            } else {
                (u64::from(offset) + PAGE as u64).to_string()
            });
            break;
        }
        let key = row.get::<_, String>(22)?;
        let mut item = metrics(row, clock)?;
        item["totalBytes"] = total_bytes(row)?;
        item["key"] = json!(key);
        item["outcomes"] = json!({});
        item["identities"] = json!({});
        item["addressSources"] = json!({});
        if export.as_ref().is_some_and(|out| out.include_paths)
            && matches!(group, Group::Url | Group::Variant | Group::Event)
        {
            // Only project the host and path. Never enable the general private detail view.
            let path: String = db
                .prepare_cached("SELECT coalesce(host,'') || target FROM events WHERE rowid=?")?
                .query_row([row.get::<_, i64>(23)?], |r| r.get(0))?;
            item["address"] = json!(export::address(&path));
        }
        if (q.reveal && export.is_none()) || matches!(group, Group::Event | Group::Source) {
            details(
                db,
                row.get(23)?,
                group,
                q.reveal && export.is_none(),
                salt,
                &mut item,
            )?;
        }
        positions.insert(key, page.len());
        page.push(item);
    }
    enrich(&mut page, &positions)?;
    if let Some(out) = export {
        for item in page.drain(..) {
            out.push(item)?;
        }
    }
    Ok((page, next))
}

pub(super) fn variant_key(hash: &[u8]) -> String {
    if hash.is_empty() {
        "plain".into()
    } else {
        hex::encode(hash)
    }
}

fn details(
    db: &Connection,
    id: i64,
    group: Group,
    reveal: bool,
    salt: &[u8],
    item: &mut Value,
) -> Result<()> {
    let mut stmt = db.prepare_cached("SELECT s.url,s.bot,e.source,e.line,e.zone,e.host,e.target,
        CASE WHEN p.source IS NULL THEN e.ip ELSE p.client END, e.location,f.name,e.variant,e.status,f.fields,e.upstream_status,m.columns,m.format,e.duration_unit,e.bytes,e.agent,coalesce(e.grouped_variant,e.variant)
        FROM scope s JOIN events e ON e.rowid=s.id
        LEFT JOIN proxy_clients p ON p.source=e.source AND p.line=e.line
        JOIN sources f ON f.id=e.source LEFT JOIN mappings m ON m.source=e.source WHERE s.id=?")?;
    let mut rows = stmt.query([id])?;
    let row = rows.next()?.context("Missing recorded event")?;
    let url = format!(
        "{}{}",
        row.get_ref(5)?.as_str_or_null()?.unwrap_or_default(),
        row.get_ref(6)?.as_str()?
    );
    if group == Group::Event {
        item["url"] = json!(row.get_ref(0)?.as_str()?);
        item["bot"] = json!(row.get_ref(1)?.as_str()?);
        if item["bot"] == "Googlebot" {
            item["device"] = json!(crawlers::device(
                row.get_ref(18)?.as_str_or_null()?.unwrap_or_default()
            ));
        }
        item["source"] = json!(row.get::<_, i64>(2)?);
        item["line"] = json!(row.get::<_, i64>(3)?);
        let zone = row.get_ref(4)?.as_str()?;
        item["offset"] = json!((!zone.contains(['[', ']'])).then_some(zone));
        item["variant"] = json!(row.get_ref(10)?.as_blob_or_null()?.map(variant_key));
        item["groupedVariant"] = json!(row.get_ref(19)?.as_blob_or_null()?.map(variant_key));
        item["upstreamStatus"] = json!(row.get::<_, Option<u16>>(13)?);
        item["status"] = json!(row.get::<_, Option<u16>>(11)?);
        if let Some(value) = row.get_ref(8)?.as_str_or_null()? {
            item["destination"] = json!(token(salt, "location", value));
            if reveal {
                item["destinationDetail"] = json!(value);
            }
        }
    }
    if matches!(group, Group::Event | Group::Source) {
        item["format"] = json!(row.get_ref(15)?.as_str_or_null()?);
        let mapping = row
            .get_ref(14)?
            .as_str_or_null()?
            .unwrap_or(row.get_ref(12)?.as_str()?)
            .split('|')
            .next()
            .unwrap_or_default();
        let has = |key| mapping.split(',').any(|k| k.trim() == key);
        item["byteField"] = json!(if mapping == "auto" {
            Some("Common/Combined bytes")
        } else if has("bytes") {
            Some("bytes")
        } else {
            None
        });
        if group == Group::Event && mapping == "mixed" {
            item["byteField"] = json!(row.get::<_, Option<i64>>(17)?.map(|_| "bytes"));
        }
        item["timeField"] = json!(if group == Group::Event
            && row.get_ref(15)?.as_str_or_null()?.is_some()
        {
            row.get_ref(16)?.as_str_or_null()?
        } else if has("seconds") {
            Some("seconds")
        } else if has("millis") {
            Some("millis")
        } else if has("micros") {
            Some("micros")
        } else {
            None
        });
    }
    if reveal {
        let detail = match group {
            Group::Agent => Some(
                crawlers::candidates(row.get_ref(18)?.as_str_or_null()?.unwrap_or_default())
                    .join(", "),
            ),
            Group::Ip => row
                .get_ref(7)?
                .as_str_or_null()?
                .and_then(|v| v.parse::<std::net::IpAddr>().ok())
                .map(|v| v.to_canonical().to_string()),
            Group::Ai if item["key"] != "Other requests" => Some(url),
            Group::Url | Group::Variant | Group::Event => Some(url),
            Group::Directory => Some(directory(&url).to_owned()),
            Group::Source => Some(row.get::<_, String>(9)?),
            _ => None,
        };
        if let Some(value) = detail {
            item["detail"] = json!(value);
        }
    }
    Ok(())
}
