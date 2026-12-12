//! Indexed chunks of the gzip stream, with a reader for previously saved BLOBs.
use anyhow::{ensure, Result};
use rusqlite::{blob::Blob, params, Connection, OptionalExtension, MAIN_DB};
use std::io::{self, Read};

const CHUNK_BYTES: usize = 1024 * 1024;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS native_audit_archives (
    audit_id TEXT PRIMARY KEY REFERENCES native_audits(audit_id) ON DELETE CASCADE,
    bytes INTEGER NOT NULL CHECK (bytes > 0)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS native_audit_chunks (
    audit_id TEXT NOT NULL REFERENCES native_audit_archives(audit_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    data BLOB NOT NULL CHECK (length(data) BETWEEN 1 AND 1048576),
    PRIMARY KEY (audit_id, ordinal)
) WITHOUT ROWID;";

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
    for ordinal in 0_u64.. {
        let size = remaining.min(CHUNK_BYTES as u64) as usize;
        if size == 0 {
            break;
        }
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

pub(super) enum Reader<'a> {
    Chunks(Chunks<'a>),
    Legacy(Blob<'a>),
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
        if let Some(bytes) = bytes {
            return Ok(Some(Self::Chunks(Chunks {
                db,
                id,
                remaining: bytes,
                ordinal: 0,
                buffer: Vec::new(),
                position: 0,
            })));
        }
        let rowid = db
            .query_row(
                "SELECT rowid FROM native_audit_payloads WHERE audit_id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        rowid
            .map(|rowid| {
                db.blob_open(MAIN_DB, "native_audit_payloads", "result", rowid, true)
                    .map(Self::Legacy)
            })
            .transpose()
    }
}

impl Read for Reader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Chunks(chunks) => chunks.read(out),
            Self::Legacy(blob) => blob.read(out),
        }
    }
}

pub(super) struct Chunks<'a> {
    db: &'a Connection,
    id: &'a str,
    remaining: u64,
    ordinal: u64,
    buffer: Vec<u8>,
    position: usize,
}

impl Read for Chunks<'_> {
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

    #[test]
    fn earlier_single_blob_payloads_still_use_the_streaming_reader() {
        let db = database();
        db.execute(
            "INSERT INTO native_audit_payloads(audit_id,result) VALUES ('saved',?1)",
            [b"previous encoding".as_slice()],
        )
        .unwrap();
        let mut reader = Reader::open(&db, "saved").unwrap().unwrap();
        let mut restored = Vec::new();
        reader.read_to_end(&mut restored).unwrap();
        assert_eq!(restored, b"previous encoding");
    }
}
