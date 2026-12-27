//! Per-crawl disk index. Durable inputs are journal pages, completed records and
//! sitemap evidence. Replaying those inputs rebuilds this disposable projection.
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::ser::{Error as _, Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_json::Value;

pub(crate) const FIRST: &str = "_firstDiscovery";
pub(crate) const SOURCES: &str = "_discoverySources";
pub(crate) const DEPTH: &str = "_depthByUrl";
pub(crate) const MEASUREMENT: &str = "_discoveryMeasurement";
pub(crate) const OBSERVATION: &str = "pages";

pub(crate) struct Inventory {
    db: Connection,
    len: usize,
    pub(crate) errors: usize,
    pub(crate) blocked: usize,
    pub(crate) rate_limited: usize,
    pub(crate) not_fetched: usize,
}

impl Inventory {
    pub(crate) fn new() -> Result<Self> {
        // Batch this disposable projection in one file-backed transaction.
        // Its durable inputs have their own journal and commit boundaries.
        let db = crate::resource::scratch()?;
        db.execute_batch(
            "CREATE TABLE fields(section TEXT NOT NULL, url TEXT NOT NULL, data TEXT NOT NULL,
                PRIMARY KEY(section,url)) WITHOUT ROWID;
             CREATE TABLE records(url TEXT, data TEXT NOT NULL);
             CREATE INDEX by_url ON records(url);
             CREATE TABLE extra(url TEXT PRIMARY KEY, reason TEXT) WITHOUT ROWID;
             CREATE TABLE measured(url TEXT PRIMARY KEY) WITHOUT ROWID;
             CREATE TABLE captured(url TEXT PRIMARY KEY, ordinal INTEGER NOT NULL, included INTEGER NOT NULL) WITHOUT ROWID;
             CREATE TABLE deferred(url TEXT NOT NULL);
             CREATE TABLE pending(url TEXT NOT NULL UNIQUE);
             CREATE TABLE replay(url TEXT);
             CREATE TABLE updates(data TEXT);",
        )?;
        Ok(Self {
            db,
            len: 0,
            errors: 0,
            blocked: 0,
            rate_limited: 0,
            not_fetched: 0,
        })
    }

    pub(crate) fn import(records: &[Value], snapshot: &Value) -> Result<Self> {
        let mut index = Self::new()?;
        for record in records {
            index.append(record)?;
        }
        for section in [DEPTH, SOURCES, FIRST, MEASUREMENT] {
            for (url, data) in snapshot[section].as_object().into_iter().flatten() {
                index.set(section, url, data)?;
            }
        }
        for page in snapshot[OBSERVATION].as_array().into_iter().flatten() {
            if let Some(url) = page["url"].as_str() {
                index.set(OBSERVATION, url, page)?;
            }
        }
        Ok(index)
    }

    pub(crate) fn clear(&mut self, section: &str) -> Result<()> {
        if section == "pageRecords" {
            self.db.execute("DELETE FROM records", [])?;
            self.len = 0;
            self.errors = 0;
            self.blocked = 0;
            self.rate_limited = 0;
        } else {
            self.db
                .execute("DELETE FROM fields WHERE section=?1", [section])?;
        }
        Ok(())
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn append(&mut self, record: &Value) -> Result<()> {
        self.db
            .prepare_cached("INSERT INTO records(url,data) VALUES (?1,?2)")?
            .execute(params![
                record["url"].as_str(),
                serde_json::to_string(record)?
            ])?;
        self.len += 1;
        self.errors += usize::from(record["error"].is_string());
        self.blocked += usize::from(record["blocked"] == true);
        self.rate_limited += usize::from(record["rateLimited"] == true);
        Ok(())
    }

    pub(crate) fn mark_error(&self, url: &str, error: &str) -> Result<()> {
        self.db
            .prepare_cached("UPDATE records SET data=json_set(data,'$.error',?2) WHERE url=?1")?
            .execute(params![url, error])?;
        Ok(())
    }

    pub(crate) fn record(&self, url: &str) -> Result<Option<Value>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT data FROM records WHERE url=?1 ORDER BY rowid LIMIT 1")?;
        let mut rows = statement.query([url])?;
        rows.next()?
            .map(|row| Ok(serde_json::from_str(row.get_ref(0)?.as_str()?)?))
            .transpose()
    }

    pub(crate) fn mark_unobserved(&self, url: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached("INSERT OR IGNORE INTO fields VALUES ('unobserved',?1,'true')")?
            .execute([url])?
            != 0)
    }

    pub(crate) fn register_pages(
        &self,
        pages: &(impl crate::context::ContextAccess + ?Sized),
        included: bool,
    ) -> Result<()> {
        let mut stmt = self
            .db
            .prepare_cached("INSERT OR REPLACE INTO captured VALUES (?1,?2,?3)")?;
        for i in 0..pages.len() {
            stmt.execute(params![pages.url(i)?, i, included])?;
        }
        Ok(())
    }

    pub(crate) fn captured(&self, url: &str) -> Result<Option<(usize, bool)>> {
        Ok(self
            .db
            .prepare_cached("SELECT ordinal,included FROM captured WHERE url=?1")?
            .query_row([url], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?)
    }

    /// Adjacent rows with the same URL can be reduced to a single access verdict.
    pub(crate) fn visit_missing(
        &self,
        mut visit: impl FnMut(&str, Value) -> Result<()>,
    ) -> Result<()> {
        let mut stmt = self.db.prepare(
            "SELECT r.url,r.data FROM records r WHERE r.url IS NOT NULL AND NOT EXISTS
            (SELECT 1 FROM captured c WHERE c.url=r.url AND c.included=1) ORDER BY r.url,r.rowid",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            visit(
                row.get_ref(0)?.as_str()?,
                serde_json::from_str(row.get_ref(1)?.as_str()?)?,
            )?;
        }
        Ok(())
    }

    pub(crate) fn visit_urls(&self, mut visit: impl FnMut(&str) -> Result<()>) -> Result<()> {
        let mut stmt = self
            .db
            .prepare("SELECT url FROM records WHERE url IS NOT NULL ORDER BY rowid")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?)?;
        }
        Ok(())
    }

    pub(crate) fn visit_records(&self, mut visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        let mut stmt = self.db.prepare("SELECT data FROM records ORDER BY rowid")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            visit(serde_json::from_str(row.get_ref(0)?.as_str()?)?)?;
        }
        Ok(())
    }

    // Sources can arrive after the page, e.g. a later canonical or sitemap.
    pub(crate) fn attach_sources(&self) -> Result<()> {
        self.db.execute(
            "UPDATE records AS r SET data=json_set(r.data,'$.discoverySources',json(f.data))
             FROM fields f WHERE f.section=?1 AND f.url=r.url",
            [SOURCES],
        )?;
        Ok(())
    }

    pub(crate) fn set(&self, section: &str, url: &str, value: &Value) -> Result<()> {
        self.set_encoded(section, url, &serde_json::to_string(value)?)
    }

    pub(crate) fn set_encoded(&self, section: &str, url: &str, data: &str) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR REPLACE INTO fields VALUES (?1,?2,?3)")?
            .execute(params![section, url, data])?;
        Ok(())
    }

    pub(crate) fn get(&self, section: &str, url: &str) -> Result<Value> {
        let mut statement = self
            .db
            .prepare_cached("SELECT data FROM fields WHERE section=?1 AND url=?2")?;
        let mut rows = statement.query(params![section, url])?;
        match rows.next()? {
            Some(row) => Ok(serde_json::from_str(row.get_ref(0)?.as_str()?)?),
            None => Ok(Value::Null),
        }
    }

    pub(crate) fn visit(
        &self,
        section: &str,
        mut visit: impl FnMut(&str, Value) -> Result<()>,
    ) -> Result<()> {
        let mut stmt = self
            .db
            .prepare("SELECT url,data FROM fields WHERE section=?1 ORDER BY url")?;
        let mut rows = stmt.query([section])?;
        while let Some(row) = rows.next()? {
            visit(
                row.get_ref(0)?.as_str()?,
                serde_json::from_str(row.get_ref(1)?.as_str()?)?,
            )?;
        }
        Ok(())
    }

    pub(crate) fn depth(&self, url: &str) -> Result<usize> {
        Ok(self
            .get(DEPTH, url)?
            .as_u64()
            .unwrap_or_default()
            .try_into()?)
    }

    pub(crate) fn restore_discovery(&self, snapshot: &Value) -> Result<()> {
        for (url, first) in snapshot[FIRST].as_object().into_iter().flatten() {
            if matches!(
                first["source"].as_str(),
                Some(
                    "entry"
                        | "import"
                        | "gsc"
                        | "ga4"
                        | "link"
                        | "javascript"
                        | "canonical"
                        | "redirect"
                        | "sitemap"
                )
            ) && crate::context::validate_url(url).is_ok()
                && (first["parent"].is_null()
                    || first["parent"]
                        .as_str()
                        .is_some_and(|raw| crate::context::validate_url(raw).is_ok()))
            {
                self.set(
                    FIRST,
                    url,
                    &serde_json::json!({"source":first["source"],"parent":first["parent"]}),
                )?;
            }
        }
        for section in [SOURCES, DEPTH] {
            for url in snapshot[section]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
            {
                if self.get(FIRST, url)?.is_null() {
                    self.set(FIRST, url, &Value::Null)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn source(&self, url: &str, kind: &str) -> Result<()> {
        self.source_from(url, kind, None)
    }

    pub(crate) fn source_from(&self, url: &str, kind: &str, parent: Option<&str>) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT OR IGNORE INTO fields VALUES (?1,?2,json_object('source',?3,'parent',?4))",
            )?
            .execute(params![FIRST, url, kind, parent])?;
        self.db
            .prepare_cached(
                "INSERT INTO fields VALUES (?1,?2,json_array(?3))
             ON CONFLICT(section,url) DO UPDATE SET data=json_insert(data,'$[#]',?3)
             WHERE NOT EXISTS (SELECT 1 FROM json_each(fields.data) WHERE value=?3)",
            )?
            .execute(params![SOURCES, url, kind])?;
        Ok(())
    }

    pub(crate) fn extra(&self, url: &str, reason: Option<&str>) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO extra VALUES (?1,?2) ON CONFLICT(url) DO UPDATE SET reason=?2
             WHERE ?2 IS NULL OR ?2='depth-limit'",
            )?
            .execute(params![url, reason])?;
        Ok(())
    }

    pub(crate) fn clear_depth_limit(&self, url: &str) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM extra WHERE url=?1 AND reason='depth-limit'")?
            .execute([url])?;
        Ok(())
    }

    pub(crate) fn is_extra(&self, url: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached("SELECT 1 FROM extra WHERE url=?1")?
            .exists([url])?)
    }

    pub(crate) fn measured(&self, url: &str, destination: &str) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR IGNORE INTO measured VALUES (?1),(?2)")?
            .execute([url, destination])?;
        Ok(())
    }

    pub(crate) fn visit_extra(
        &self,
        mut visit: impl FnMut(&str, Option<&str>, bool) -> Result<()>,
    ) -> Result<()> {
        let mut stmt = self.db.prepare(
            "SELECT e.url,e.reason,m.url IS NOT NULL FROM extra e
             LEFT JOIN measured m ON e.url=m.url ORDER BY e.url",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            visit(
                row.get_ref(0)?.as_str()?,
                row.get_ref(1)?.as_str_or_null()?,
                row.get(2)?,
            )?;
        }
        Ok(())
    }

    pub(crate) fn defer(&mut self, url: &str) -> Result<()> {
        self.db
            .prepare_cached("INSERT INTO deferred VALUES (?1)")?
            .execute([url])?;
        self.not_fetched += 1;
        Ok(())
    }

    pub(crate) fn finish_pending(&self) -> Result<()> {
        // Unstarted work comes before in-flight requests abandoned at the deadline.
        self.db.execute(
            "INSERT OR IGNORE INTO pending SELECT url FROM deferred ORDER BY rowid",
            [],
        )?;
        Ok(())
    }

    pub(crate) fn pending(&self, url: &str) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR IGNORE INTO pending VALUES (?1)")?
            .execute([url])?;
        Ok(())
    }

    pub(crate) fn has_pending(&self) -> Result<bool> {
        Ok(self
            .db
            .prepare("SELECT 1 FROM pending LIMIT 1")?
            .exists([])?)
    }

    pub(crate) fn save_replay(&self, url: Option<&str>) -> Result<()> {
        self.db
            .prepare_cached("INSERT INTO replay VALUES (?1)")?
            .execute([url])?;
        Ok(())
    }

    pub(crate) fn replay(&self, ordinal: usize) -> Result<Option<String>> {
        Ok(self
            .db
            .prepare_cached("SELECT url FROM replay WHERE rowid=?1")?
            .query_row([ordinal], |row| row.get(0))?)
    }

    pub(crate) fn save_updates(
        &self,
        updates: Option<&super::crawler::SnapshotPageUpdates>,
    ) -> Result<()> {
        self.db
            .prepare_cached("INSERT INTO updates VALUES (?1)")?
            .execute([updates.map(serde_json::to_string).transpose()?])?;
        Ok(())
    }

    pub(crate) fn updates(
        &self,
        ordinal: usize,
    ) -> Result<Option<super::crawler::SnapshotPageUpdates>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT data FROM updates WHERE rowid=?1")?;
        let mut rows = statement.query([ordinal])?;
        let row = rows.next()?.context("Missing journal page projection")?;
        Ok(row
            .get_ref(0)?
            .as_str_or_null()?
            .map(serde_json::from_str)
            .transpose()?)
    }
}

pub(crate) struct Section<'a>(pub &'a Inventory, pub &'a str);
impl Serialize for Section<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let Self(index, key) = self;
        match *key {
            "pageRecords" => {
                let mut seq = serializer.serialize_seq(Some(index.len()))?;
                index
                    .visit_records(|record| {
                        seq.serialize_element(&record)
                            .map_err(|e| anyhow::anyhow!(e.to_string()))
                    })
                    .map_err(S::Error::custom)?;
                seq.end()
            }
            "_frontier" => {
                let mut seq = serializer.serialize_seq(None)?;
                let mut stmt = index
                    .db
                    .prepare("SELECT url FROM pending ORDER BY rowid")
                    .map_err(S::Error::custom)?;
                let mut rows = stmt.query([]).map_err(S::Error::custom)?;
                while let Some(row) = rows.next().map_err(S::Error::custom)? {
                    seq.serialize_element(
                        row.get_ref(0)
                            .map_err(S::Error::custom)?
                            .as_str()
                            .map_err(S::Error::custom)?,
                    )?;
                }
                seq.end()
            }
            _ => {
                let mut map = serializer.serialize_map(None)?;
                index
                    .visit(key, |url, value| {
                        map.serialize_entry(url, &value)
                            .map_err(|e| anyhow::anyhow!(e.to_string()))
                    })
                    .map_err(S::Error::custom)?;
                map.end()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn late_sources_depth_and_records_survive_page_cache_eviction() -> Result<()> {
        let mut inventory = Inventory::new()?;
        inventory.db.execute_batch("PRAGMA cache_size=4")?;
        for i in 0..1024 {
            let url = format!("https://example.test/تهران/{i}");
            inventory.source(&url, "link")?;
            inventory.set(DEPTH, &url, &json!(i))?;
            inventory.append(&json!({"url":url,"depth":i,"blocked":i%3==0}))?;
            inventory.source(&url, "sitemap")?;
            inventory.source(&url, "link")?;
        }
        inventory.attach_sources()?;
        inventory.db.execute_batch("PRAGMA shrink_memory")?;
        assert_eq!(inventory.blocked, 342);
        let mut ordinal = 0;
        inventory.visit_records(|record| {
            let url = format!("https://example.test/تهران/{ordinal}");
            assert_eq!(record["url"], url);
            assert_eq!(record["discoverySources"], json!(["link", "sitemap"]));
            assert_eq!(inventory.depth(&url)?, ordinal);
            ordinal += 1;
            Ok(())
        })?;
        assert_eq!(ordinal, 1024);
        Ok(())
    }

    #[test]
    fn first_discovery_survives_other_links_and_snapshot_import() -> Result<()> {
        let seed = "https://example.org/from-sitemap";
        let old = "https://example.org/older";
        let replay = Inventory::new()?;
        replay.restore_discovery(
            &json!({FIRST:{seed:{"source":"sitemap","parent":null}}, DEPTH:{old:3,seed:0}}),
        )?;
        for url in [seed, old] {
            replay.source_from(url, "link", Some("https://example.org/"))?;
        }
        assert_eq!(replay.get(FIRST, seed)?["source"], "sitemap");
        assert!(replay.get(FIRST, old)?.is_null());
        let index = Inventory::new()?;
        index.source_from("child", "link", Some("a"))?;
        index.source_from("child", "link", Some("b"))?;
        index.source("seed", "sitemap")?;
        index.source_from("seed", "link", Some("a"))?;
        let restored = Inventory::import(&[], &json!({FIRST:Section(&index,FIRST)}))?;
        assert_eq!(restored.get(FIRST, "child")?["parent"], "a");
        assert_eq!(
            restored.get(FIRST, "seed")?,
            json!({"source":"sitemap","parent":null})
        );
        Ok(())
    }
}
