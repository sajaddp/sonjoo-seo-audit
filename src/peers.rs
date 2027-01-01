//! Shared, ordinal-preserving inventory used by page rules. Lookup policies
//! intentionally differ (literal, normalized, resource and document identity).
pub(crate) mod evidence;
use crate::context::Context;
use anyhow::{Context as _, Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{
    Serialize, Serializer,
    ser::{Error as _, SerializeMap, SerializeSeq},
};
use serde_json::{Value, json};
use std::sync::Mutex;

pub(crate) struct Peers {
    db: Mutex<Connection>,
    len: usize,
    error: Mutex<Option<anyhow::Error>>,
    // At most one message per crawl-wide rule, independent of the number of pages.
    messages: Mutex<std::collections::HashMap<&'static str, Value>>,
}

#[derive(Clone, Copy)]
pub(crate) enum Identity {
    Exact,
    Normalized,
    Resource,
    Document,
}

pub(crate) fn document(url: &str) -> String {
    url::Url::parse(url)
        .map(|mut u| {
            u.set_fragment(None);
            u.to_string()
        })
        .unwrap_or_else(|_| url.to_string())
}

#[derive(Default)]
pub(crate) struct Matches {
    pub(crate) count: usize,
    pub(crate) urls: Vec<String>,
    pub(crate) list: Option<Value>,
}

impl Matches {
    pub(crate) fn evidence(&self) -> Value {
        self.list.clone().unwrap_or_else(|| json!(self.urls))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Lists<'a> {
    Inline,
    Live(&'a Peers),
    Saved(&'a Connection, i64),
}
pub(crate) struct Finding<'a>(pub(crate) &'a Value, pub(crate) Lists<'a>);
pub(crate) struct Urls<'a>(pub(crate) &'a Value, pub(crate) Lists<'a>);

impl Serialize for Urls<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        if self.0["_sonjooList"] == "global" {
            return evidence::serialize(self.0, self.1, serializer);
        }
        let expected = self.0["count"]
            .as_u64()
            .ok_or_else(|| S::Error::custom("Missing URL count"))?;
        let mut seq = serializer.serialize_seq(None)?;
        let emit = |url: &str| {
            seq.serialize_element(url)
                .map_err(|e| anyhow!(e.to_string()))
        };
        match self.1 {
            Lists::Inline => Err(anyhow!("Unexpected URL reference")),
            Lists::Live(peers) => peers.visit_list(self.0, emit, expected, None),
            Lists::Saved(db, id) => visit_saved(db, id, self.0, expected, emit),
        }
        .map_err(S::Error::custom)?;
        seq.end()
    }
}
pub(crate) const LIST_FIELDS: [&str; 8] = [
    "issues",
    "drifts",
    "splits",
    "conflicts",
    "sameTitleUrls",
    "sameDescriptionUrls",
    "duplicateUrls",
    "inboundLinkers",
];

pub(crate) fn has_list(details: &Value) -> bool {
    LIST_FIELDS
        .iter()
        .any(|key| details[*key].get("_sonjooList").is_some())
}
fn cohort(list: &Value) -> Result<String> {
    match list["_sonjooList"].as_str() {
        Some("global") => Ok(format!(
            "global:{}",
            list["group"]
                .as_i64()
                .context("Missing global evidence group")?
        )),
        Some("inbound") => Ok(format!(
            "in:{}",
            list["own"].as_str().context("Missing incoming target")?
        )),
        Some("social" | "content") => Ok(format!(
            "group:{}",
            list["group"]
                .as_i64()
                .context("Missing comparison cohort")?
        )),
        _ => anyhow::bail!("Invalid URL evidence reference"),
    }
}

/// Stream a cohort in recording order while the caller holds its read snapshot.
fn visit_saved(
    db: &Connection,
    audit: i64,
    list: &Value,
    expected: u64,
    mut emit: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let key = cohort(list)?;
    let own = list["own"]
        .as_str()
        .context("Missing URL evidence identity")?;
    let mut select=db.prepare_cached("SELECT url FROM audit_url_evidence WHERE audit_id=?1 AND cohort=?2 AND identity IS NOT ?3 ORDER BY ordinal LIMIT ?4")?;
    let mut rows = select.query(params![audit, key, own, expected])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        emit(row.get_ref(0)?.as_str()?)?;
        count += 1;
    }
    anyhow::ensure!(count == expected, "Saved URL evidence is incomplete");
    Ok(())
}

pub(crate) fn preview_saved(
    db: &Connection,
    audit: i64,
    details: &mut Value,
    limit: u64,
) -> Result<()> {
    for field in LIST_FIELDS {
        let list = &details[field];
        if list.get("_sonjooList").is_none() {
            continue;
        }
        if list["_sonjooList"] == "global" {
            details[field] = evidence::preview(list, Lists::Saved(db, audit), limit)?;
            continue;
        }
        let expected = list["count"]
            .as_u64()
            .context("Missing URL count")?
            .min(limit);
        let mut urls = Vec::new();
        visit_saved(db, audit, list, expected, |url| {
            urls.push(Value::String(url.into()));
            Ok(())
        })?;
        details[field] = Value::Array(urls);
    }
    Ok(())
}

pub(crate) struct Details<'a>(pub(crate) &'a Value, pub(crate) Lists<'a>);
impl Serialize for Details<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let fields = self
            .0
            .as_object()
            .ok_or_else(|| S::Error::custom("Missing evidence fields"))?;
        let mut map = serializer.serialize_map(Some(fields.len()))?;
        for (name, value) in fields {
            if LIST_FIELDS.contains(&name.as_str()) && value.get("_sonjooList").is_some() {
                map.serialize_entry(name, &Urls(value, self.1))?;
            } else {
                map.serialize_entry(name, value)?;
            }
        }
        map.end()
    }
}
impl Serialize for Finding<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        if matches!(self.1, Lists::Inline) {
            return self.0.serialize(serializer);
        }
        let fields = self
            .0
            .as_object()
            .ok_or_else(|| S::Error::custom("Missing finding"))?;
        let mut map = serializer.serialize_map(Some(fields.len()))?;
        for (name, value) in fields {
            if name == "details" && value.is_object() {
                map.serialize_entry(name, &Details(value, self.1))?;
            } else if let Some(list) =
                evidence::message(&self.0["details"]).filter(|_| name == "message")
            {
                map.serialize_entry(name, &evidence::Message(list, self.1))?;
            } else {
                map.serialize_entry(name, value)?;
            }
        }
        map.end()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Comparison {
    Title,
    Description,
    Heading,
    Content,
    Social(&'static str),
}

impl Comparison {
    pub(crate) fn identity(self, url: &str) -> String {
        if matches!(self, Self::Title | Self::Description) {
            document(url)
        } else {
            url.to_owned()
        }
    }
    pub(crate) fn limit(self) -> Option<usize> {
        match self {
            Self::Title => Some(20),
            Self::Heading => Some(10),
            _ => None,
        }
    }
}

impl Peers {
    pub(crate) fn new() -> Result<Self> {
        let db = crate::resource::temporary_database()?;
        db.execute_batch("CREATE TABLE peer(id INTEGER PRIMARY KEY, url TEXT, normalized TEXT, resource TEXT, document TEXT, data BLOB NOT NULL);
          CREATE TABLE anchors(page INTEGER, data BLOB NOT NULL);
          CREATE INDEX anchors_for_page ON anchors(page);
          CREATE TABLE fragment_pages(url TEXT PRIMARY KEY, destination TEXT, page INTEGER, redirect TEXT, decoded TEXT) WITHOUT ROWID;
          CREATE TABLE fragment_targets(page INTEGER, target TEXT, PRIMARY KEY(page,target)) WITHOUT ROWID;
          CREATE INDEX exact ON peer(url);
          CREATE INDEX normalized ON peer(normalized);
          CREATE INDEX resource ON peer(resource);
          CREATE INDEX document ON peer(document);
          CREATE TABLE policies(id INTEGER PRIMARY KEY, policy TEXT UNIQUE);
          CREATE TABLE groups(id INTEGER PRIMARY KEY,policy INTEGER,data TEXT,n INTEGER,UNIQUE(policy,data));
          CREATE TABLE comparisons(g INTEGER,url TEXT,identity TEXT);
          CREATE INDEX by_value ON comparisons(g,url);
          CREATE INDEX by_identity ON comparisons(g,identity);
          CREATE INDEX by_occurrence ON comparisons(g);
          CREATE TABLE global_parts(g INTEGER,ordinal INTEGER,item INTEGER,data TEXT NOT NULL,PRIMARY KEY(g,ordinal)) WITHOUT ROWID;
          CREATE TABLE inbound(target TEXT,source TEXT);
          CREATE INDEX by_target ON inbound(target);")?;
        Ok(Self {
            db: Mutex::new(db),
            len: 0,
            error: Mutex::default(),
            messages: Mutex::default(),
        })
    }
    /// Store the next peer's anchors in document order without building
    /// either the LinkInfo vector or a parallel JSON array.
    pub(crate) fn stage_anchors(&mut self, page: &Context) -> Result<usize> {
        let db = self
            .db
            .get_mut()
            .map_err(|_| anyhow!("Peer index lock failed"))?;
        let tx = db.transaction()?;
        {
            let mut insert = tx.prepare_cached("INSERT INTO anchors VALUES (?1,?2)")?;
            for link in page.crawl_discovery_anchors() {
                // Both consumers require a valid URL. Explorer processes
                // its independent discovery evidence directly on the page.
                if link.href.len() <= crate::context::MAX_URL_BYTES
                    && crate::context::validate_url(&link.href).is_ok()
                {
                    insert.execute(params![self.len, serde_json::to_vec(&link)?])?;
                }
            }
        }
        tx.commit()?;
        Ok(self.len)
    }

    /// Index the effective document once, before evaluating any referring page.
    pub(crate) fn stage_fragments(&mut self, id: usize, page: &Context) -> Result<()> {
        let media = page
            .header("content-type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap()
            .trim();
        if !(200..300).contains(&page.status)
            || page.status == 206
            || !crate::explorer::is_html(page, media)
        {
            return Ok(());
        }
        let destination = page.document_url();
        if !destination.username().is_empty() || destination.password().is_some() {
            return Ok(());
        }
        let db = self
            .db
            .get_mut()
            .map_err(|_| anyhow!("Peer index lock failed"))?;
        let tx = db.transaction()?;
        // A Location without a fragment inherits the previous one. An explicit # resets it.
        let redirect = page.redirect_chain.iter().rev().find_map(|hop| {
            let (_, fragment) = hop["location"].as_str()?.split_once('#')?;
            Some(crate::rules::group3::fragment_parts(fragment))
        });
        // A direct capture takes precedence over an alias, regardless of crawl order.
        tx.execute(
            "INSERT OR REPLACE INTO fragment_pages VALUES (?1,?2,?3,?4,?5)",
            params![
                page.normalize_site_url(page.url.as_str()),
                destination.as_str(),
                id,
                redirect.as_ref().map(|(raw, _)| *raw),
                redirect.and_then(|(_, decoded)| decoded)
            ],
        )?;
        if destination.as_ref() != &page.url {
            tx.execute(
                "INSERT OR IGNORE INTO fragment_pages VALUES (?1,?2,?3,NULL,NULL)",
                params![
                    page.normalize_site_url(destination.as_str()),
                    destination.as_str(),
                    id
                ],
            )?;
        }
        {
            let mut add =
                tx.prepare_cached("INSERT OR IGNORE INTO fragment_targets VALUES (?1, ?2)")?;
            let rendered = page.fragment_render();
            for target in fragment_targets(rendered.as_ref().unwrap_or(&page.document)) {
                add.execute(params![id, target])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn fragment_target(
        &self,
        url: &str,
        raw: &str,
        decoded: &str,
    ) -> Result<Option<(String, bool, Option<String>)>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow!("Peer index lock failed"))?;
        Ok(db
            .prepare_cached(
                "SELECT destination, EXISTS(
                SELECT 1 FROM fragment_targets t WHERE t.page=p.page
                AND t.target IN (coalesce(p.redirect,?2),coalesce(p.decoded,p.redirect,?3))
                ), coalesce(p.decoded,p.redirect) FROM fragment_pages p WHERE p.url=?1",
            )?
            .query_row(params![url, raw, decoded], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?)
    }

    pub(crate) fn visit_anchors(
        context: Option<&Context>,
        page: &Value,
        mut emit: impl FnMut(&Value) -> Result<()>,
    ) -> Result<()> {
        if let Some(links) = page["crawlLinks"].as_array() {
            return links.iter().try_for_each(emit);
        }
        let id = page["_sonjooAnchorPage"]
            .as_u64()
            .context("Missing peer anchor index")?;
        let peers = context
            .and_then(|c| c.peers.as_ref())
            .context("Missing peer anchor database")?;
        let db = peers
            .db
            .lock()
            .map_err(|_| anyhow!("Peer index lock failed"))?;
        let mut query =
            db.prepare_cached("SELECT data FROM anchors WHERE page=?1 ORDER BY rowid")?;
        let mut rows = query.query([id])?;
        while let Some(row) = rows.next()? {
            emit(&serde_json::from_slice(row.get_ref(0)?.as_blob()?)?)?;
        }
        Ok(())
    }

    pub(crate) fn append(
        &mut self,
        row: &Value,
        filters: &crate::url_filter::UrlFilterOptions,
    ) -> Result<()> {
        let url = row["url"].as_str();
        self.db
            .get_mut()
            .map_err(|_| anyhow!("Peer index lock failed"))?
            .prepare_cached("INSERT INTO peer VALUES (?1,?2,?3,?4,?5,?6)")?
            .execute(params![
                self.len,
                url,
                url.map(|u| crate::url_filter::UrlFilter::normalize_with_options(u, filters)),
                url.map(crate::rules::group1::resource_key),
                url.map(document),
                serde_json::to_vec(row)?
            ])?;
        self.len += 1;
        Ok(())
    }
    pub(crate) fn update(&mut self, id: usize, row: &Value) -> Result<()> {
        let db = self
            .db
            .get_mut()
            .map_err(|_| anyhow!("Peer index lock failed"))?;
        anyhow::ensure!(
            db.prepare_cached("UPDATE peer SET data=?2 WHERE id=?1")?
                .execute(params![id, serde_json::to_vec(row)?])?
                == 1,
            "Missing peer row"
        );
        Ok(())
    }
    fn query(&self, sql: &str, key: impl rusqlite::ToSql) -> Result<Option<Value>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow!("Peer index lock failed"))?;
        let mut stmt = db.prepare_cached(sql)?;
        let data = stmt
            .query_row([key], |row| row.get::<_, Vec<u8>>(0))
            .optional()?;
        data.map(|bytes| Ok(serde_json::from_slice(&bytes)?))
            .transpose()
    }
    pub(crate) fn get(&self, id: usize) -> Result<Value> {
        self.query("SELECT data FROM peer WHERE id=?1", id)?
            .context("Missing indexed peer")
    }
    pub(crate) fn lookup(&self, kind: Identity, key: &str) -> Result<Option<Value>> {
        let sql = match kind {
            Identity::Exact => "SELECT data FROM peer WHERE url=?1 ORDER BY id LIMIT 1",
            Identity::Normalized => "SELECT data FROM peer WHERE normalized=?1 ORDER BY id LIMIT 1",
            Identity::Resource => "SELECT data FROM peer WHERE resource=?1 ORDER BY id LIMIT 1",
            Identity::Document => "SELECT data FROM peer WHERE document=?1 ORDER BY id LIMIT 1",
        };
        self.query(sql, key)
    }
    // Never hold the connection across callbacks. Eligibility may itself
    // read the peer index and capture bodies.
    pub(crate) fn matching(
        &self,
        policy: &str,
        value: &str,
        extract: impl Fn(&Value) -> Option<String>,
        own: &str,
        mode: Comparison,
    ) -> Result<Matches> {
        let lock = || {
            self.db
                .lock()
                .map_err(|_| anyhow!("Peer index lock failed"))
        };
        let existing = lock()?
            .prepare_cached("SELECT id FROM policies WHERE policy=?1")?
            .query_row([policy], |r| r.get::<_, i64>(0))
            .optional()?;
        let id = if let Some(id) = existing {
            id
        } else {
            let id = lock()?
                .prepare_cached("INSERT INTO policies(policy) VALUES(?1) RETURNING id")?
                .query_row([policy], |r| r.get::<_, i64>(0))?;
            for i in 0..self.len {
                let page = self.get(i)?;
                if let (Some(url), Some(data)) = (page["url"].as_str(), extract(&page)) {
                    let db = lock()?;
                    let group:i64=db.prepare_cached("INSERT INTO groups(policy,data,n) VALUES(?1,?2,1) ON CONFLICT(policy,data) DO UPDATE SET n=n+1 RETURNING id")?.query_row(params![id,data],|r|r.get(0))?;
                    db.prepare_cached("INSERT INTO comparisons VALUES(?1,?2,?3)")?
                        .execute(params![group, url, mode.identity(url)])?;
                }
            }
            id
        };
        let db = lock()?;
        let Some((group, total)) = db
            .prepare_cached("SELECT id,n FROM groups WHERE policy=?1 AND data=?2")?
            .query_row(params![id, value], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, usize>(1)?))
            })
            .optional()?
        else {
            return Ok(Matches::default());
        };
        let own = mode.identity(own);
        let excluded: usize = db
            .prepare_cached("SELECT count(*) FROM comparisons WHERE g=?1 AND identity=?2")?
            .query_row(params![group, own], |r| r.get(0))?;
        let count = total
            .checked_sub(excluded)
            .ok_or_else(|| anyhow!("Invalid comparison counts"))?;
        // Only an exact-content message needs the first URL before publishing.
        // A reference stays private to the spool. The serializer checks that
        // the entire recorded sequence is present before accepting the row.
        let list = (mode.limit().is_none() && count > 128).then(|| {
            json!({
                "_sonjooList":if matches!(mode,Comparison::Social(_)) {"social"}else{"content"},
                "group":group,"own":own,"count":count
            })
        });
        let limit = if list.is_some() {
            1
        } else {
            count.min(mode.limit().unwrap_or(count))
        };
        let mut stmt = db.prepare_cached(if matches!(mode, Comparison::Social(_)) {
            "SELECT url FROM comparisons WHERE g=?1 AND identity!=?2 ORDER BY rowid LIMIT ?3"
        } else {
            "SELECT url FROM comparisons WHERE g=?1 AND identity!=?2 ORDER BY url LIMIT ?3"
        })?;
        let urls = stmt
            .query_map(params![group, own, limit], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        anyhow::ensure!(urls.len() == limit, "Incomplete comparison inventory");
        Ok(Matches { count, urls, list })
    }

    pub(crate) fn has_linkers(&self, target: &str) -> Result<bool> {
        Ok(self
            .db
            .lock()
            .map_err(|_| anyhow!("Peer index lock failed"))?
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM inbound WHERE target=?1)")?
            .query_row([target], |row| row.get(0))?)
    }

    pub(crate) fn linker(&self, target: &str, source: &str) -> Result<()> {
        self.db
            .lock()
            .map_err(|_| anyhow!("Peer index lock failed"))?
            .prepare_cached("INSERT INTO inbound VALUES(?1,?2)")?
            .execute([target, source])?;
        Ok(())
    }

    /// Copy a cohort once, even when every page cites every other page.
    /// Preserve its order and exclude the requesting identity at read time.
    pub(crate) fn save_lists(&self, db: &Connection, audit: i64, details: &Value) -> Result<()> {
        for field in LIST_FIELDS {
            let list = &details[field];
            if list.get("_sonjooList").is_none() {
                continue;
            }
            let key = cohort(list)?;
            if db.prepare_cached("SELECT EXISTS(SELECT 1 FROM audit_url_evidence WHERE audit_id=?1 AND cohort=?2)")?
                .query_row(params![audit,key],|row|row.get::<_,bool>(0))?{continue;}
            let mut insert =
                db.prepare_cached("INSERT INTO audit_url_evidence VALUES(?1,?2,?3,?4,?5)")?;
            let source = self
                .db
                .lock()
                .map_err(|_| anyhow!("Peer index lock failed"))?;
            let mut select = source.prepare_cached(match list["_sonjooList"].as_str() {
                Some("global") => {
                    "SELECT data,CAST(item AS TEXT) FROM global_parts WHERE g=?1 ORDER BY ordinal"
                }
                Some("content") => {
                    "SELECT url,identity FROM comparisons WHERE g=?1 ORDER BY url,rowid"
                }
                Some("social") => "SELECT url,identity FROM comparisons WHERE g=?1 ORDER BY rowid",
                Some("inbound") => "SELECT source,NULL FROM inbound WHERE target=?2 ORDER BY rowid",
                _ => anyhow::bail!("Invalid URL evidence reference"),
            })?;
            let mut rows = if list["_sonjooList"] == "inbound" {
                select.query(params![None::<i64>, list["own"].as_str()])?
            } else {
                select.query([list["group"].as_i64()])?
            };
            let mut position = 0i64;
            while let Some(row) = rows.next()? {
                insert.execute(params![
                    audit,
                    key,
                    position,
                    row.get_ref(1)?.as_str_or_null()?,
                    row.get_ref(0)?.as_str()?
                ])?;
                position += 1;
            }
            anyhow::ensure!(position > 0, "Empty URL evidence cohort");
        }
        Ok(())
    }

    pub(crate) fn preview_details(&self, row: &mut Value, limit: u64) -> Result<()> {
        for key in LIST_FIELDS {
            let list = &row["details"][key];
            if list.get("_sonjooList").is_none() {
                continue;
            }
            if list["_sonjooList"] == "global" {
                row["details"][key] = evidence::preview(list, Lists::Live(self), limit)?;
                continue;
            }
            let mut prefix = Vec::new();
            self.visit_list(
                list,
                |url| {
                    prefix.push(Value::String(url.into()));
                    Ok(())
                },
                list["count"].as_u64().context("Missing URL count")?,
                Some(limit),
            )?;
            row["details"][key] = Value::Array(prefix);
        }
        Ok(())
    }
    fn visit_list(
        &self,
        list: &Value,
        mut visit: impl FnMut(&str) -> Result<()>,
        expected: u64,
        limit: Option<u64>,
    ) -> Result<()> {
        let sql = match list["_sonjooList"].as_str() {
            Some("content") => {
                "SELECT rowid,url FROM comparisons WHERE g=?1 AND identity!=?2 AND (url,rowid)>(?4,?3) ORDER BY url,rowid LIMIT 128"
            }
            Some("social") => {
                "SELECT rowid,url FROM comparisons WHERE g=?1 AND identity!=?2 AND rowid>?3 ORDER BY rowid LIMIT 128"
            }
            Some("inbound") => {
                "SELECT rowid,source FROM inbound WHERE target=?2 AND rowid>?3 ORDER BY rowid LIMIT 128"
            }
            _ => anyhow::bail!("Invalid finding index"),
        };
        let mut last = String::new();
        let mut ordinal = 0i64;
        let mut n = 0u64;
        loop {
            // No connection lock may be held across a caller's Write implementation.
            let mut batch = Vec::new();
            {
                let db = self
                    .db
                    .lock()
                    .map_err(|_| anyhow!("Peer index lock failed"))?;
                let mut stmt = db.prepare_cached(sql)?;
                let args = params![list["group"].as_i64(), list["own"].as_str(), ordinal, last];
                let n_args = stmt.parameter_count();
                let mut rows = stmt.query(&args[..n_args])?;
                let mut bytes = 0;
                while let Some(row) = rows.next()? {
                    ordinal = row.get(0)?;
                    let url: String = row.get(1)?;
                    bytes += url.len();
                    batch.push(url);
                    if bytes >= 65536 {
                        break;
                    }
                }
            }
            let Some(tail) = batch.last() else { break };
            last.clone_from(tail);
            for url in batch {
                visit(&url)?;
                n += 1;
                if limit == Some(n) {
                    return Ok(());
                }
            }
        }
        anyhow::ensure!(n == expected, "Incomplete finding URL sequence");
        Ok(())
    }

    // Rule functions return findings, not Result. Fail the enclosing audit at
    // the page boundary, even if a rule interprets a missing row as unobserved.
    pub(crate) fn capture<T>(&self, r: Result<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(err) => {
                self.error
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_or_insert(err);
                None
            }
        }
    }
    pub(crate) fn check(&self) -> Result<()> {
        if let Some(e) = self
            .error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            anyhow::bail!("Peer index failure: {e:#}");
        }
        Ok(())
    }
}

pub(crate) fn fragment_targets(document: &scraper::Html) -> impl Iterator<Item = &str> {
    static TARGETS: std::sync::LazyLock<scraper::Selector> =
        std::sync::LazyLock::new(|| scraper::Selector::parse("[id], a[name]").unwrap());
    document
        .select(&TARGETS)
        .flat_map(|el| {
            let node = el.value();
            [
                node.attr("id"),
                (node.name() == "a").then(|| node.attr("name")).flatten(),
            ]
        })
        .flatten()
}

impl Context {
    pub(crate) fn fragment_render(&self) -> Option<scraper::Html> {
        let html = self
            .rendered_html
            .as_deref()
            .filter(|s| !s.trim().is_empty())?;
        (self.rendered_document_url()?.origin() == self.document_url().origin())
            .then(|| scraper::Html::parse_document(html))
    }

    pub(crate) fn peer_count(&self) -> usize {
        self.peers.as_ref().map_or(self.site_pages.len(), |p| p.len)
    }
    pub(crate) fn peer_at(&self, i: usize) -> Option<Value> {
        if i >= self.peer_count() {
            return None;
        }
        match &self.peers {
            Some(p) => p.capture(p.get(i)),
            None => self.site_pages.get(i).cloned(),
        }
    }
    pub(crate) fn peer_rows(&self) -> impl Iterator<Item = Value> + '_ {
        (0..self.peer_count()).map_while(|i| self.peer_at(i))
    }
    pub(crate) fn lookup_peer(&self, kind: Identity, key: &str) -> Option<Value> {
        if let Some(index) = &self.peers {
            return index.capture(index.lookup(kind, key)).flatten();
        }
        self.site_pages
            .iter()
            .find(|p| {
                p["url"].as_str().is_some_and(|url| match kind {
                    Identity::Exact => url == key,
                    Identity::Normalized => self.normalize_site_url(url) == key,
                    Identity::Resource => crate::rules::group1::resource_key(url) == key,
                    Identity::Document => document(url) == key,
                })
            })
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn grouped_matches_preserve_counts_order_and_fragment_semantics() -> Result<()> {
        let mut peers = Peers::new()?;
        for i in (0..100).rev() {
            let url = format!("https://example.test/{:03}#{}", i / 2, i);
            peers.append(&json!({"url":url}), &Default::default())?;
        }
        let own = "https://example.test/000#0";
        for (mode, policy, total, shown) in [
            (Comparison::Title, "title", 98, 20),
            (Comparison::Heading, "heading", 99, 10),
            (Comparison::Social("title"), "og", 99, 99),
        ] {
            let result = peers.matching(policy, "same", |_| Some("same".into()), own, mode)?;
            assert_eq!(result.count, total);
            assert_eq!(result.urls.len(), shown);
            assert!(!result.urls.iter().any(|u| u == own));
            if policy == "og" {
                assert!(result.urls[0].ends_with("#99"));
            } else {
                assert!(result.urls.is_sorted());
            }
        }
        Ok(())
    }
    #[test]
    fn indexed_peers_keep_first_identity_occurrence_and_surface_read_failures() -> Result<()> {
        let mut peers = Peers::new()?;
        for i in 0..1024 {
            peers.append(
                &json!({"url":format!("https://example.test/%61#{i}"),"id":i}),
                &Default::default(),
            )?;
        }
        assert_eq!(
            peers
                .lookup(Identity::Resource, "https://example.test/a")?
                .unwrap()["id"],
            0
        );
        assert_eq!(
            peers
                .lookup(Identity::Document, "https://example.test/%61")?
                .unwrap()["id"],
            0
        );
        assert_eq!(
            peers
                .lookup(Identity::Exact, "https://example.test/%61#54")?
                .unwrap()["id"],
            54
        );
        assert_eq!(peers.get(1023)?["id"], 1023);
        peers
            .db
            .get_mut()
            .unwrap()
            .execute("DELETE FROM peer WHERE id=0", [])?;
        assert!(peers.capture(peers.get(0)).is_none());
        assert!(peers.check().is_err());
        Ok(())
    }
}
