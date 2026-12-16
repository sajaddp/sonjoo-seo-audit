//! Private, per-run evidence. Only a successful audit transaction publishes it.
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Mutex;

pub(crate) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS capture_sets(
 audit TEXT PRIMARY KEY REFERENCES audits(audit_id) ON DELETE CASCADE,
 budget INTEGER,used INTEGER,omitted INTEGER);
CREATE TABLE IF NOT EXISTS capture_bytes(
 audit TEXT REFERENCES capture_sets(audit) ON DELETE CASCADE,
 hash TEXT,body BLOB,PRIMARY KEY(audit,hash)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS capture_entries(
 audit TEXT REFERENCES capture_sets(audit) ON DELETE CASCADE,
 seq INTEGER,url TEXT,kind TEXT,state TEXT,hash TEXT,observed TEXT,meta TEXT,PRIMARY KEY(audit,seq)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS capture_urls ON capture_entries(audit,url,kind);";

pub(crate) struct Capture(Mutex<Pending>);
struct Pending {
    db: Connection,
    budget: usize,
    used: usize,
    entries: usize,
    omitted: usize,
}
const MAX_ITEM: usize = 2 * 1024 * 1024;

impl Capture {
    pub(crate) fn new(mib: u64) -> Result<Self> {
        ensure!(
            (1..=256).contains(&mib),
            "Capture budget must be 1–256 MiB."
        );
        let db = crate::resource::scratch()?;
        db.execute_batch(
            "CREATE TABLE bodies(hash TEXT PRIMARY KEY,body BLOB) WITHOUT ROWID;
            CREATE TABLE entries(url TEXT,kind TEXT,state TEXT,hash TEXT,observed TEXT,meta TEXT);",
        )?;
        Ok(Self(Mutex::new(Pending {
            db,
            budget: mib as usize * 1024 * 1024,
            used: 0,
            entries: 0,
            omitted: 0,
        })))
    }
    pub(crate) fn record(&self, url: &str, kind: &str, bytes: Option<&[u8]>, meta: Value) {
        let mut data = self.0.lock().unwrap();
        if data.insert(url, kind, bytes, &meta.to_string()).is_err() {
            data.omitted += 1;
        }
    }
    pub(crate) fn persist(&self, db: &Connection, id: &str) -> Result<()> {
        let d = self.0.lock().unwrap();
        db.execute(
            "INSERT INTO capture_sets VALUES(?,?,?,?)",
            params![id, d.budget, d.used, d.omitted],
        )?;
        let mut blobs = d.db.prepare("SELECT hash,body FROM bodies")?;
        let mut rows = blobs.query([])?;
        while let Some(row) = rows.next()? {
            db.execute(
                "INSERT INTO capture_bytes VALUES(?,?,?)",
                params![id, row.get_ref(0)?, row.get_ref(1)?],
            )?;
        }
        let mut entries = d.db.prepare("SELECT rowid,* FROM entries")?;
        let mut rows = entries.query([])?;
        while let Some(row) = rows.next()? {
            db.execute(
                "INSERT INTO capture_entries VALUES(?,?,?,?,?,?,?,?)",
                params![
                    id,
                    row.get_ref(0)?,
                    row.get_ref(1)?,
                    row.get_ref(2)?,
                    row.get_ref(3)?,
                    row.get_ref(4)?,
                    row.get_ref(5)?,
                    row.get_ref(6)?
                ],
            )?;
        }
        Ok(())
    }
}
impl Pending {
    fn insert(&mut self, url: &str, kind: &str, body: Option<&[u8]>, meta: &str) -> Result<()> {
        let cost = url.len() + kind.len() + meta.len() + 128;
        if self.entries >= 10000 || self.used + cost > self.budget {
            self.omitted += 1;
            return Ok(());
        }
        let mut hash = None;
        let state = match body {
            None => "unavailable",
            Some(bytes) if bytes.len() > MAX_ITEM => "item-limit",
            Some(bytes) => {
                let key = hex::encode(Sha256::digest(bytes));
                let exists = self
                    .db
                    .prepare_cached("SELECT 1 FROM bodies WHERE hash=?")?
                    .exists([&key])?;
                if !exists && self.used + cost + bytes.len() > self.budget {
                    "budget-limit"
                } else {
                    if !exists {
                        self.db
                            .execute("INSERT INTO bodies VALUES(?,?)", params![key, bytes])?;
                        self.used += bytes.len();
                    }
                    hash = Some(key);
                    "saved"
                }
            }
        };
        self.db.execute(
            "INSERT INTO entries VALUES(?,?,?,?,?,?)",
            params![
                url,
                kind,
                state,
                hash,
                jiff::Timestamp::now().to_string(),
                meta
            ],
        )?;
        self.used += cost;
        self.entries += 1;
        Ok(())
    }
}

pub(crate) fn list(db: &Connection, id: &str, url: &str) -> Result<Value> {
    use rusqlite::OptionalExtension;
    let Some(mut status)=db.query_row("SELECT budget,used,omitted FROM capture_sets WHERE audit=?",[id],|r|Ok(json!({
        "budget":r.get::<_,usize>(0)?,"used":r.get::<_,usize>(1)?,"omitted":r.get::<_,usize>(2)?
    }))).optional()? else{return Ok(Value::Null)};
    let mut query=db.prepare("SELECT seq,kind,state,observed FROM capture_entries WHERE audit=? AND url=? ORDER BY seq DESC LIMIT 50")?;
    let items=query.query_map([id,url],|r|Ok(json!({"id":r.get::<_,usize>(0)?,"kind":r.get::<_,String>(1)?,"state":r.get::<_,String>(2)?,"observed":r.get::<_,String>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    status["items"] = json!(items);
    Ok(status)
}

pub(crate) fn read(db: &Connection, id: &str, item: u64) -> Result<(String, Vec<u8>)> {
    let (kind,hash,bytes):(String,String,Vec<u8>)=db.query_row("SELECT kind,hash,body FROM capture_entries JOIN capture_bytes USING(audit,hash) WHERE audit=? AND seq=?",params![id,item],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    ensure!(
        hash == hex::encode(Sha256::digest(&bytes)),
        "Evidence integrity check failed"
    );
    Ok((kind, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_evidence_deduplicates_verifies_and_expires_with_audit() -> Result<()> {
        let db = crate::resource::temporary_database()?;
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE audits(audit_id TEXT PRIMARY KEY);INSERT INTO audits VALUES('a');")?;
        db.execute_batch(SCHEMA)?;
        let capture = Capture::new(1)?;
        let url = "https://example.test/";
        let data = vec![42u8; 700_000];
        for source in ["http-html", "desktop-dom"] {
            capture.record(url, source, Some(&data), Value::Null);
        }
        capture.record(url, "mobile-dom", Some(&vec![1; 700_000]), Value::Null);
        capture.record(
            url,
            "desktop-png",
            Some(&vec![1; MAX_ITEM + 1]),
            Value::Null,
        );
        capture.record(url, "mobile-png", None, Value::Null);
        capture.persist(&db, "a")?;
        let items = list(&db, "a", url)?;
        for (i, state) in [
            "unavailable",
            "item-limit",
            "budget-limit",
            "saved",
            "saved",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(items["items"][i]["state"], *state);
        }
        assert_eq!(read(&db, "a", 2)?.1, data);
        db.execute("UPDATE capture_bytes SET body=x'00'", [])?;
        assert!(read(&db, "a", 2).is_err());
        db.execute("DELETE FROM audits", [])?;
        for name in ["capture_bytes", "capture_entries", "capture_sets"] {
            assert!(!db.prepare(&format!("SELECT 1 FROM {name}"))?.exists([])?);
        }
        Ok(())
    }
}
