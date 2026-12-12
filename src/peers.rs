//! Shared, ordinal-preserving inventory used by page rules. Lookup policies
//! intentionally differ (literal, normalized, resource and document identity).
use crate::context::Context;
use anyhow::{anyhow, Context as _, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::sync::Mutex;

pub(crate) struct Peers {
    db: Mutex<Connection>,
    len: usize,
    error: Mutex<Option<anyhow::Error>>,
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

impl Peers {
    pub(crate) fn new() -> Result<Self> {
        let db = Connection::open("")?;
        db.execute_batch("PRAGMA cache_size=-2048; PRAGMA temp_store=FILE; PRAGMA mmap_size=0;
          CREATE TABLE peer(id INTEGER PRIMARY KEY, url TEXT, normalized TEXT, resource TEXT, document TEXT, data BLOB NOT NULL);
          CREATE INDEX exact ON peer(url);
          CREATE INDEX normalized ON peer(normalized);
          CREATE INDEX resource ON peer(resource);
          CREATE INDEX document ON peer(document);
          CREATE TABLE policies(id INTEGER PRIMARY KEY, policy TEXT UNIQUE);
          CREATE TABLE comparisons(policy INTEGER, data TEXT, url TEXT);
          CREATE INDEX by_value ON comparisons(policy,data,url);")?;
        Ok(Self {
            db: Mutex::new(db),
            len: 0,
            error: Mutex::default(),
        })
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
    ) -> Result<Vec<String>> {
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
                    lock()?
                        .prepare_cached("INSERT INTO comparisons VALUES(?1,?2,?3)")?
                        .execute(params![id, data, url])?;
                }
            }
            id
        };
        let db = lock()?;
        let mut stmt = db.prepare_cached(
            "SELECT url FROM comparisons WHERE policy=?1 AND data=?2 ORDER BY url",
        )?;
        let rows = stmt.query_map(params![id, value], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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

impl Context {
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
