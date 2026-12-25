//! Optional URL evidence lives in the log project. Never write into a saved audit.
use super::activity::{timestamp, token, variant_key};
use super::*;
use crate::storage::Store;
use url::Position;

#[derive(Default, Deserialize, clap::Args)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct DatasetInput {
    pub name: String,
    /// Saved Website Audit ID, instead of an input file.
    #[arg(long)]
    audit: Option<String>,
    /// Local members explicitly supplied for a sitemap index.
    #[arg(long = "member")]
    pub members: Vec<PathBuf>,
    /// Worksheet names, defaulting to the first.
    #[arg(long = "sheet")]
    sheets: Vec<String>,
    /// Excel URL column header.
    #[arg(long)]
    url_column: Option<String>,
    /// URL list, CSV, sitemap XML or XLSX workbook.
    #[arg(long)]
    pub file: Option<PathBuf>,
    #[arg(long)]
    csv: bool,
    /// Observation date of the list or CSV, YYYY-MM-DD.
    #[arg(long)]
    date: Option<String>,
    #[arg(long)]
    max_rows: Option<u64>,
    #[arg(long)]
    input_mib: Option<u64>,
    #[arg(long)]
    storage_mib: Option<u64>,
    #[arg(long)]
    seconds: Option<u64>,
}

#[derive(Default, Deserialize, clap::Args)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Query {
    /// IANA display time zone. Defaults to project time or UTC.
    #[arg(long)]
    zone: Option<String>,
    /// Case-insensitive match before pagination.
    #[arg(long)]
    search: Option<String>,
    #[arg(long)]
    field: Option<String>,
    pub dataset: String,
    /// Optional second inventory or external dataset.
    #[arg(long)]
    compare: Option<String>,
    #[arg(long)]
    from: Option<String>,
    #[arg(long)]
    until: Option<String>,
    #[arg(long)]
    previous_from: Option<String>,
    #[arg(long)]
    previous_until: Option<String>,
    #[arg(long)]
    bot: Option<String>,
    #[arg(long)]
    bots_only: bool,
    #[arg(long)]
    source: Option<i64>,
    #[arg(long, value_enum)]
    identity: Option<identity::Identity>,
    /// Allow online verification. Cached evidence is available offline.
    #[arg(long)]
    verify: bool,
    /// observed, unobserved, log-only, ambiguous, unresolved, orphan, added or removed.
    #[arg(long)]
    filter: Option<String>,
    #[arg(long)]
    pub(super) after: Option<String>,
    /// Include private paths and imported field values.
    #[arg(long)]
    reveal: bool,
}

pub(super) const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS datasets(name TEXT PRIMARY KEY,metadata TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS evidence(
                name TEXT,k TEXT,scheme TEXT,path TEXT,line INTEGER,data TEXT,
                orphan INTEGER,ambiguous INTEGER DEFAULT 0,PRIMARY KEY(name,k)) WITHOUT ROWID;";

pub(super) fn datasets(db: &Connection) -> Result<Value> {
    if !db.table_exists(None, "datasets")? {
        return Ok(json!([]));
    }
    let mut stmt = db.prepare("SELECT metadata FROM datasets ORDER BY name")?;
    let mut out = Vec::new();
    for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
        out.push(serde_json::from_str::<Value>(&row?)?);
    }
    Ok(Value::Array(out))
}

fn inventory(path: &Path, id: &str) -> Result<(String, crate::explorer::Source<'static>)> {
    ensure!(valid_name(id), "Invalid saved audit ID");
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("Cannot open saved Website Audits")?;
    crate::resource::configure_database(&db)?;
    db.execute_batch("BEGIN")?;
    let date = db
        .query_row(
            "SELECT started_at FROM audits WHERE audit_id=?",
            [id],
            |row| row.get(0),
        )
        .context("Unknown saved audit")?;
    let source =
        Store::inventory_snapshot(db, id, false, &|| false)?.context("No saved crawl inventory")?;
    Ok((date, source))
}

fn stream_file(
    path: &Path,
    csv: bool,
    limit: u64,
    check: &impl Fn() -> Result<()>,
    mut save: impl FnMut(usize, &str, Value) -> Result<()>,
) -> Result<()> {
    let file = regular_file(path)?;
    let metadata = file.metadata()?;
    let size = metadata.len();
    ensure!(size <= limit, "Dataset byte budget reached");
    let mut input = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(if csv { b',' } else { 0 })
        .quoting(csv)
        .from_reader(file.take(0));
    let mut headers = Vec::new();
    let mut url_index = 0;
    let mut line = 0;
    let mut record = csv::StringRecord::new();
    loop {
        check()?;
        // Bound each read even for an unterminated quoted field. The reader
        // can also hold one buffer of lookahead, so check the consumed width.
        let start = input.position().byte();
        input.get_mut().set_limit(MAX_LINE as u64 + 1);
        let more = input.read_record(&mut record)?;
        ensure!(
            input.position().byte() - start <= MAX_LINE as u64 && input.get_ref().limit() > 0,
            "Inventory record exceeds 64 KiB"
        );
        ensure!(
            input.position().byte() <= size,
            "Dataset changed during import"
        );
        if !more {
            break;
        }
        line += 1;
        ensure!(!record.as_slice().contains('\0'), "NUL in URL input");
        if !csv {
            ensure!(record.len() == 1, "Invalid URL list");
            let url = record[0].trim();
            if !url.is_empty() {
                save(record.position().unwrap().line() as usize, url, json!({}))?;
            }
            continue;
        }
        if headers.is_empty() {
            ensure!(record.len() <= 33, "Use at most 32 evidence columns");
            let mut keys = std::collections::HashSet::new();
            for key in record.iter().map(str::trim) {
                ensure!(
                    !key.is_empty()
                        && key.len() <= 120
                        && !key.contains(char::is_control)
                        && keys.insert(key.to_lowercase()),
                    "Use unique nonempty column names"
                );
                headers.push(key.to_owned());
            }
            url_index = headers
                .iter()
                .position(|k| k.eq_ignore_ascii_case("url"))
                .context("CSV requires a URL column")?;
            continue;
        }
        if record.len() != headers.len() {
            save(line, "", Value::Null)?;
            continue;
        }
        let fields = headers
            .iter()
            .zip(&record)
            .enumerate()
            .filter(|(i, _)| *i != url_index)
            .map(|(_, (k, v))| (k.clone(), Value::from(v)))
            .collect();
        save(line, record[url_index].trim(), Value::Object(fields))?;
    }
    ensure!(
        input.position().byte() == size
            && input.get_ref().get_ref().metadata()?.modified().ok() == metadata.modified().ok(),
        "Dataset changed during import"
    );
    Ok(())
}

impl Project {
    #[cfg(test)]
    pub(super) fn dataset(&self, input: DatasetInput, cancel: &AtomicBool) -> Result<Value> {
        self.ingest(input, cancel, &|_| {})
    }

    pub(super) fn ingest(
        &self,
        input: DatasetInput,
        cancel: &AtomicBool,
        update: &dyn Fn(&Progress),
    ) -> Result<Value> {
        let ext = input
            .file
            .as_ref()
            .and_then(|f| f.extension()?.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        ensure!(
            (input.members.is_empty() || ext == "xml")
                && ((input.sheets.is_empty() && input.url_column.is_none()) || ext == "xlsx")
                && !(input.csv && matches!(ext.as_str(), "xlsx" | "xml")),
            "Invalid dataset format options"
        );
        let max_rows = input.max_rows.unwrap_or(1_000_000);
        let input_mib = input.input_mib.unwrap_or(1024);
        let seconds = input.seconds.unwrap_or(3600);
        ensure!(
            (1..=1_000_000_000).contains(&max_rows)
                && (1..=1_048_576).contains(&input_mib)
                && (1..=86400).contains(&seconds),
            "Invalid URL inventory budget"
        );
        ensure!(
            self.path.is_file(),
            "Import access logs before adding URL evidence"
        );
        ensure!(valid_name(&input.name), "Invalid dataset name");
        let mut db = Connection::open(&self.path)?;
        crate::resource::configure_database(&db)?;
        // SQLite's max_page_count is connection-local. Reapply the import limit.
        let limit: Option<u64> = db.query_row(
            "SELECT json_extract(outcome,'$.storageMib') FROM project",
            [],
            |r| r.get(0),
        )?;
        let limit = limit.unwrap_or(Options::default().storage_mib);
        self.limit_storage(&db, input.storage_mib.unwrap_or(limit).min(limit))?;
        let tx = db.transaction()?;
        tx.execute_batch(SCHEMA)?;
        let name = &input.name;
        let salt: Vec<u8> = tx.query_row("SELECT salt FROM project", [], |r| r.get(0))?;
        ensure!(
            tx.query_row("SELECT count(*) FROM datasets", [], |r| r
                .get::<_, usize>(0))?
                < 32,
            "At most 32 datasets per log project"
        );
        tx.execute("INSERT INTO datasets VALUES(?, '{}')", [name])
            .context("Choose an unused dataset name")?;
        let start = Instant::now();
        let (mut count, mut invalid, mut duplicates) = (0u64, 0u64, 0u64);
        let mut rejected = Vec::new();
        let check = || -> Result<()> {
            ensure!(
                !cancel.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(seconds),
                "Evidence import cancelled or timed out"
            );
            Ok(())
        };
        let mut last = start;
        let mut save = |line: usize, raw: &str, data: Value, orphan: bool| -> Result<()> {
            check()?;
            let rows = count + invalid + duplicates;
            ensure!(rows < max_rows, "Dataset row budget reached");
            if rows == 0 || last.elapsed() >= Duration::from_millis(250) {
                update(&Progress {
                    events: rows,
                    malformed: invalid,
                    duplicates,
                    ..Default::default()
                });
                last = Instant::now();
            }
            let url = crate::context::validate_url(raw).ok();
            let Some(url) = url.filter(|_| !data.is_null()) else {
                invalid += 1;
                if rejected.len() < 20 {
                    rejected.push(line);
                }
                return Ok(());
            };
            let host = &url[Position::BeforeHost..Position::AfterPort];
            let path = &url[Position::BeforeHost..Position::AfterPath];
            let variant = url.query().map_or_else(
                || "plain".into(),
                |q| variant_key(&variant_hash(&salt, host, url.path(), q)),
            );
            let key = format!("{}:{variant}", token(&salt, "url", path));
            let payload = serde_json::to_string(&data)?;
            ensure!(
                payload.len() <= 8192,
                "URL evidence exceeds 8 KiB at row {line}"
            );
            let args = params![name, key, url.scheme(), path, line, payload, orphan];
            if tx
                .prepare_cached(
                    "INSERT INTO evidence(name,k,scheme,path,line,data,orphan)
                VALUES(?,?,?,?,?,?,?) ON CONFLICT(name,k) DO NOTHING",
                )?
                .execute(args)?
                == 0
            {
                duplicates += 1;
                tx.prepare_cached("UPDATE evidence SET ambiguous=1 WHERE name=? AND k=? AND (scheme!=? OR data!=?)")?
                    .execute(params![name,key,url.scheme(),payload])?;
            } else {
                count += 1;
            }
            Ok(())
        };
        let (kind, observed) = match (&input.audit, &input.file, &input.date) {
            (Some(id), None, None) if !input.csv => {
                let audit_path = self
                    .path
                    .parent()
                    .and_then(Path::parent)
                    .context("Missing log home")?
                    .join("audits.db");
                let (date, source) = inventory(&audit_path, id)?;
                let mut line = 0;
                source.visit("rows", |row| {
                    line += 1;
                    let sitemap = row["sources"]
                        .as_array()
                        .is_some_and(|s| s.iter().any(|v| v == "sitemap"));
                    let orphan = row["inlinkCount"] == 0
                        && row["indexability"] == "indexable"
                        && row["orphanCandidate"] == true
                        && source.header["scope"]["mode"] != "sitemap";
                    let data = json!({"status":row["status"],"indexability":row["indexability"],
                        "inlinks":row["inlinkCount"],"sitemap":sitemap});
                    save(line, row["url"].as_str().unwrap_or_default(), data, orphan)
                })?;
                ("audit", date)
            }
            (None, Some(file), Some(date)) => {
                ensure!(
                    date.len() == 10 && date.parse::<jiff::civil::Date>().is_ok(),
                    "Invalid observation date"
                );
                let mut row = |line, url: &str, data| save(line, url, data, false);
                let limit = input_mib * MIB;
                let kind = match ext.as_str() {
                    "xml" => {
                        inventory::sitemap(file, &input.members, limit, &check, &mut row)?;
                        "xml"
                    }
                    "xlsx" => {
                        inventory::excel(
                            file,
                            &input.sheets,
                            input.url_column.as_deref().unwrap_or("URL"),
                            limit,
                            &check,
                            &mut row,
                        )?;
                        "xlsx"
                    }
                    _ => {
                        stream_file(file, input.csv, limit, &check, row)?;
                        if input.csv { "csv" } else { "list" }
                    }
                };
                (kind, date.clone())
            }
            _ => bail!("Choose a saved audit or one file with its observation date"),
        };
        ensure!(count > 0, "No valid URLs in dataset");
        let ambiguous: u64 = tx.query_row(
            "SELECT count(*) FROM evidence WHERE name=? AND ambiguous",
            [name],
            |r| r.get(0),
        )?;
        let metadata = json!({"name":name,"kind":kind,"observed":observed,"audit":input.audit,
            "imported":crate::engine::now(),"urls":count,"invalid":invalid,"invalidRows":rejected,
            "duplicates":duplicates,"ambiguous":ambiguous});
        tx.execute(
            "UPDATE datasets SET metadata=? WHERE name=?",
            params![metadata.to_string(), name],
        )?;
        check()?;
        tx.commit()?;
        Ok(json!({"state":"complete","dataset":metadata}))
    }

    pub(super) fn remove_dataset(&self, name: &str) -> Result<Value> {
        ensure!(
            self.path.is_file() && valid_name(name),
            "Invalid project or dataset"
        );
        let mut db = Connection::open(&self.path)?;
        let tx = db.transaction()?;
        ensure!(
            tx.execute("DELETE FROM datasets WHERE name=?", [name])? == 1,
            "Unknown dataset"
        );
        tx.execute("DELETE FROM evidence WHERE name=?", [name])?;
        tx.commit()?;
        Ok(json!({"state":"deleted","dataset":name}))
    }
}

impl Project {
    pub(super) fn coverage(&self, q: &Query, cancel: &AtomicBool) -> Result<Value> {
        self.coverage_report(q, cancel, None)
    }
    pub(super) fn coverage_report(
        &self,
        q: &Query,
        cancel: &AtomicBool,
        mut export: Option<&mut export::Rows>,
    ) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown log project");
        let mut db = Connection::open(&self.path)?;
        crate::resource::configure_database(&db)?;
        schema(&db)?;
        let clock = display::Preferences::load(&db)?.clock(q.zone.as_deref())?;
        let needle = q.search.as_deref().unwrap_or("").trim().to_lowercase();
        let field = q.field.as_deref().unwrap_or("key");
        ensure!(
            needle.len() <= 256
                && matches!(field, "key" | "path" | "state" | "data")
                && (q.reveal || !matches!(field, "path" | "data")),
            "Invalid search or private fields hidden"
        );
        let from = clock.bound(&q.from)?.unwrap_or(i64::MIN);
        let until = clock.bound(&q.until)?.unwrap_or(i64::MAX);
        let previous = match (
            clock.bound(&q.previous_from)?,
            clock.bound(&q.previous_until)?,
        ) {
            (None, None) => None,
            (Some(a), Some(b)) if a < b && q.from.is_some() && q.until.is_some() => Some(a..b),
            _ => bail!("Supply both bounds for both comparison periods"),
        };
        ensure!(
            from < until
                && q.after.as_ref().is_none_or(|s| s.len() <= 64)
                && q.compare.as_ref() != Some(&q.dataset),
            "Invalid coverage filters"
        );
        let filter = match q.filter.as_deref() {
            None => "1",
            Some("orphan") => "r.orphan",
            Some("added") if previous.is_some() => "r.current>0 AND r.prior=0",
            Some("removed") if previous.is_some() => "r.current=0 AND r.prior>0",
            Some(
                "observed" | "unobserved" | "log-only" | "ambiguous" | "unresolved"
                | "previous-only",
            ) => "r.state=?2",
            _ => bail!("Invalid filter or missing comparison period"),
        };

        activity::selection(&db, q.source)?;
        let claims = crawlers::Catalog::load(self.path.parent().unwrap())?;
        let selected_bot = claims.select(q.bot.as_deref(), q.bots_only)?;
        let mut checks = identity::Checks::new(
            self.path.parent().context("Missing log directory")?,
            q.verify,
        )?;
        let catalog = datasets(&db)?;
        let find = |id: &str| {
            catalog
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["name"] == id)
                .context("Unknown dataset")
        };
        let base = find(&q.dataset)?;
        let other = q.compare.as_deref().map(find).transpose()?;
        let (salt, state): (Vec<u8>, String) =
            db.query_row("SELECT salt,state FROM project", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let start = Instant::now();
        let check = || {
            ensure!(
                !cancel.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(60),
                "Coverage report cancelled or timed out"
            );
            Ok::<_, anyhow::Error>(())
        };
        // One counter per observed target, including the comparison interval.
        db.execute_batch(
            "PRAGMA temp.max_page_count=262144;
            CREATE TEMP TABLE hits(k TEXT PRIMARY KEY,id INTEGER,current INTEGER,prior INTEGER,
                first INTEGER,last INTEGER,unresolved INTEGER) WITHOUT ROWID",
        )?;
        let tx = db.transaction()?;
        {
            let mut add=tx.prepare("INSERT INTO hits VALUES(?,?,?,?,?,?,?)
                ON CONFLICT(k) DO UPDATE SET current=current+excluded.current, prior=prior+excluded.prior,
                first=coalesce(min(first,excluded.first),first,excluded.first),
                last=coalesce(max(last,excluded.last),last,excluded.last)")?;
            let mut stmt = tx.prepare(
                "SELECT e.event_id,host,target,variant,at_us,agent,e.source,
                CASE WHEN p.source IS NULL THEN e.ip ELSE p.client END
                FROM counted e LEFT JOIN proxy_clients p USING(source,line)
                WHERE at_us>=? AND at_us<?",
            )?;
            let mut rows = stmt.query([
                previous.as_ref().map_or(from, |p| from.min(p.start)),
                previous.as_ref().map_or(until, |p| until.max(p.end)),
            ])?;
            while let Some(row) = rows.next()? {
                check()?;
                let at = row.get::<_, i64>(4)?;
                let current = (from..until).contains(&at);
                let prior = previous.as_ref().is_some_and(|p| p.contains(&at));
                let source = row.get::<_, i64>(6)?;
                if (!current && !prior) || q.source.is_some_and(|s| s != source) {
                    continue;
                }
                let agent = row.get_ref(5)?.as_str_or_null()?.unwrap_or_default();
                let bot = claims.identify(agent);
                if !selected_bot.matches(bot) {
                    continue;
                }
                let ip = row
                    .get_ref(7)?
                    .as_str_or_null()?
                    .and_then(|v| v.parse().ok());
                let identity = checks.check(bot, ip);
                if q.identity.is_some_and(|s| s != identity) {
                    continue;
                }
                checks.record_owner(ip);
                let host = row.get_ref(1)?.as_str_or_null()?;
                let target = row.get_ref(2)?.as_str()?;
                let path = format!("{}{target}", host.unwrap_or_default());
                let variant = row.get_ref(3)?.as_blob_or_null()?;
                let k = format!(
                    "{}:{}",
                    token(&salt, "url", &path),
                    variant.map_or_else(|| "unknown".into(), variant_key)
                );
                let time = current.then_some(at);
                add.execute(params![
                    k,
                    row.get_ref(0)?,
                    current,
                    prior,
                    time,
                    time,
                    host.is_none() || variant.is_none() || target == "*"
                ])?;
            }
        }
        tx.commit()?;
        check()?;
        // Never fan out a log count over multiple schemes or conflicting data.
        db.execute("CREATE TEMP TABLE results AS
            WITH keys AS (SELECT k FROM hits UNION SELECT k FROM evidence WHERE name IN (?1,?2)),
            joined AS (SELECT keys.k,coalesce(h.current,0) current,coalesce(h.prior,0) prior,
                CASE WHEN a.ambiguous OR b.ambiguous OR a.scheme!=b.scheme THEN 'ambiguous'
                    WHEN h.unresolved THEN 'unresolved'
                    WHEN a.k IS NULL AND b.k IS NULL THEN CASE WHEN h.current>0 THEN 'log-only' ELSE 'previous-only' END
                    WHEN h.current>0 THEN 'observed' ELSE 'unobserved' END state,
                (coalesce(a.orphan,0) OR coalesce(b.orphan,0)) candidate
            FROM keys LEFT JOIN hits h USING(k)
            LEFT JOIN evidence a ON a.name=?1 AND a.k=keys.k
            LEFT JOIN evidence b ON b.name=?2 AND b.k=keys.k)
            SELECT k,current,prior,state,candidate AND state!='ambiguous' orphan FROM joined",
            params![q.dataset,q.compare])?;
        if !needle.is_empty() {
            let column = match field {
                "path" => "coalesce(a.path,b.path,coalesce(e.host,'')||e.target)",
                "state" => "r.state",
                "data" => "coalesce(a.data,'')||coalesce(b.data,'')",
                _ => "r.k",
            };
            // SQLite lower() is ASCII-only. Match both sides with Rust's Unicode mapping.
            let tx = db.transaction()?;
            tx.execute("CREATE TEMP TABLE excluded(k TEXT PRIMARY KEY)", [])?;
            {
                let mut exclude = tx.prepare("INSERT INTO excluded VALUES(?)")?;
                let mut stmt = tx.prepare(&format!("SELECT r.k,{column} FROM results r LEFT JOIN hits h USING(k) LEFT JOIN events e ON e.rowid=h.id
                    LEFT JOIN evidence a ON a.name=?1 AND a.k=r.k LEFT JOIN evidence b ON b.name=?2 AND b.k=r.k"))?;
                let mut rows = stmt.query(params![q.dataset, q.compare])?;
                while let Some(row) = rows.next()? {
                    check()?;
                    if !row.get_ref(1)?.as_str()?.to_lowercase().contains(&needle) {
                        exclude.execute([row.get_ref(0)?])?;
                    }
                }
            }
            tx.execute("DELETE FROM results WHERE k IN excluded", [])?;
            tx.commit()?;
        }
        let observed = if export.is_some() {
            let (start, end): (Option<i64>, Option<i64>) =
                db.query_row("SELECT min(first),max(last) FROM hits", [], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
            json!({"first":start.map(timestamp).transpose()?,"last":end.map(timestamp).transpose()?})
        } else {
            Value::Null
        };
        let matched = db.query_row(
            &format!(
                "SELECT count(*) FROM results r WHERE ?1 IS NULL OR ({})",
                filter.replace("?2", "?1")
            ),
            [&q.filter],
            |r| r.get::<_, u64>(0),
        )?;
        let mut counts = json!({});
        let mut totals = db.prepare("SELECT state,count(*) FROM results GROUP BY state")?;
        let mut rows = totals.query([])?;
        while let Some(row) = rows.next()? {
            counts[row.get_ref(0)?.as_str()?] = json!(row.get::<_, u64>(1)?);
        }
        check()?;
        let mut stmt = db.prepare(&format!(
            "SELECT r.k,r.current,r.prior,r.state,r.orphan,h.first,h.last,
            e.host,e.target,a.line,a.data,b.line,b.data,coalesce(a.path,b.path),coalesce(a.scheme,b.scheme)
            FROM results r LEFT JOIN hits h USING(k) LEFT JOIN events e ON e.rowid=h.id
            LEFT JOIN evidence a ON a.name=?3 AND a.k=r.k
            LEFT JOIN evidence b ON b.name=?4 AND b.k=r.k
            WHERE r.k>?1 AND ({filter}) ORDER BY r.k LIMIT ?5"
        ))?;
        let mut rows = stmt.query(params![
            q.after.as_deref().unwrap_or(""),
            q.filter,
            q.dataset,
            q.compare,
            if export.is_some() { -1 } else { 51 }
        ])?;
        let mut page = Vec::<Value>::new();
        let mut next = Value::Null;
        while let Some(row) = rows.next()? {
            check()?;
            if page.len() == 50 {
                next = page[49]["key"].clone();
                break;
            }
            let key = row.get_ref(0)?.as_str()?;
            let (url, variant) = key.split_once(':').context("Invalid stored target")?;
            let time = |i: usize| row.get::<_, Option<i64>>(i)?.map(timestamp).transpose();
            let state = row.get_ref(3)?.as_str()?;
            let mut item = json!({"key":key,"url":url,"variant":variant,"state":state,
                "events":row.get::<_,u64>(1)?,"previous":previous.as_ref().map(|_|row.get::<_,u64>(2)).transpose()?,
                "orphanCandidate":row.get::<_,bool>(4)?,"first":time(5)?,"last":time(6)?});
            for (field, i) in [("localFirst", 5), ("localLast", 6)] {
                item[field] = json!(
                    row.get::<_, Option<i64>>(i)?
                        .map(|t| clock.display(t))
                        .transpose()?
                );
            }
            if (q.reveal && export.is_none())
                || export.as_ref().is_some_and(|out| out.include_paths)
            {
                let host = row.get_ref(7)?.as_str_or_null()?.unwrap_or_default();
                let path = row.get_ref(8)?.as_str_or_null()?.unwrap_or_default();
                let address = row
                    .get_ref(13)?
                    .as_str_or_null()?
                    .map_or_else(|| format!("{host}{path}"), str::to_owned);
                if export.is_some() {
                    item["address"] = json!(export::address(&address));
                } else {
                    item["detail"] = json!({"path":address});
                }
            }
            if q.reveal
                && export.is_none()
                && variant == "plain"
                && !matches!(state, "ambiguous" | "unresolved")
                && let Some(scheme) = row.get_ref(14)?.as_str_or_null()?
            {
                item["detail"]["auditUrl"] =
                    json!(format!("{scheme}://{}", row.get_ref(13)?.as_str()?));
            }
            for (field, meta, i) in [("primary", Some(base), 9), ("comparison", other, 11)] {
                if let Some(line) = row.get::<_, Option<usize>>(i)? {
                    item[field] = json!({"row":line});
                    if state != "ambiguous" {
                        let data: Value = serde_json::from_str(row.get_ref(i + 1)?.as_str()?)?;
                        if meta.is_some_and(|m| m["kind"] == "audit") {
                            item[field]["audit"] = data;
                        } else if q.reveal && export.is_none() {
                            item["detail"][field] = data;
                        }
                    }
                }
            }
            if let Some(out) = &mut export {
                out.push(item)?
            } else {
                page.push(item);
            }
        }
        check()?;
        Ok(
            json!({"state":"complete","importState":state,"overview":observed,"dataset":base,"comparison":other,
            "zone":clock.name,"matched":matched,"searchField":(!needle.is_empty()).then_some(field),"counts":counts,"rows":page,"next":next,"provenance":self.provenance(&db)?,
            "verification":checks.summary(),
            "scope":{"identity":q.identity,"selection":if q.identity.is_some(){"filtered"}else{"all claims, including unverified requests"},"from":q.from,"until":q.until,"previousFrom":q.previous_from,"previousUntil":q.previous_until,
                "definitions":claims.summary(),"bot":selected_bot.names(),"botsOnly":q.bots_only,"source":q.source,"filter":q.filter},
            "matching":"Host, path and exact query fingerprint. Scheme is unavailable in access logs.",
            "advisory":"Missing observations apply only to this selection. Log-only URLs do not establish orphan status."}),
        )
    }
}
