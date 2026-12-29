//! Indexed chunks of the gzip stream.
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::io::{self, Read, Seek, Write};

const CHUNK_BYTES: usize = 1024 * 1024;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS native_audit_archives (
    audit_id TEXT PRIMARY KEY REFERENCES native_audits(audit_id) ON DELETE CASCADE,
    bytes INTEGER NOT NULL CHECK (bytes > 0)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS native_dashboard (
    audit_id TEXT PRIMARY KEY REFERENCES native_audit_archives(audit_id) ON DELETE CASCADE,
    version TEXT NOT NULL,
    priorities TEXT NOT NULL,
    inventory TEXT,
    detail BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS native_audit_chunks (
    audit_id TEXT NOT NULL REFERENCES native_audit_archives(audit_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    data BLOB NOT NULL CHECK (length(data) BETWEEN 1 AND 1048576),
    PRIMARY KEY (audit_id, ordinal)
) WITHOUT ROWID;";

// Saved audits are immutable. Rebuild from the canonical archive if this version
// has different rule metadata or the audit predates the dashboard projection.
pub(super) fn save_dashboard(
    db: &Connection,
    id: &str,
    summary: &serde_json::Value,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let mut file = tempfile::tempfile()?;
    crate::reports::write_gzip_json(&mut file, write)?;
    let length = file.stream_position()?;
    // The full archive is chunked and can exceed SQLite's single-value limit.
    let length = if length <= super::NATIVE_TEXT_LIMIT as u64 {
        length
    } else {
        0
    };
    file.rewind()?;
    let priorities = crate::reports::agent::priorities(summary);
    db.execute(
        "INSERT OR REPLACE INTO native_dashboard(audit_id,version,priorities,detail,inventory) VALUES(?1,?2,?3,zeroblob(?4),?5)",
        params![id, crate::explorer::INVENTORY_VERSION, serde_json::to_string(&priorities)?, length,super::graph::inventory_stats(db,id)?],
    )?;
    if length == 0 {
        return Ok(());
    }
    let mut blob = db.blob_open(
        rusqlite::MAIN_DB,
        "native_dashboard",
        "detail",
        db.last_insert_rowid(),
        false,
    )?;
    ensure!(
        io::copy(&mut file, &mut blob)? == length,
        "Truncated dashboard projection"
    );
    blob.close()?;
    Ok(())
}

pub(super) fn write_dashboard(db: &Connection, id: &str, out: &mut dyn Write) -> Result<bool> {
    let row = db
        .query_row(
            "SELECT rowid FROM native_dashboard WHERE audit_id=?1 AND version=?2 AND length(detail)>0",
            params![id, crate::explorer::INVENTORY_VERSION],
            |row| row.get::<_, i64>(0),
        )
        .optional()?;
    let Some(row) = row else {
        return Ok(false);
    };
    let blob = db.blob_open(rusqlite::MAIN_DB, "native_dashboard", "detail", row, true)?;
    io::copy(&mut flate2::read::GzDecoder::new(blob), out)?;
    Ok(true)
}

pub(super) fn priorities(db: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    db.query_row(
        "SELECT priorities FROM native_dashboard WHERE audit_id=?1 AND version=?2",
        params![id, crate::explorer::INVENTORY_VERSION],
        |row| row.get(0),
    )
    .optional()
}

/// The caller inserts the report metadata and findings in the same transaction.
pub(super) fn write(db: &Connection, id: &str, mut source: impl Read, bytes: u64) -> Result<()> {
    db.execute(
        "INSERT INTO native_audit_archives(audit_id,bytes) VALUES (?1,?2)",
        params![id, bytes],
    )?;
    let mut statement = db.prepare_cached(
        "INSERT INTO native_audit_chunks(audit_id,ordinal,data) VALUES (?1,?2,?3)",
    )?;
    let mut buffer = vec![0; CHUNK_BYTES.min(usize::try_from(bytes).unwrap_or(usize::MAX))];
    let mut remaining = bytes;
    for ordinal in 0..bytes.div_ceil(CHUNK_BYTES as u64) {
        let size = remaining.min(CHUNK_BYTES as u64) as usize;
        source.read_exact(&mut buffer[..size])?;
        statement.execute(params![id, ordinal, &buffer[..size]])?;
        remaining -= size as u64;
    }
    ensure!(
        source.read(&mut [0])? == 0,
        "Audit archive length changed while saving"
    );
    Ok(())
}

impl<'a> Reader<'a> {
    pub(super) fn open(db: &'a Connection, id: &'a str) -> rusqlite::Result<Option<Self>> {
        let bytes = db
            .query_row(
                "SELECT bytes FROM native_audit_archives WHERE audit_id=?1",
                [id],
                |row| row.get::<_, u64>(0),
            )
            .optional()?;
        Ok(bytes.map(|bytes| Self {
            db,
            id,
            remaining: bytes,
            ordinal: 0,
            buffer: Vec::new(),
            position: 0,
        }))
    }
}

pub(super) struct Reader<'a> {
    db: &'a Connection,
    id: &'a str,
    remaining: u64,
    ordinal: u64,
    buffer: Vec<u8>,
    position: usize,
}

impl Read for Reader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.position == self.buffer.len() {
            if self.remaining == 0 {
                return Ok(0);
            }
            let size = self.remaining.min(CHUNK_BYTES as u64) as usize;
            let mut statement = self
                .db
                .prepare_cached(
                    "SELECT data FROM native_audit_chunks WHERE audit_id=?1 AND ordinal=?2",
                )
                .map_err(io::Error::other)?;
            let mut rows = statement
                .query(params![self.id, self.ordinal])
                .map_err(io::Error::other)?;
            let row = rows.next().map_err(io::Error::other)?.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Saved audit archive chunk is missing",
                )
            })?;
            let bytes = row
                .get_ref(0)
                .map_err(io::Error::other)?
                .as_blob()
                .map_err(io::Error::other)?;
            if bytes.len() != size {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Saved audit archive chunk length is invalid",
                ));
            }
            self.buffer.clear();
            self.buffer.extend_from_slice(bytes);
            self.position = 0;
            self.ordinal += 1;
            self.remaining -= size as u64;
        }
        let size = out.len().min(self.buffer.len() - self.position);
        out[..size].copy_from_slice(&self.buffer[self.position..self.position + size]);
        self.position += size;
        Ok(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(super::super::AUDIT_SCHEMA).unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db.execute(
            "INSERT INTO native_audits(audit_id,domain,source,result)
             VALUES ('saved','example.test','cli','{}')",
            [],
        )
        .unwrap();
        db
    }

    #[test]
    fn ordered_chunks_round_trip_and_missing_chunk_is_an_error() {
        let db = database();
        let mut original = vec![b'a'; CHUNK_BYTES];
        original.extend_from_slice(b"last chunk");
        let tx = db.unchecked_transaction().unwrap();
        write(&tx, "saved", original.as_slice(), original.len() as u64).unwrap();
        tx.commit().unwrap();

        let mut reader = Reader::open(&db, "saved").unwrap().unwrap();
        let mut restored = Vec::new();
        reader.read_to_end(&mut restored).unwrap();
        assert_eq!(restored, original);

        db.execute("DELETE FROM native_audit_chunks WHERE ordinal=1", [])
            .unwrap();
        let mut reader = Reader::open(&db, "saved").unwrap().unwrap();
        assert_eq!(
            reader.read_to_end(&mut Vec::new()).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn a_failed_chunk_insert_rolls_back_the_previous_chunk_and_manifest() {
        let db = database();
        db.execute_batch(
            "CREATE TRIGGER reject_second_chunk BEFORE INSERT ON native_audit_chunks
             WHEN NEW.ordinal=1 BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;",
        )
        .unwrap();
        let tx = db.unchecked_transaction().unwrap();
        let bytes = CHUNK_BYTES as u64 + 1;
        let error = write(&tx, "saved", io::repeat(0).take(bytes), bytes).unwrap_err();
        assert!(error.to_string().contains("fixture write failure"));
        drop(tx);
        assert!(Reader::open(&db, "saved").unwrap().is_none());
        assert_eq!(
            db.query_row("SELECT count(*) FROM native_audit_chunks", [], |row| row
                .get::<_, u64>(0))
                .unwrap(),
            0
        );
    }
}
