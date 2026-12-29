//! The crawl index is staged in output order. No cursor borrows a page DOM.
use crate::reports::url_detail::{Inventory, Request, Section};
use anyhow::{Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{
    Serialize, Serializer,
    ser::{Error as _, SerializeMap, SerializeSeq},
};
use serde_json::{Value, json};
use std::sync::Mutex;

pub(crate) struct Staged {
    db: Mutex<Connection>,
    pub(crate) header: Value,
}
pub(super) fn open() -> Result<Connection> {
    let db = crate::resource::temporary_database()?;
    db.execute_batch(
        "CREATE TABLE parents(target TEXT,source TEXT,PRIMARY KEY(target,source)) WITHOUT ROWID;
        CREATE TABLE edges(source TEXT,target TEXT,data TEXT);
        CREATE TABLE placements(signature TEXT PRIMARY KEY,n INTEGER) WITHOUT ROWID;
        CREATE TABLE outbound(internal INTEGER,url TEXT,PRIMARY KEY(internal,url)) WITHOUT ROWID;
        CREATE INDEX outlinks ON edges(source);
        CREATE INDEX inlinks ON edges(target);
        CREATE TABLE items(section TEXT,url TEXT,data TEXT,PRIMARY KEY(section,url)) WITHOUT ROWID;
        CREATE TABLE details(url TEXT UNIQUE,data TEXT);
        CREATE VIEW native_crawl_edges AS SELECT '' AS audit_id,rowid AS ordinal,source,target,data FROM edges;
        CREATE VIEW native_crawl_rows AS SELECT '' AS audit_id,url,data FROM items WHERE section='row';
        BEGIN;",
    )?;
    Ok(db)
}
pub(super) fn set(db: &Connection, section: &str, url: &str, row: &Value) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO items VALUES(?1,?2,?3)")?
        .execute(params![section, url, serde_json::to_string(row)?])?;
    Ok(())
}
pub(super) fn get(db: &Connection, section: &str, url: &str) -> Result<Option<Value>> {
    let raw = db
        .prepare_cached("SELECT data FROM items WHERE section=?1 AND url=?2")?
        .query_row([section, url], |r| r.get::<_, String>(0))
        .optional()?;
    raw.map(|s| Ok(serde_json::from_str(&s)?)).transpose()
}
pub(super) fn detail(db: &Connection, url: &str, row: &Value) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO details VALUES(?1,?2) ON CONFLICT(url) DO UPDATE SET data=excluded.data",
    )?
    .execute(params![url, serde_json::to_string(row)?])?;
    Ok(())
}
pub(super) fn for_items(
    db: &Connection,
    section: &str,
    mut f: impl FnMut(&str, Value) -> Result<()>,
) -> Result<()> {
    let mut query = db.prepare("SELECT url,data FROM items WHERE section=?1 ORDER BY url")?;
    let mut rows = query.query([section])?;
    while let Some(row) = rows.next()? {
        f(
            row.get_ref(0)?.as_str()?,
            serde_json::from_str(row.get_ref(1)?.as_str()?)?,
        )?;
    }
    Ok(())
}
pub(super) fn candidate(db: &Connection, url: &str, source: &str) -> Result<()> {
    let mut values = get(db, "candidate", url)?.unwrap_or_else(|| json!([]));
    if !super::rows(&values).iter().any(|v| v == source) {
        let list = values
            .as_array_mut()
            .ok_or_else(|| anyhow!("Invalid discovery sources"))?;
        list.push(json!(source));
        list.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        set(db, "candidate", url, &values)?;
    }
    Ok(())
}

impl Staged {
    pub(crate) fn attach_scores(&self, scores: &crate::site::LinkScores) -> Result<()> {
        let mut db = self.lock()?;
        let transaction = db.transaction()?;
        {
            let mut update=transaction.prepare("UPDATE items SET data=json_set(data,'$.linkScore',?2) WHERE section='row' AND url=?1")?;
            scores.visit(|url, score| {
                update.execute(params![url, score])?;
                Ok(())
            })?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub(super) fn finish(db: Connection, mut header: Value) -> Result<Self> {
        if db.prepare("SELECT 1 FROM details LIMIT 1")?.exists([])? {
            header["details"] = Value::Null;
        }
        db.execute_batch("COMMIT")?;
        Ok(Self {
            db: Mutex::new(db),
            header,
        })
    }
    pub(super) fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.db
            .lock()
            .map_err(|_| anyhow!("Crawl index lock failed"))
    }
    pub(crate) fn page_count(&self) -> Result<usize> {
        Ok(self
            .lock()?
            .query_row("SELECT count(*) FROM items WHERE section='row'", [], |r| {
                r.get(0)
            })?)
    }
    pub(crate) fn visit(
        &self,
        section: &str,
        mut f: impl FnMut(&str, &str) -> Result<()>,
    ) -> Result<()> {
        let db = self.lock()?;
        let sql = match section {
            "rows" => "SELECT url,data FROM items WHERE section='row' ORDER BY url",
            "links" => "SELECT source,data FROM edges ORDER BY rowid",
            "details" => "SELECT url,data FROM details ORDER BY rowid",
            _ => anyhow::bail!("Unknown crawl index section"),
        };
        let mut stmt = db.prepare(sql)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            f(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?)?;
        }
        Ok(())
    }
    pub(crate) fn url_detail(&self, request: Request<'_>) -> Result<Inventory> {
        let db = self.lock()?;
        let mut result = Inventory {
            available: true,
            graph: true,
            graph_measured: self.header["coverage"]["measured"]
                .as_u64()
                .unwrap_or_default()
                > 0,
            ..Default::default()
        };
        let Some(row) = get(&db, "row", request.url)? else {
            return Ok(result);
        };
        result.record_url(&row, request);
        if request.section == Section::Overview
            && let Some(detail) = db
                .query_row(
                    "SELECT data FROM details WHERE url=?1",
                    [request.url],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
        {
            result.evidence = serde_json::from_str(&detail)?;
        }
        read_links(&db, "", request, &mut result)?;
        Ok(result)
    }
}

pub(crate) fn read_links(
    db: &Connection,
    id: &str,
    request: Request<'_>,
    result: &mut Inventory,
) -> Result<()> {
    for (section, key, links) in [
        (Section::Inlinks, "target", &mut result.inlinks),
        (Section::Outlinks, "source", &mut result.outlinks),
    ] {
        if !request.wants(section) {
            continue;
        }
        links.total = db.query_row(
            &format!("SELECT count(*) FROM native_crawl_edges WHERE audit_id=?2 AND {key}=?1 AND json_extract(data,'$.external') IS NOT 1"),
            [request.url, id],
            |r| r.get(0),
        )?;
        let mut query=db.prepare(&format!("SELECT source,target,data FROM native_crawl_edges WHERE audit_id=?2 AND {key}=?1 AND json_extract(data,'$.external') IS NOT 1 ORDER BY ordinal LIMIT ?3 OFFSET ?4"))?;
        let mut edges = query.query(params![request.url, id, request.limit, request.offset])?;
        while let Some(edge) = edges.next()? {
            for column in [0, 1] {
                let url = edge.get_ref(column)?.as_str()?;
                if db
                    .prepare_cached("SELECT 1 FROM native_crawl_rows WHERE audit_id=?2 AND url=?1")?
                    .exists([url, id])?
                {
                    result.known.insert(url.to_owned());
                }
            }
            links
                .items
                .push(serde_json::from_str(edge.get_ref(2)?.as_str()?)?);
        }
    }
    Ok(())
}

struct Part<'a>(&'a Staged, &'a str);
impl Serialize for Part<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.1 == "details" {
            let mut map = serializer.serialize_map(None)?;
            self.0
                .visit(self.1, |url, raw| {
                    let value = crate::engine::parse_preserved_row::<Value>(raw.as_bytes())?;
                    map.serialize_entry(url, &value)
                        .map_err(|e| anyhow!(e.to_string()))
                })
                .map_err(S::Error::custom)?;
            map.end()
        } else {
            let mut seq = serializer.serialize_seq(None)?;
            self.0
                .visit(self.1, |_, raw| {
                    let value = crate::engine::parse_preserved_row::<Value>(raw.as_bytes())?;
                    seq.serialize_element(&value)
                        .map_err(|e| anyhow!(e.to_string()))
                })
                .map_err(S::Error::custom)?;
            seq.end()
        }
    }
}
impl Serialize for Staged {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let fields = self
            .header
            .as_object()
            .ok_or_else(|| S::Error::custom("Invalid crawl index"))?;
        let mut map = serializer.serialize_map(Some(fields.len()))?;
        for (key, value) in fields {
            if matches!(key.as_str(), "rows" | "links" | "details") {
                map.serialize_entry(key, &Part(self, key))?;
            } else {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}
