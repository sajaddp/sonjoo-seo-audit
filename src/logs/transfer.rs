//! Data-only interchange. No archive paths, SQL, SQLite pages or credentials.
use super::*;
use rusqlite::{params_from_iter, types::Value as Cell};
use std::io::{BufWriter, Write};

const TABLES: &[&str] = &[
    "project",
    "preferences",
    "sources",
    "mappings",
    "policies",
    "events",
    "proxy_clients",
    "rotations",
    "datasets",
    "evidence",
];
const MAX_BYTES: u64 = 16 * 1024 * MIB;
const MAX_ROW: u64 = 4 * MIB;

fn check(stop: &AtomicBool) -> Result<()> {
    ensure!(!stop.load(Ordering::Relaxed), "Transfer cancelled");
    Ok(())
}

// Column order is independent of when the local tables were created.
fn columns(db: &Connection, table: &str) -> Result<Vec<(String, String)>> {
    Ok(db
        .prepare("SELECT name,type FROM pragma_table_info(?) ORDER BY name")?
        .query_map([table], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn read_line(input: &mut impl BufRead, limit: u64) -> Result<String> {
    let mut line = String::new();
    input.take(limit).read_line(&mut line)?;
    ensure!(line.ends_with('\n'), "Truncated or oversized backup record");
    Ok(line)
}

fn header(path: &Path) -> Result<(BufReader<File>, Value, String)> {
    let file = regular_file(path)?;
    let size = file.metadata()?.len();
    ensure!(size <= MAX_BYTES, "Backup exceeds 16 GiB");
    let mut reader = BufReader::new(file);
    let digest = read_line(&mut reader, 65)?;
    let checksum = digest.trim_end();
    ensure!(
        checksum.len() == 64 && checksum.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid backup checksum"
    );
    let line = read_line(&mut reader, 128)?;
    let name = line
        .strip_prefix("SONJOO-LOG 1 ")
        .context("Unsupported log backup format or version")?
        .trim_end();
    ensure!(valid_name(name), "Invalid backup project");
    Ok((
        reader,
        json!({"project":name,"version":1,"size":size,"checksum":checksum}),
        line,
    ))
}

impl Project {
    pub(super) fn preview_backup(&self, path: &Path) -> Result<Value> {
        let (_, mut preview, _) = header(path)?;
        preview["conflict"] = json!(self.path.try_exists()?);
        Ok(preview)
    }

    pub(super) fn backup(&self, path: &Path, opt: &Options, stop: &AtomicBool) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown project");
        ensure!(!path.try_exists()?, "Backup already exists");
        let mut db = Connection::open(&self.path)?;
        schema(&db)?;
        let tx = db.transaction()?;
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        let mut hash = Sha256::new();
        let mut size = 65;
        {
            let mut out = BufWriter::new(temp.as_file_mut());
            writeln!(out, "{:064}", 0)?;
            let mut write = |line: &str| -> Result<()> {
                check(stop)?;
                size += line.len() as u64 + 1;
                ensure!(
                    size <= MAX_BYTES.min(opt.storage_mib * MIB) && (line.len() as u64) < MAX_ROW,
                    "Backup size limit reached"
                );
                writeln!(out, "{line}")?;
                hash.update(line);
                hash.update(b"\n");
                Ok(())
            };
            write(&format!("SONJOO-LOG 1 {}", self.name))?;
            for table in TABLES {
                write(table)?;
                let fields = columns(&tx, table)?
                    .into_iter()
                    .map(|(key, kind)| {
                        if kind == "BLOB" {
                            format!("CASE WHEN {key} IS NOT NULL THEN hex({key}) END")
                        } else {
                            key
                        }
                    })
                    .collect::<Vec<_>>();
                if !fields.is_empty() {
                    let mut stmt = tx.prepare(&format!(
                        "SELECT json_array({}) FROM {table}",
                        fields.join(",")
                    ))?;
                    let mut rows = stmt.query([])?;
                    while let Some(row) = rows.next()? {
                        write(row.get_ref(0)?.as_str()?)?;
                    }
                }
                write("")?;
            }
            out.flush()?;
        }
        temp.rewind()?;
        temp.write_all(hex::encode(hash.finalize()).as_bytes())?;
        temp.as_file().sync_all()?;
        check(stop)?;
        temp.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(json!({"state":"backedUp","size":size}))
    }

    pub(super) fn restore(
        &self,
        path: &Path,
        checksum: String,
        opt: &Options,
        stop: &AtomicBool,
    ) -> Result<Value> {
        ensure!(!self.path.try_exists()?, "Choose a new project name");
        let (mut input, info, line) = header(path)?;
        ensure!(
            info["checksum"] == checksum,
            "Backup changed. Preview it again."
        );
        ensure!(
            info["size"].as_u64().unwrap() <= opt.input_mib * MIB,
            "Backup exceeds input budget"
        );
        let mut remaining = info["size"]
            .as_u64()
            .unwrap()
            .checked_sub(65 + line.len() as u64)
            .context("Backup size changed")?;
        let mut hash = Sha256::new().chain_update(line);
        let temp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        let stage = Project {
            name: self.name.clone(),
            path: temp.path().into(),
            _lock: self._lock.try_clone()?,
        };
        let mut db = stage.open(opt)?;
        let tx = db.transaction()?;
        tx.execute_batch(coverage::SCHEMA)?;
        tx.execute("DELETE FROM project", [])?;
        let mut read = || -> Result<String> {
            check(stop)?;
            let mut line = read_line(&mut input, MAX_ROW)?;
            remaining = remaining
                .checked_sub(line.len() as u64)
                .context("Backup size changed")?;
            hash.update(&line);
            line.pop();
            Ok(line)
        };
        for table in TABLES {
            ensure!(read()? == *table, "Missing or unexpected backup table");
            let fields = columns(&tx, table)?;
            let names = fields
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let mut insert = tx.prepare(&format!(
                "INSERT INTO {table}({names}) VALUES({})",
                vec!["?"; fields.len()].join(",")
            ))?;
            loop {
                let line = read()?;
                if line.is_empty() {
                    break;
                }
                let mut row: Vec<Value> = serde_json::from_str(&line)?;
                // Version 1 archives can predate Referer collection.
                if *table == "events" && row.len() + 1 == fields.len() {
                    row.insert(
                        fields.partition_point(|(name, _)| name.as_str() < "referer"),
                        Value::Null,
                    );
                }
                ensure!(row.len() == fields.len(), "Incompatible backup row");
                let cells = row
                    .into_iter()
                    .zip(&fields)
                    .map(|(v, (_, kind))| -> Result<Cell> {
                        Ok(match (kind.as_str(), v) {
                            (_, Value::Null) => Cell::Null,
                            ("INTEGER", Value::Number(n)) => {
                                Cell::Integer(n.as_i64().context("Invalid integer")?)
                            }
                            ("TEXT", Value::String(s)) => Cell::Text(s),
                            ("BLOB", Value::String(s)) => Cell::Blob(hex::decode(s)?),
                            _ => bail!("Invalid backup field"),
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                insert.execute(params_from_iter(cells))?;
            }
        }
        ensure!(
            remaining == 0
                && input.fill_buf()?.is_empty()
                && hex::encode(hash.finalize()) == checksum,
            "Damaged backup or unexpected data"
        );
        ensure!(
            tx.query_row(
                "SELECT count(*)=1 AND id=1 AND length(salt)=32 FROM project",
                [],
                |row| row.get::<_, bool>(0)
            )?,
            "Invalid project metadata"
        );
        ensure!(
            tx.query_row("PRAGMA integrity_check(1)", [], |r| r.get::<_, String>(0))? == "ok",
            "Invalid restored database"
        );
        ensure!(tx.query_row("SELECT NOT EXISTS(
            SELECT 1 FROM events e LEFT JOIN sources s ON e.source=s.id
            WHERE s.id IS NULL OR e.line<1 OR e.at_us NOT BETWEEN ? AND ?
                OR e.status NOT BETWEEN 100 AND 599 OR e.bytes<0 OR e.duration_us<0)
            AND NOT EXISTS(SELECT 1 FROM sources s WHERE start_us NOT BETWEEN ?1 AND ?2 OR end_us NOT BETWEEN ?1 AND ?2 OR start_us>end_us OR events!=(SELECT count(*) FROM events e WHERE e.source=s.id))",
            params![jiff::Timestamp::MIN.as_microsecond(), jiff::Timestamp::MAX.as_microsecond()], |r|r.get::<_,bool>(0))?, "Invalid event data");
        ensure!(tx.query_row("SELECT count(*)<=32 AND coalesce(max(length(CAST(metadata AS BLOB))),0)<=8192 FROM datasets",[],|row|row.get::<_,bool>(0))?,"Invalid inventory count or metadata size");
        display::Preferences::load(&tx)?.validate()?;
        stage.report(&tx)?;
        tx.commit()?;
        drop(db);
        check(stop)?;
        temp.persist_noclobber(&self.path).map_err(|e| e.error)?;
        Ok(json!({"state":"restored"}))
    }
}
