//! One ordinal per occurrence. Repeated locations and document provenance
//! must survive discovery, checkpointing and replay.
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::ser::{Error as _, SerializeSeq};
use serde_json::Value;
use std::sync::{Arc, Mutex, Weak};

#[derive(Debug)]
pub struct Rows {
    db: Mutex<Connection>,
    pub(crate) validation: std::sync::OnceLock<(url::Origin, Vec<Value>)>,
    pub(crate) dates: std::sync::OnceLock<(Option<i64>, Vec<Value>)>,
    pub(crate) len: usize,
    has_entries: bool,
    error: Mutex<Option<anyhow::Error>>,
}
impl Rows {
    pub(crate) fn new() -> Result<Self> {
        let db = Connection::open("")?;
        db.execute_batch(
            "PRAGMA cache_size=-1024; PRAGMA mmap_size=0; PRAGMA temp_store=FILE;
            CREATE TABLE sources(id INTEGER PRIMARY KEY,url TEXT UNIQUE);
            CREATE TABLE items(id INTEGER PRIMARY KEY,loc TEXT,key TEXT,data TEXT,source INTEGER);
            CREATE INDEX identity ON items(key);
            CREATE TABLE prior(key TEXT UNIQUE,url TEXT);
            CREATE TABLE normalized(url TEXT PRIMARY KEY) WITHOUT ROWID;
            BEGIN;",
        )?;
        Ok(Self {
            db: Mutex::new(db),
            validation: Default::default(),
            dates: Default::default(),
            len: 0,
            has_entries: false,
            error: Mutex::default(),
        })
    }
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.db
            .lock()
            .map_err(|_| anyhow!("Sitemap index lock failed"))
    }
    pub(crate) fn append(&mut self, url: &str, entry: &Value, source: Option<&str>) -> Result<()> {
        let db = self
            .db
            .get_mut()
            .map_err(|_| anyhow!("Sitemap index lock failed"))?;
        if let Some(source) = source {
            db.prepare_cached("INSERT OR IGNORE INTO sources(url) VALUES(?1)")?
                .execute([source])?;
        }
        db.prepare_cached(
            "INSERT INTO items VALUES(?1,?2,?3,?4,(SELECT id FROM sources WHERE url=?5))",
        )?
        .execute(params![
            self.len,
            url,
            crate::rules::group1::resource_key(url),
            serde_json::to_string(entry)?,
            source
        ])?;
        self.has_entries |= !entry.is_null();
        self.len += 1;
        Ok(())
    }
    pub(crate) fn url(&self, id: usize) -> Result<String> {
        let db = self.lock()?;
        let value = db
            .prepare_cached("SELECT loc FROM items WHERE id=?1")?
            .query_row([id], |r| r.get(0))?;
        Ok(value)
    }
    pub(crate) fn item(&self, id: usize) -> Result<(Value, Option<String>)> {
        let db = self.lock()?;
        let (data,source)=db.prepare_cached("SELECT data,url FROM items LEFT JOIN sources ON source=sources.id WHERE items.id=?1")?
            .query_row([id],|r|Ok((r.get::<_,String>(0)?,r.get(1)?)))?;
        Ok((serde_json::from_str(&data)?, source))
    }
    pub(crate) fn visit(&self, mut f: impl FnMut(&str) -> Result<()>) -> Result<()> {
        for i in 0..self.len {
            f(&self.url(i)?)?;
        }
        Ok(())
    }
    pub(crate) fn remember(&self, key: &str, url: &str) -> Result<()> {
        self.lock()?
            .prepare_cached("INSERT OR IGNORE INTO prior VALUES(?1,?2)")?
            .execute(params![key, url])?;
        Ok(())
    }
    pub(crate) fn history(&self, mut f: impl FnMut(&str) -> Result<()>) -> Result<()> {
        let db = self.lock()?;
        let mut stmt = db.prepare("SELECT url FROM prior ORDER BY rowid")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            f(row.get_ref(0)?.as_str()?)?;
        }
        Ok(())
    }
    pub(crate) fn capture<T>(&self, result: Result<T>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                self.error
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_or_insert(e);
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
            anyhow::bail!("Sitemap staging failed: {e:#}")
        }
        Ok(())
    }
    pub(crate) fn common_day(&self) -> Result<Option<(String, usize)>> {
        let db = self.lock()?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS days(day TEXT UNIQUE,n INTEGER); DELETE FROM days;",
        )?;
        let mut stmt =
            db.prepare("SELECT json_extract(data,'$.lastmod') FROM items ORDER BY id")?;
        let mut rows = stmt.query([])?;
        let mut insert =
            db.prepare("INSERT INTO days VALUES(?1,1) ON CONFLICT(day) DO UPDATE SET n=n+1")?;
        while let Some(row) = rows.next()? {
            if let Some(date) = row
                .get_ref(0)?
                .as_str_or_null()?
                .and_then(super::parse_lastmod)
            {
                insert.execute([date.format("%Y-%m-%d").to_string()])?;
            }
        }
        Ok(db
            .query_row(
                "SELECT day,n FROM days ORDER BY n DESC,rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }
    pub(crate) fn first(&self, url: &str) -> Result<Option<Value>> {
        let db = self.lock()?;
        let value = db
            .prepare_cached("SELECT data FROM items WHERE key=?1 ORDER BY id LIMIT 1")?
            .query_row([crate::rules::group1::resource_key(url)], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        value
            .map(|text| Ok(serde_json::from_str(&text)?))
            .transpose()
    }
    pub(crate) fn index_urls(&self, options: &crate::url_filter::UrlFilterOptions) -> Result<()> {
        let db = self.lock()?;
        let mut select = db.prepare("SELECT loc FROM items ORDER BY id")?;
        let mut insert = db.prepare("INSERT OR IGNORE INTO normalized VALUES(?1)")?;
        let mut rows = select.query([])?;
        while let Some(row) = rows.next()? {
            insert.execute([crate::url_filter::UrlFilter::normalize_with_options(
                row.get_ref(0)?.as_str()?,
                options,
            )])?;
        }
        Ok(())
    }
    pub(crate) fn contains(&self, key: &str) -> Result<bool> {
        Ok(self
            .lock()?
            .prepare_cached("SELECT 1 FROM normalized WHERE url=?1")?
            .exists([key])?)
    }
    pub(crate) fn duplicates(&self) -> Result<(usize, usize, Vec<String>)> {
        let db = self.lock()?;
        let mut stmt=db.prepare("SELECT key FROM (SELECT key,id,row_number() OVER (PARTITION BY key ORDER BY id) AS occurrence FROM items)
            WHERE occurrence=2 ORDER BY id")?;
        let mut rows = stmt.query([])?;
        let mut count = 0;
        let mut examples = Vec::new();
        while let Some(row) = rows.next()? {
            count += 1;
            if examples.len() < 5 {
                examples.push(row.get(0)?);
            }
        }
        Ok((
            db.query_row("SELECT count(DISTINCT key) FROM items", [], |r| r.get(0))?,
            count,
            examples,
        ))
    }
    pub(crate) fn unique(&self, mut f: impl FnMut(&str)) -> Result<usize> {
        let db = self.lock()?;
        let mut stmt=db.prepare("SELECT loc FROM items WHERE id IN (SELECT min(id) FROM items GROUP BY key) ORDER BY id")?;
        let mut rows = stmt.query([])?;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            f(row.get_ref(0)?.as_str()?);
            count += 1;
        }
        Ok(count)
    }
    pub(crate) fn sources(&self) -> Result<(usize, usize, Vec<Value>)> {
        let db = self.lock()?;
        let tracked = db.query_row(
            "SELECT count(DISTINCT key) FROM items WHERE source IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let mut query = db.prepare(
            "SELECT key FROM items GROUP BY key HAVING count(DISTINCT source)>1 ORDER BY key",
        )?;
        let mut docs=db.prepare("SELECT sources.url FROM items JOIN sources ON items.source=sources.id WHERE key=?1 GROUP BY source ORDER BY min(items.id)")?;
        let mut rows = query.query([])?;
        let mut count = 0;
        let mut examples = Vec::new();
        while let Some(row) = rows.next()? {
            count += 1;
            if examples.len() < 10 {
                let key = row.get_ref(0)?.as_str()?;
                let urls = docs
                    .query_map([key], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                examples.push(serde_json::json!({"url":key,"sitemaps":urls}));
            }
        }
        Ok((tracked, count, examples))
    }
}

impl serde::Serialize for Rows {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.len))?;
        for i in 0..self.len {
            seq.serialize_element(&self.url(i).map_err(S::Error::custom)?)?;
        }
        seq.end()
    }
}

/// Adjacent pages normally share an inventory. Remember one weak identity
/// so a later allocation cannot reuse its address. Consumers must apply
/// occurrences idempotently when distinct inventories alternate.
#[derive(Default)]
pub(crate) enum LastInventory {
    #[default]
    Empty,
    Indexed(Weak<Rows>),
    Supplied(Weak<Vec<String>>),
}

impl LastInventory {
    pub(crate) fn visit_changes(
        &mut self,
        page: &crate::context::Context,
        visit: impl FnMut(&str) -> Result<()>,
    ) -> Result<()> {
        let next = if let Some(rows) = &page.sitemap_rows {
            let id = Arc::downgrade(rows);
            if matches!(self, Self::Indexed(last) if last.ptr_eq(&id)) {
                return Ok(());
            }
            Self::Indexed(id)
        } else {
            let id = Arc::downgrade(&page.sitemap_urls);
            if matches!(self, Self::Supplied(last) if last.ptr_eq(&id)) {
                return Ok(());
            }
            Self::Supplied(id)
        };
        page.visit_sitemap_locations(visit)?;
        *self = next;
        Ok(())
    }
}

impl crate::context::Context {
    /// Visit each recorded location, including duplicates, in source order.
    pub fn visit_sitemap_locations(&self, mut visit: impl FnMut(&str) -> Result<()>) -> Result<()> {
        if let Some(rows) = &self.sitemap_rows {
            return rows.visit(visit);
        }
        for url in self.sitemap_urls.iter() {
            visit(url)?;
        }
        Ok(())
    }
    pub fn sitemap_count(&self) -> usize {
        self.sitemap_rows
            .as_ref()
            .map_or(self.sitemap_urls.len(), |r| r.len)
    }
    pub(crate) fn locations(&self) -> impl Iterator<Item = String> + '_ {
        (0..self.sitemap_count()).map_while(|i| match &self.sitemap_rows {
            Some(r) => r.capture(r.url(i)),
            None => Some(self.sitemap_urls[i].clone()),
        })
    }
    pub(crate) fn entry_rows(&self) -> Option<&Rows> {
        self.sitemap_rows.as_deref().filter(|r| r.has_entries)
    }
    pub(crate) fn sitemap_items(&self) -> impl Iterator<Item = Value> + '_ {
        let len = self
            .entry_rows()
            .map_or(self.sitemap_entries.len(), |r| r.len);
        (0..len).map_while(|i| match self.entry_rows() {
            Some(r) => r.capture(r.item(i)).map(|(entry, _)| entry),
            None => Some(self.sitemap_entries[i].clone()),
        })
    }
}
