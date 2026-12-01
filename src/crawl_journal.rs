//! Transactional crawl state. A URL stays queued until its result and discoveries commit together.
use crate::{engine::AuditOptions, sitemap::SitemapResult, storage};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::Duration,
};

pub struct CrawlJournal {
    db: Connection,
    _lock: File,
    id: String,
}

impl CrawlJournal {
    pub fn create(output: Option<&Path>, options: &AuditOptions, config: &Value) -> Result<Self> {
        let id = storage::id();
        let directory = journal_directory(output)?;
        std::fs::create_dir_all(&directory)?;
        let path = directory.join(format!("{id}.sqlite"));
        open_private(&path, true)?;
        let journal = Self::open(&directory, &id)?;
        journal.db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE crawl_job (options TEXT NOT NULL, config TEXT NOT NULL);
             CREATE TABLE frontier (url TEXT NOT NULL UNIQUE, depth INTEGER NOT NULL);
             CREATE TABLE completed (url TEXT NOT NULL UNIQUE, record TEXT NOT NULL, page TEXT);",
        )?;
        journal.db.execute(
            "INSERT INTO crawl_job(options, config) VALUES (?1,?2)",
            params![
                serde_json::to_string(options)?,
                serde_json::to_string(config)?
            ],
        )?;
        Ok(journal)
    }

    pub fn resume(output: Option<&Path>, id: &str) -> Result<Self> {
        if !super::valid_id(id) {
            bail!("Malformed crawl id");
        }
        Self::open(&journal_directory(output)?, id)
    }

    fn open(directory: &Path, id: &str) -> Result<Self> {
        let path = directory.join(format!("{id}.sqlite"));
        if !path.is_file() {
            bail!("No resumable crawl found for {id}");
        }
        let lock = open_private(&directory.join(format!("{id}.lock")), false)?;
        lock.try_lock().with_context(|| {
            format!("Could not take the lock for crawl {id}; check whether it is already running")
        })?;
        let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(Duration::from_secs(2))?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS sitemap_discovery (
                id INTEGER PRIMARY KEY CHECK (id = 1), inventory BLOB NOT NULL
             );",
        )?;
        Ok(Self {
            db,
            _lock: lock,
            id: id.to_owned(),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn profile(&self) -> Result<(AuditOptions, Value)> {
        let (options, config): (String, String) =
            self.db
                .query_row("SELECT options, config FROM crawl_job", [], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
        Ok((
            serde_json::from_str(&options)?,
            serde_json::from_str(&config)?,
        ))
    }

    pub fn update_profile(&self, opts: &AuditOptions, config: &Value) -> Result<()> {
        self.db.execute(
            "UPDATE crawl_job SET options=?1,config=?2",
            params![serde_json::to_string(opts)?, serde_json::to_string(config)?],
        )?;
        Ok(())
    }

    pub(crate) fn sitemap_discovery(&self) -> Result<Option<(SitemapResult, Vec<String>)>> {
        let compressed: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT inventory FROM sitemap_discovery WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        compressed
            .map(|compressed| {
                let reader = flate2::read::GzDecoder::new(compressed.as_slice());
                let (mut inventory, sources, urls): (SitemapResult, Vec<String>, Vec<String>) =
                    serde_json::from_reader(reader)?;
                inventory.entry_sources = sources;
                Ok((inventory, urls))
            })
            .transpose()
    }

    pub(crate) fn save_sitemap_discovery(
        &self,
        inventory: &SitemapResult,
        prior_urls: &[String],
    ) -> Result<()> {
        let mut writer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        serde_json::to_writer(
            &mut writer,
            &(inventory, &inventory.entry_sources, prior_urls),
        )?;
        self.db.execute(
            "INSERT OR REPLACE INTO sitemap_discovery (id, inventory) VALUES (1, ?1)",
            [writer.finish()?],
        )?;
        Ok(())
    }

    pub(crate) fn checkpoint(&self) -> Result<Value> {
        let mut pages = Vec::new();
        let mut records = Vec::new();
        let mut done = self
            .db
            .prepare("SELECT record,page FROM completed ORDER BY rowid")?;
        for row in done.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })? {
            let (record, page) = row?;
            records.push(serde_json::from_str::<Value>(&record)?);
            if let Some(page) = page {
                pages.push(serde_json::from_str::<Value>(&page)?);
            }
        }
        let mut queue = Vec::new();
        let mut pending = self
            .db
            .prepare("SELECT url,depth FROM frontier ORDER BY rowid")?;
        for row in pending.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?)))? {
            let (url, depth) = row?;
            queue.push(json!({"url":url,"depth":depth}));
        }
        Ok(json!({"id":self.id,"pages":pages,"pageRecords":records,"frontier":queue}))
    }

    pub(crate) fn enqueue<'a>(&self, urls: impl Iterator<Item = (&'a str, usize)>) -> Result<()> {
        let transaction = self.db.unchecked_transaction()?;
        Self::insert_discoveries(&transaction, urls)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn finish_url<'a>(
        &self,
        url: &str,
        record: &Value,
        page: Option<&Value>,
        discovered: impl Iterator<Item = (&'a str, usize)>,
    ) -> Result<()> {
        let transaction = self.db.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO completed(url,record,page) VALUES (?1,?2,?3)",
            params![
                url,
                serde_json::to_string(record)?,
                page.map(serde_json::to_string).transpose()?
            ],
        )?;
        transaction.execute("DELETE FROM frontier WHERE url=?1", [url])?;
        Self::insert_discoveries(&transaction, discovered)?;
        transaction.commit()?;
        Ok(())
    }

    fn insert_discoveries<'a>(
        transaction: &Connection,
        urls: impl Iterator<Item = (&'a str, usize)>,
    ) -> Result<()> {
        let mut insert = transaction.prepare_cached(
            "INSERT OR IGNORE INTO frontier(url,depth)
             SELECT ?1,?2 WHERE NOT EXISTS (SELECT 1 FROM completed WHERE url=?1)",
        )?;
        for (url, depth) in urls {
            insert.execute(params![url, depth])?;
        }
        Ok(())
    }
}

fn journal_directory(output: Option<&Path>) -> Result<PathBuf> {
    Ok(match output {
        Some(path) => path.to_path_buf(),
        None => std::env::current_dir()?,
    }
    .join(".sonjoo/crawls"))
}

fn open_private(path: &Path, create_new: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if create_new {
        options.create_new(true);
    } else {
        options.create(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}
