//! Transactional crawl state. A URL stays queued until its result and discoveries commit together.
use crate::{
    engine::AuditOptions,
    resource::{MemoryBudget, OwnedDocument},
    sitemap::SitemapResult,
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params, types::Value as SqlValue};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

// A replacement receives a new rowid, matching push_front (newest retry first).
pub(crate) const RETRY_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS crawl_retries (
        url TEXT NOT NULL UNIQUE, attempts INTEGER NOT NULL CHECK(attempts > 0),
        until_ms INTEGER NOT NULL, backoffs INTEGER NOT NULL, delay_ms INTEGER NOT NULL,
        retry_after INTEGER
    );
    CREATE TABLE IF NOT EXISTS crawl_host_pacing (
        host TEXT PRIMARY KEY, backoffs INTEGER NOT NULL, delay_ms INTEGER NOT NULL,
        retry_after INTEGER
    ) WITHOUT ROWID;";

const STAGE_SUFFIX: &str = ".tmp";
const STAGE_RANDOM_LEN: usize = 6;

// Only newly written pages use this encoding. Large pages outside this limit
// retain their original TEXT representation.
const GZIP_PAGE_TAG: &[u8; 4] = b"SJG\x01";
const MIN_COMPRESSED_PAGE: usize = 4 * 1024;
const MAX_COMPRESSED_PAGE: usize = 64 * 1024 * 1024;

/// Reserve before dispatch so interruption cannot renew a crawl's mobile allowance.
pub(crate) struct MobileSlots {
    used: std::sync::atomic::AtomicUsize,
    limit: usize,
    journal: Option<std::sync::Mutex<Connection>>,
}

impl MobileSlots {
    pub(crate) fn new(
        job: Option<&CrawlJournal>,
        budget: crate::engine::MobileBudget,
    ) -> Result<Self> {
        let limit = match budget {
            crate::engine::MobileBudget::Attempts(n) => n.get() as usize,
            crate::engine::MobileBudget::All => usize::MAX,
        };
        let (used, journal) = if let Some(job) = job {
            // The coordinator owns its connection. Workers share this writer only
            // for the short reservation statement, never for a browser request.
            let db = Connection::open_with_flags(
                job.directory.join(format!("{}.sqlite", job.id)),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
            )?;
            db.busy_timeout(Duration::from_secs(2))?;
            crate::resource::configure_database(&db)?;
            db.pragma_update(None, "synchronous", "FULL")?;
            db.execute_batch("CREATE TABLE IF NOT EXISTS mobile_attempts(id INTEGER PRIMARY KEY)")?;
            let used = db.query_row("SELECT count(*) FROM mobile_attempts", [], |r| r.get(0))?;
            (used, Some(std::sync::Mutex::new(db)))
        } else {
            (0, None)
        };
        Ok(Self {
            used: std::sync::atomic::AtomicUsize::new(used),
            limit,
            journal,
        })
    }

    pub(crate) fn attempts(&self) -> usize {
        self.used.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.attempts() >= self.limit
    }

    pub(crate) fn reserve(&self) -> Result<bool> {
        use std::sync::atomic::Ordering::Relaxed;
        if self
            .used
            .try_update(Relaxed, Relaxed, |used| {
                (used < self.limit).then(|| used + 1)
            })
            .is_err()
        {
            return Ok(false);
        }
        if let Some(db) = &self.journal {
            db.lock()
                .unwrap()
                .execute("INSERT INTO mobile_attempts DEFAULT VALUES", [])?;
        }
        Ok(true)
    }
}

pub struct CrawlJournal {
    db: Connection,
    _lock: File,
    directory: PathBuf,
    id: String,
}

impl CrawlJournal {
    pub fn create(output: Option<&Path>, options: &AuditOptions, config: &Value) -> Result<Self> {
        let directory = journal_directory(output)?;
        std::fs::create_dir_all(&directory)?;
        let journal = Self::create_in(&directory)?;
        journal.db.execute(
            "INSERT INTO crawl_job(options, config) VALUES (?1,?2)",
            params![
                serde_json::to_string(options)?,
                serde_json::to_string(config)?
            ],
        )?;
        Ok(journal)
    }

    fn create_in(directory: &Path) -> Result<Self> {
        let id = storage::id();
        let journal = Self::open(directory, &id, true)?;
        journal.db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE crawl_job (options TEXT NOT NULL, config TEXT NOT NULL);
             CREATE TABLE frontier (url TEXT NOT NULL UNIQUE, depth INTEGER NOT NULL);
             CREATE TABLE completed (url TEXT NOT NULL UNIQUE, record TEXT NOT NULL, page TEXT);",
        )?;
        Ok(journal)
    }

    pub(crate) fn request_key(scope: &str, opts: &AuditOptions, config: &Value) -> Result<String> {
        use sha2::{Digest, Sha256};
        let mut digest = digest_io::IoWrapper(Sha256::new());
        serde_json::to_writer(
            &mut digest,
            &("capture-v1", env!("CARGO_PKG_VERSION"), scope, opts, config),
        )?;
        Ok(hex::encode(digest.0.finalize()))
    }

    /// The work directory is scoped to the report store, caller and exact
    /// request. Never serialize the configuration or credentials into its name.
    pub(crate) fn audit_work(
        database: &Path,
        scope: &str,
        opts: &AuditOptions,
        config: &Value,
    ) -> Result<(Self, bool)> {
        let key = Self::request_key(scope, opts, config)?;
        let directory = database.with_added_extension("audit-work").join(&key);
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&directory)?;
        // A live owner always keeps its lock through publication. An identical
        // simultaneous request gets its own journal.
        for item in std::fs::read_dir(&directory)? {
            let item = item?;
            let path = item.path();
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            // Each saved MCP run already has a fresh, unique scope. An explicit
            // resume may reuse its own captures even when bypassing caches.
            if (opts.refresh && !scope.starts_with("mcp:"))
                || path.extension().is_none_or(|x| x != "sqlite")
                || !item.file_type()?.is_file()
                || !super::valid_id(id)
            {
                continue;
            }
            let journal = match Self::open(&directory, id, false) {
                Ok(job) => job,
                Err(error)
                    if matches!(
                        error.downcast_ref::<std::fs::TryLockError>(),
                        Some(std::fs::TryLockError::WouldBlock)
                    ) =>
                {
                    continue;
                }
                Err(_) if !path.try_exists()? => continue,
                Err(error) => return Err(error),
            };
            // Initialization publishes audit_start only after syncing the
            // capture file. Never attempt to resume a half-created empty job.
            if !journal.db.table_exists(None, "audit_start")? {
                ensure!(
                    !journal.db.table_exists(None, "completed")?
                        || !journal
                            .db
                            .prepare("SELECT 1 FROM completed LIMIT 1")?
                            .exists([])?,
                    "Missing audit checkpoint identity"
                );
                journal.discard_work()?;
                continue;
            }
            ensure!(
                journal
                    .db
                    .prepare("SELECT 1 FROM audit_start WHERE request=?1")?
                    .exists([&key])?,
                "Audit checkpoint does not match the current request"
            );
            // A process can die between report commit and checkpoint cleanup.
            // Never publish the same observations under a second audit ID.
            if database.is_file() {
                let db = Connection::open_with_flags(
                    database,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )?;
                if db.table_exists(None, "audit_checkpoints")?
                    && db
                        .prepare("SELECT 1 FROM audit_checkpoints WHERE token=?1")?
                        .exists([journal.token()?])?
                {
                    journal.discard_work()?;
                    continue;
                }
            }
            return Ok((journal, true));
        }
        let journal = Self::create_in(&directory)?;
        open_private(
            &journal.directory.join(format!("{}.frames", journal.id)),
            true,
        )?
        .sync_all()?;
        #[cfg(unix)]
        File::open(&directory)?.sync_all()?;
        let tx = journal.db.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE audit_start (started INTEGER NOT NULL,request TEXT NOT NULL,token BLOB NOT NULL)",
        )?;
        tx.execute(
            "INSERT INTO audit_start VALUES (?1,?2,randomblob(16))",
            params![jiff::Timestamp::now().as_millisecond(), key],
        )?;
        tx.commit()?;
        Ok((journal, false))
    }

    pub(crate) fn token(&self) -> Result<[u8; 16]> {
        Ok(self
            .db
            .query_row("SELECT token FROM audit_start", [], |row| row.get(0))?)
    }

    pub(crate) fn capture_file(&self) -> Result<(File, i64)> {
        let started = self
            .db
            .query_row("SELECT started FROM audit_start", [], |row| row.get(0))?;
        let path = self.directory.join(format!("{}.frames", self.id));
        ensure!(
            path.symlink_metadata()?.is_file(),
            "Invalid audit capture file"
        );
        Ok((
            OpenOptions::new().read(true).write(true).open(path)?,
            started,
        ))
    }

    pub(crate) fn discard_work(self) -> Result<()> {
        let Self {
            db,
            _lock,
            directory,
            id,
        } = self;
        db.close().map_err(|(_, e)| e)?;
        for suffix in ["sqlite", "sqlite-wal", "sqlite-shm", "frames", "lock"] {
            match std::fs::remove_file(directory.join(format!("{id}.{suffix}"))) {
                Ok(()) => (),
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        drop(_lock);
        Ok(())
    }

    pub fn resume(output: Option<&Path>, id: &str) -> Result<Self> {
        if !super::valid_id(id) {
            bail!("Malformed crawl id");
        }
        let journal = Self::open(&journal_directory(output)?, id, false)?;
        remove_snapshot_stages(&journal.directory, id)?;
        Ok(journal)
    }

    fn open(directory: &Path, id: &str, create: bool) -> Result<Self> {
        let path = directory.join(format!("{id}.sqlite"));
        if !create && !path.is_file() {
            bail!("No resumable crawl found for {id}");
        }
        let verified_directory = directory.canonicalize()?;
        let lock = open_private(&directory.join(format!("{id}.lock")), false)?;
        lock.try_lock().with_context(|| {
            format!("Could not take the lock for crawl {id}; check whether it is already running")
        })?;
        // The SQLite file becomes discoverable only while we hold its lock.
        if create {
            open_private(&path, true)?;
        }
        let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(Duration::from_secs(2))?;
        crate::resource::configure_database(&db)?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS sitemap_items(entry TEXT NOT NULL,source TEXT);
             CREATE TABLE IF NOT EXISTS sitemap_history(url TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS sitemap_counts(id INTEGER PRIMARY KEY,items INTEGER NOT NULL,prior INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS sitemap_discovery (
                id INTEGER PRIMARY KEY CHECK (id = 1), inventory BLOB NOT NULL
             );",
        )?;
        db.execute_batch(RETRY_SCHEMA)?;
        Ok(Self {
            db,
            _lock: lock,
            directory: verified_directory,
            id: id.to_owned(),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub(super) fn stage_snapshot(&self, directory: &Path) -> Result<NamedTempFile> {
        if directory.canonicalize()? != self.directory {
            return Ok(NamedTempFile::new_in(directory)?);
        }
        Ok(tempfile::Builder::new()
            .prefix(&snapshot_stage_prefix(&self.id))
            .suffix(STAGE_SUFFIX)
            .rand_bytes(STAGE_RANDOM_LEN)
            .tempfile_in(directory)?)
    }

    pub fn profile(&self) -> Result<(AuditOptions, Value)> {
        let id = self
            .db
            .query_row("SELECT rowid FROM crawl_job", [], |row| {
                row.get::<_, i64>(0)
            })?;
        let mut charge = OwnedDocument::default();
        let mut options = self
            .db
            .blob_open(rusqlite::MAIN_DB, "crawl_job", "options", id, true)?;
        let mut config = self
            .db
            .blob_open(rusqlite::MAIN_DB, "crawl_job", "config", id, true)?;
        Ok((charge.decode_as(&mut options)?, charge.decode(&mut config)?))
    }

    pub fn update_profile(&self, opts: &AuditOptions, config: &Value) -> Result<()> {
        self.db.execute(
            "UPDATE crawl_job SET options=?1,config=?2",
            params![serde_json::to_string(opts)?, serde_json::to_string(config)?],
        )?;
        Ok(())
    }

    pub(crate) fn sitemap_discovery(
        &self,
        filter: &crate::url_filter::UrlFilter,
        prior: &crate::sitemap::Rows,
        charge: &mut OwnedDocument,
    ) -> Result<Option<SitemapResult>> {
        if !self
            .db
            .prepare_cached("SELECT 1 FROM sitemap_discovery WHERE id=1")?
            .exists([])?
        {
            return Ok(None);
        }
        let blob =
            self.db
                .blob_open(rusqlite::MAIN_DB, "sitemap_discovery", "inventory", 1, true)?;
        let mut reader = flate2::read::GzDecoder::new(BufReader::new(blob));
        // Restore inline occurrences before reading the indexed sitemap history.
        let (mut inventory, sources, urls): (SitemapResult, Vec<String>, Vec<String>) =
            charge.decode_as(&mut reader)?;
        for url in urls {
            prior.remember(&filter.normalize_url(&url), &url)?;
        }
        let mut history = self
            .db
            .prepare("SELECT url FROM sitemap_history ORDER BY rowid")?;
        let mut previous = history.query([])?;
        while let Some(row) = previous.next()? {
            let url = row.get_ref(0)?.as_str()?;
            prior.remember(&filter.normalize_url(url), url)?;
        }
        let mut items = crate::sitemap::Rows::new()?;
        for (i, entry) in std::mem::take(&mut inventory.entries)
            .into_iter()
            .enumerate()
        {
            let url = entry["loc"].as_str().context("Missing saved sitemap URL")?;
            items.append(url, &entry, sources.get(i).map(String::as_str))?;
        }
        inventory.urls = Vec::new();
        inventory.url_sources = None;
        let mut stmt = self
            .db
            .prepare("SELECT rowid,source FROM sitemap_items ORDER BY rowid")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let mut item_charge = charge.sibling();
            let mut blob = self.db.blob_open(
                rusqlite::MAIN_DB,
                "sitemap_items",
                "entry",
                row.get(0)?,
                true,
            )?;
            let entry = item_charge.decode(&mut blob)?;
            items.append(
                entry["loc"].as_str().context("Missing saved sitemap URL")?,
                &entry,
                row.get_ref(1)?.as_str_or_null()?,
            )?;
        }
        if let Some(expected) = self
            .db
            .query_row(
                "SELECT items,prior FROM sitemap_counts WHERE id=1",
                [],
                |r| Ok((r.get::<_, usize>(0)?, r.get::<_, usize>(1)?)),
            )
            .optional()?
        {
            ensure!(
                expected.0 == items.len
                    && expected.1
                        == self
                            .db
                            .query_row("SELECT count(*) FROM sitemap_history", [], |r| r
                                .get::<_, usize>(0))?,
                "Incomplete sitemap checkpoint"
            );
        }
        inventory.rows = Some(std::sync::Arc::new(items));
        drop(sources);
        inventory.account_discovery(charge)?;
        Ok(Some(inventory))
    }

    pub(crate) fn save_sitemap_discovery(
        &self,
        inventory: &SitemapResult,
        prior: &crate::sitemap::Rows,
    ) -> Result<()> {
        use std::io::Seek;
        let mut writer =
            flate2::write::GzEncoder::new(tempfile::tempfile()?, flate2::Compression::fast());
        let empty: &[String] = &[];
        serde_json::to_writer(&mut writer, &(inventory, empty, empty))?;
        let mut metadata = writer.finish()?;
        let len = metadata.stream_position()?;
        metadata.rewind()?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO sitemap_discovery(id,inventory) VALUES(1,zeroblob(?1))",
            [len],
        )?;
        {
            let mut blob = tx.blob_open(
                rusqlite::MAIN_DB,
                "sitemap_discovery",
                "inventory",
                1,
                false,
            )?;
            ensure!(
                std::io::copy(&mut metadata, &mut blob)? == len,
                "Incomplete sitemap write"
            );
            blob.close()?;
        }
        tx.execute_batch("DELETE FROM sitemap_items; DELETE FROM sitemap_history;")?;
        let mut count = 0;
        if let Some(items) = &inventory.rows {
            let mut insert = tx.prepare("INSERT INTO sitemap_items VALUES(?1,?2)")?;
            for i in 0..items.len {
                let (entry, source) = items.item(i)?;
                insert.execute(params![serde_json::to_string(&entry)?, source])?;
            }
            count = items.len;
        }
        let mut history = 0usize;
        prior.history(|url| {
            tx.prepare_cached("INSERT INTO sitemap_history VALUES(?1)")?
                .execute([url])?;
            history += 1;
            Ok(())
        })?;
        tx.execute(
            "INSERT OR REPLACE INTO sitemap_counts VALUES(1,?1,?2)",
            params![count, history],
        )?;
        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn checkpoint(&self) -> Result<Value> {
        let mut pages = Vec::new();
        let mut records = Vec::new();
        self.visit_records(|record| {
            records.push(record);
            Ok(())
        })?;
        self.visit_pages(|page| {
            pages.push(page);
            Ok(())
        })?;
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

    /// Visit completed records in commit order without reading their page data.
    pub fn visit_records(&self, visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        self.visit_records_in(&MemoryBudget::reader(), visit)
    }

    pub(crate) fn visit_records_in(
        &self,
        budget: &MemoryBudget,
        mut visit: impl FnMut(Value) -> Result<()>,
    ) -> Result<()> {
        let mut statement = self
            .db
            .prepare("SELECT rowid FROM completed ORDER BY rowid")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let mut charge = OwnedDocument::new(budget.clone());
            let mut record =
                self.db
                    .blob_open(rusqlite::MAIN_DB, "completed", "record", row.get(0)?, true)?;
            visit(charge.decode(&mut record)?)?;
        }
        Ok(())
    }

    /// The visitor owns any values it retains after the callback returns.
    pub fn visit_pages(&self, visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        self.visit_pages_in(&MemoryBudget::reader(), visit)
    }

    pub(crate) fn visit_pages_in(
        &self,
        budget: &MemoryBudget,
        mut visit: impl FnMut(Value) -> Result<()>,
    ) -> Result<()> {
        let mut statement = self.page_rows()?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let (page, _charge) = self.read_page(row, budget)?;
            visit(page)?;
        }
        Ok(())
    }

    /// An alias can precede the exact key. Stop at the first matching committed row.
    pub(crate) fn find_first_page(
        &self,
        budget: &MemoryBudget,
        matches: impl Fn(&Value) -> bool,
    ) -> Result<Option<(Value, OwnedDocument)>> {
        let mut statement = self.page_rows()?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let page = self.read_page(row, budget)?;
            if matches(&page.0) {
                return Ok(Some(page));
            }
        }
        Ok(None)
    }

    fn page_rows(&self) -> Result<rusqlite::Statement<'_>> {
        Ok(self.db.prepare(
            "SELECT rowid,typeof(page) FROM completed WHERE page IS NOT NULL ORDER BY rowid",
        )?)
    }

    // SQLite's incremental reader handles TEXT as well as BLOB. A normal
    // column read could materialize the full payload before admission.
    fn read_page(
        &self,
        row: &rusqlite::Row<'_>,
        budget: &MemoryBudget,
    ) -> Result<(Value, OwnedDocument)> {
        let mut charge = OwnedDocument::new(budget.clone());
        let mut data =
            self.db
                .blob_open(rusqlite::MAIN_DB, "completed", "page", row.get(0)?, true)?;
        let page = match row.get_ref(1)?.as_str()? {
            "text" => charge.decode(&mut data)?,
            "blob" => read_compressed_page(data.len(), data, &mut charge)?,
            _ => bail!("Invalid crawl journal page type"),
        };
        Ok((page, charge))
    }

    /// Resume retries at the front and preserve FIFO order for other discoveries.
    pub fn visit_frontier(&self, mut visit: impl FnMut(&str, usize) -> Result<()>) -> Result<()> {
        let mut statement = self
            .db
            .prepare("SELECT f.url,f.depth FROM crawl_retries r JOIN frontier f USING(url) ORDER BY r.rowid DESC")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?, row.get(1)?)?;
        }
        let mut pending = self.db.prepare(
            "SELECT url,depth FROM frontier f WHERE NOT EXISTS
             (SELECT 1 FROM crawl_retries r WHERE r.url=f.url) ORDER BY f.rowid",
        )?;
        let mut rows = pending.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?, row.get(1)?)?;
        }
        Ok(())
    }

    #[cfg(test)]
    fn enqueue<'a>(&self, urls: impl Iterator<Item = (&'a str, usize)>) -> Result<()> {
        let transaction = self.db.unchecked_transaction()?;
        Self::insert_discoveries(&transaction, urls)?;
        transaction.commit()?;
        Ok(())
    }

    /// The scheduler's temporary ready index shares this connection so that
    /// discovered URLs can enter the persistent frontier on the same commit.
    pub(crate) fn ready_connection(&self) -> &Connection {
        &self.db
    }

    pub(crate) fn enqueue_ready(&self, position: i64) -> Result<()> {
        Self::insert_ready(&self.db, position)
    }

    pub(crate) fn finish_url<'a>(
        &self,
        url: &str,
        record: &Value,
        page: Option<&Value>,
        discovered: impl Iterator<Item = (&'a str, usize)>,
    ) -> Result<()> {
        self.finish_and_enqueue(url, record, page, |transaction| {
            Self::insert_discoveries(transaction, discovered)
        })
    }

    pub(crate) fn finish_url_from_ready(
        &self,
        url: &str,
        record: &Value,
        page: Option<&Value>,
        position: Option<i64>,
        save_pacing: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        self.finish_and_enqueue(url, record, page, |transaction| {
            save_pacing(transaction)?;
            if let Some(position) = position {
                Self::insert_ready(transaction, position)?;
            }
            Ok(())
        })
    }

    fn finish_and_enqueue(
        &self,
        url: &str,
        record: &Value,
        page: Option<&Value>,
        enqueue: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        let page = page.map(store_page).transpose()?;
        let record = serde_json::to_string(record)?;
        let transaction = self.db.unchecked_transaction()?;
        transaction
            .prepare_cached("INSERT INTO completed(url,record,page) VALUES (?1,?2,?3)")?
            .execute(params![url, record, page])?;
        transaction
            .prepare_cached("DELETE FROM frontier WHERE url=?1")?
            .execute([url])?;
        transaction
            .prepare_cached("DELETE FROM crawl_retries WHERE url=?1")?
            .execute([url])?;
        enqueue(&transaction)?;
        transaction.commit()?;
        Ok(())
    }

    fn insert_ready(connection: &Connection, position: i64) -> Result<()> {
        connection
            .prepare_cached(
                "INSERT OR IGNORE INTO frontier(url,depth)
                 SELECT url,depth FROM temp.crawl_ready_frontier AS ready
                 WHERE position>=?1 AND NOT EXISTS (SELECT 1 FROM completed WHERE url=ready.url)
                 ORDER BY position",
            )?
            .execute([position])?;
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

fn store_page(page: &Value) -> Result<SqlValue> {
    let json = serde_json::to_string(page)?;
    if (MIN_COMPRESSED_PAGE..=MAX_COMPRESSED_PAGE).contains(&json.len()) {
        let mut header = GZIP_PAGE_TAG.to_vec();
        header.extend_from_slice(&(json.len() as u32).to_le_bytes());
        let mut encoder = flate2::write::GzEncoder::new(header, flate2::Compression::fast());
        encoder.write_all(json.as_bytes())?;
        let compressed = encoder.finish()?;
        if compressed.len() < json.len() {
            return Ok(SqlValue::Blob(compressed));
        }
    }
    Ok(SqlValue::Text(json))
}

fn read_compressed_page(
    stored: usize,
    mut data: impl Read,
    charge: &mut OwnedDocument,
) -> Result<Value> {
    let mut tag = [0; 4];
    data.read_exact(&mut tag)?;
    ensure!(
        &tag == GZIP_PAGE_TAG,
        "Unknown compressed crawl page format"
    );
    let mut declared = [0; 4];
    data.read_exact(&mut declared)?;
    let length = u32::from_le_bytes(declared) as usize;
    ensure!(
        length <= MAX_COMPRESSED_PAGE,
        "Invalid compressed crawl page length"
    );
    ensure!(stored < length, "Invalid compressed crawl page size");
    let mut decoder = flate2::bufread::GzDecoder::new(BufReader::new(data));
    // Allow one extra byte so parsing reaches and validates the gzip trailer
    // when the declared size matches the actual size.
    let mut input = decoder.by_ref().take(length as u64 + 1);
    let page = charge.decode(&mut input)?;
    ensure!(
        input.limit() == 1 && decoder.get_mut().fill_buf()?.is_empty(),
        "Compressed crawl page length differs from its stored length"
    );
    Ok(page)
}

fn journal_directory(output: Option<&Path>) -> Result<PathBuf> {
    Ok(match output {
        Some(path) => path.to_path_buf(),
        None => std::env::current_dir()?,
    }
    .join(".sonjoo/crawls"))
}

fn snapshot_stage_prefix(id: &str) -> String {
    format!(".sonjoo-crawl-{id}-")
}

fn remove_snapshot_stages(directory: &Path, id: &str) -> Result<()> {
    // The caller holds this crawl's lock. Only its specially named stages
    // can remain after an interrupted snapshot write.
    let prefix = snapshot_stage_prefix(id);
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let reserved = name
            .to_str()
            .and_then(|name| name.strip_prefix(&prefix))
            .and_then(|name| name.strip_suffix(STAGE_SUFFIX))
            .is_some_and(|random| {
                random.len() == STAGE_RANDOM_LEN
                    && random.bytes().all(|byte| byte.is_ascii_alphanumeric())
            });
        if reserved && entry.file_type()?.is_file() {
            match std::fs::remove_file(entry.path()) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sitemap_checkpoint_is_atomic_and_retains_duplicate_sources() -> Result<()> {
        use crate::sitemap::Rows;
        let dir = tempfile::tempdir()?;
        let journal = CrawlJournal::create(Some(dir.path()), &AuditOptions::default(), &json!({}))?;
        let id = journal.id().to_owned();
        let mut rows = Rows::new()?;
        let loc = "https://example.test/کتاب";
        for source in ["a", "a", "b"] {
            rows.append(
                loc,
                &json!({"loc":loc,"lastmod":"2026-01-01"}),
                Some(source),
            )?;
        }
        let filter = crate::url_filter::UrlFilter::new(Default::default())?;
        let prior = Rows::new()?;
        prior.remember("old", "https://example.test/old")?;
        let mut map = SitemapResult {
            content: Some("original".into()),
            rows: Some(std::sync::Arc::new(rows)),
            ..Default::default()
        };
        journal.save_sitemap_discovery(&map, &prior)?;
        journal.db.execute_batch("CREATE TEMP TRIGGER no_space BEFORE INSERT ON sitemap_items BEGIN SELECT raise(ABORT,'disk full'); END;")?;
        map.content = Some("replacement".into());
        assert!(journal.save_sitemap_discovery(&map, &prior).is_err());
        drop(journal);
        let journal = CrawlJournal::resume(Some(dir.path()), &id)?;
        let recovered = Rows::new()?;
        let map = journal
            .sitemap_discovery(&filter, &recovered, &mut OwnedDocument::default())?
            .unwrap();
        let rows = map.rows.unwrap();
        assert_eq!(map.content.as_deref(), Some("original"));
        assert_eq!(rows.len, 3);
        assert_eq!(rows.item(2)?.1.as_deref(), Some("b"));
        assert_eq!(rows.sources()?.2[0]["sitemaps"], json!(["a", "b"]));
        assert_eq!(rows.duplicates()?.1, 1);
        let mut history = Vec::new();
        recovered.history(|url| {
            history.push(url.to_string());
            Ok(())
        })?;
        assert_eq!(history, ["https://example.test/old"]);
        journal
            .db
            .execute("DELETE FROM sitemap_items WHERE rowid=1", [])?;
        assert!(
            journal
                .sitemap_discovery(&filter, &Rows::new()?, &mut OwnedDocument::default())
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn ready_index_updates_frontier_with_atomic_completion() {
        let directory = tempfile::tempdir().unwrap();
        let journal =
            CrawlJournal::create(Some(directory.path()), &AuditOptions::default(), &json!({}))
                .unwrap();
        let root = "https://example.test/";
        journal.enqueue([(root, 0)].into_iter()).unwrap();
        let record = json!({"url": root, "statusCode": 200, "depth": 0});
        let page = json!({"url": root, "html": "<p>Recovered page</p>"});

        assert!(
            journal
                .finish_url_from_ready(root, &record, Some(&page), Some(30), |_| Ok(()))
                .is_err()
        );
        assert!(
            journal
                .find_first_page(&MemoryBudget::reader(), |_| true)
                .unwrap()
                .is_none()
        );
        let mut frontier = Vec::new();
        journal
            .visit_frontier(|url, depth| {
                frontier.push((url.to_owned(), depth));
                Ok(())
            })
            .unwrap();
        assert_eq!(frontier, [(root.to_owned(), 0)]);

        journal
            .ready_connection()
            .execute_batch(
                "CREATE TEMP TABLE crawl_ready_frontier(
                    position INTEGER PRIMARY KEY,
                    url TEXT NOT NULL UNIQUE,
                    host TEXT NOT NULL,
                    depth INTEGER NOT NULL
                 );
                 INSERT INTO crawl_ready_frontier VALUES
                    (19,'https://example.test/b','example.test',2),
                    (12,'https://example.test/a','example.test',1),
                    (-1,'https://example.test/excluded','example.test',9);",
            )
            .unwrap();
        journal.enqueue_ready(0).unwrap();
        journal
            .ready_connection()
            .execute(
                "INSERT INTO crawl_ready_frontier VALUES
                    (45,'https://example.test/d','example.test',4),
                    (40,?1,'example.test',5),
                    (31,'https://example.test/c','example.test',3)",
                [root],
            )
            .unwrap();
        journal
            .finish_url_from_ready(root, &record, Some(&page), Some(30), |_| Ok(()))
            .unwrap();
        let id = journal.id().to_owned();
        drop(journal);
        let resumed = CrawlJournal::resume(Some(directory.path()), &id).unwrap();
        assert_eq!(
            resumed.checkpoint().unwrap(),
            json!({"id": id, "pages": [page], "pageRecords": [record],
            "frontier": [
                {"url": "https://example.test/a", "depth": 1},
                {"url": "https://example.test/b", "depth": 2},
                {"url": "https://example.test/c", "depth": 3},
                {"url": "https://example.test/d", "depth": 4}
            ]})
        );
    }

    #[test]
    fn streaming_visitors_keep_exact_keys_and_checkpoint_order() {
        let directory = tempfile::tempdir().unwrap();
        let journal =
            CrawlJournal::create(Some(directory.path()), &AuditOptions::default(), &json!({}))
                .unwrap();
        let id = journal.id().to_owned();
        let old = "https://example.test/Z?x=1";
        let success = "https://example.test/a";
        let failure = "https://example.test/b";
        let pending = [
            ("https://example.test/future", 7),
            ("https://example.test/next", 2),
        ];
        let old_page = json!({"url": old, "html": "<p>Existing page</p>"});
        let old_record = json!({"url": old, "statusCode": 200, "depth": 0});
        journal
            .db
            .execute(
                "INSERT INTO completed(url,record,page) VALUES (?1,?2,?3)",
                params![old, old_record.to_string(), old_page.to_string()],
            )
            .unwrap();
        journal
            .enqueue([(failure, 0), (success, 1)].into_iter().chain(pending))
            .unwrap();
        let success_record = json!({"url": success, "statusCode": 200, "depth": 1});
        let page = json!({"url": success, "html": "<p>Page</p>".repeat(512)});
        journal
            .finish_url(success, &success_record, Some(&page), std::iter::empty())
            .unwrap();
        let failure_record = json!({"url": failure, "statusCode": 404, "depth": 0});
        journal
            .finish_url(failure, &failure_record, None, std::iter::empty())
            .unwrap();
        drop(journal);
        let resumed = CrawlJournal::resume(Some(directory.path()), &id).unwrap();
        let find = |url| {
            resumed
                .find_first_page(&MemoryBudget::reader(), |page| page["url"] == url)
                .unwrap()
                .map(|(page, _)| page)
        };
        assert_eq!(find(old), Some(old_page.clone()));
        assert_eq!(find(success), Some(page.clone()));
        assert_eq!(find(failure), None);
        assert_eq!(find("https://example.test/z?x=1"), None);
        assert_eq!(
            resumed
                .find_first_page(&MemoryBudget::reader(), |page| page["url"] == old
                    || page["url"] == success)
                .unwrap()
                .map(|(page, _)| page),
            Some(old_page.clone())
        );
        let mut pages = Vec::new();
        resumed
            .visit_pages(|value| {
                pages.push(value);
                Ok(())
            })
            .unwrap();
        assert_eq!(pages, [old_page, page]);
        let mut records = Vec::new();
        resumed
            .visit_records(|record| {
                records.push(record);
                Ok(())
            })
            .unwrap();
        assert_eq!(records, [old_record, success_record, failure_record]);
        let mut frontier = Vec::new();
        resumed
            .visit_frontier(|url, depth| {
                frontier.push((url.to_owned(), depth));
                Ok(())
            })
            .unwrap();
        assert_eq!(
            frontier,
            pending.map(|(url, depth)| (url.to_owned(), depth))
        );
    }

    #[test]
    fn mobile_slots_survive_interruption_and_concurrent_reservations() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = Some(directory.path());
        let options = AuditOptions {
            mobile: true,
            mobile_budget: "30".parse().unwrap(),
            ..Default::default()
        };
        let job = CrawlJournal::create(root, &options, &json!({}))?;
        let id = job.id().to_owned();
        let slots = MobileSlots::new(Some(&job), options.mobile_budget)?;
        for _ in 0..28 {
            assert!(slots.reserve()?);
        }
        drop((slots, job));
        let job = CrawlJournal::resume(root, &id)?;
        let budget = job.profile()?.0.mobile_budget;
        let slots = MobileSlots::new(Some(&job), budget)?;
        assert!(!slots.exhausted());
        let granted = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| slots.reserve().unwrap()))
                .collect();
            workers
                .into_iter()
                .map(|w| usize::from(w.join().unwrap()))
                .sum::<usize>()
        });
        assert_eq!(granted, 2);
        assert!(slots.exhausted());
        drop((slots, job));
        let job = CrawlJournal::resume(root, &id)?;
        assert!(!MobileSlots::new(Some(&job), budget)?.reserve()?);
        Ok(())
    }

    #[test]
    fn journal_resumes_with_legacy_text_and_compressed_pages_in_order() {
        let directory = tempfile::tempdir().unwrap();
        let options = AuditOptions::default();
        let journal = CrawlJournal::create(Some(directory.path()), &options, &json!({})).unwrap();
        let id = journal.id().to_owned();
        let old_url = "https://example.test/old";
        let new_url = "https://example.test/new";
        let missing_url = "https://example.test/missing";
        let next_url = "https://example.test/next";
        let old_record = json!({"url": old_url, "statusCode": 200, "depth": 0});
        let old_page = json!({"url": old_url, "html": "<p>Existing page</p>", "loadTime": 0.125});
        journal
            .db
            .execute(
                "INSERT INTO completed(url,record,page) VALUES (?1,?2,?3)",
                params![old_url, old_record.to_string(), old_page.to_string()],
            )
            .unwrap();
        journal
            .enqueue([(new_url, 1), (missing_url, 1)].into_iter())
            .unwrap();
        let new_record = json!({"url": new_url, "statusCode": 200, "depth": 1});
        let new_page = json!({"url": new_url, "html": "<p>داده های چندزبانه</p>".repeat(512),
            "loadTime": 1.2345678901234567, "rendered": false, "escape": "\n\r\"\u{0000}"});
        journal
            .finish_url(
                new_url,
                &new_record,
                Some(&new_page),
                [(old_url, 2), (next_url, 2)].into_iter(),
            )
            .unwrap();
        let missing_record = json!({"url": missing_url, "statusCode": 404, "depth": 1});
        journal
            .finish_url(missing_url, &missing_record, None, std::iter::empty())
            .unwrap();
        drop(journal);

        let resumed = CrawlJournal::resume(Some(directory.path()), &id).unwrap();
        let original_json: Value = serde_json::from_str(&new_page.to_string()).unwrap();
        assert_eq!(
            resumed.checkpoint().unwrap(),
            json!({"id": id, "pages": [old_page, original_json],
                "pageRecords": [old_record, new_record, missing_record],
                "frontier": [{"url": next_url, "depth": 2}]})
        );
        let types = resumed
            .db
            .prepare("SELECT typeof(page) FROM completed ORDER BY rowid")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(types, ["text", "blob", "null"]);
        let legacy: String = resumed
            .db
            .query_row(
                "SELECT page FROM completed WHERE url=?1",
                [old_url],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(legacy, old_page.to_string());
        let integrity: String = resumed
            .db
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
    }

    #[test]
    fn journal_decode_charges_text_and_gzip_until_the_visitor_returns() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let journal =
            CrawlJournal::create(Some(directory.path()), &AuditOptions::default(), &json!({}))?;
        let budget = MemoryBudget::new(false, crate::resource::MIN_BYTES)?;
        let room = budget.available();
        // Both representations must reject before yielding a page to the consumer.
        let page = json!({"html":"x".repeat(90_000)});
        for encoded in [SqlValue::Text(page.to_string()), store_page(&page)?] {
            journal.db.execute(
                "INSERT OR REPLACE INTO completed VALUES('url','{}',?1)",
                [encoded],
            )?;
            let pressure = budget.acquire("pressure", room - 300_000)?;
            let error = journal
                .visit_pages_in(&budget, |_| panic!("unexpected admission"))
                .unwrap_err();
            assert!(
                error.to_string().contains("resource-exhausted"),
                "{error:#}"
            );
            drop(pressure);
            let mut visits = 0;
            journal.visit_pages_in(&budget, |observed| {
                assert_eq!(observed, page);
                assert!(budget.available() <= room - 540_000);
                visits += 1;
                Ok(())
            })?;
            assert_eq!(visits, 1);
            assert_eq!(budget.available(), room);
        }
        Ok(())
    }

    #[test]
    fn compressed_page_validates_version_size_and_gzip_trailer() {
        let tiny = json!({"html": "<b>Small</b>"});
        assert!(matches!(store_page(&tiny).unwrap(), SqlValue::Text(_)));
        let large = json!({"html": "<p>Large page</p>".repeat(512)});
        let SqlValue::Blob(blob) = store_page(&large).unwrap() else {
            panic!("expected gzip page");
        };
        let decode =
            |bytes: &[u8]| read_compressed_page(bytes.len(), bytes, &mut OwnedDocument::default());
        assert_eq!(decode(&blob).unwrap(), large);
        let mut permutations = [(); 5].map(|_| blob.clone());
        permutations[0][3] ^= 1;
        permutations[1][4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        let declared = u32::from_le_bytes(blob[4..8].try_into().unwrap());
        permutations[2][4..8].copy_from_slice(&(declared - 1).to_le_bytes());
        permutations[3][blob.len() - 8] ^= 1;
        permutations[4].extend_from_slice(b"trailing");
        for bad in permutations {
            assert!(decode(&bad).is_err());
        }
        assert!(decode(&blob[..blob.len() - 1]).is_err());
    }
}
