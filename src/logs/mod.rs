//! Local access logs. One writer, one transaction per input, no audit database.
mod activity;
mod coverage;
mod crawlers;
mod display;
pub(crate) mod export;
mod formats;
mod identity;
mod inputs;
mod inventory;
mod network;
mod parse;
mod policy;
mod rotations;
mod service;
mod transfer;
pub(crate) use service::request;
pub use service::{Command, command};

use anyhow::{Context, Result, bail, ensure};
use flate2::read::MultiGzDecoder;
use ipnet::IpNet;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MIB: u64 = 1 << 20;
const MAX_LINE: usize = 64 * 1024;
const MAX_FILES: usize = 256;

#[derive(Deserialize, clap::Args)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Options {
    /// Comma-separated field names, or auto for Common and Combined.
    #[arg(long, default_value = "auto")]
    fields: String,
    /// Access log format. Set fields for positional overrides.
    #[arg(long, value_enum, default_value = "auto")]
    format: formats::Kind,
    /// Skip a header when supplying CSV or TSV columns manually.
    #[arg(long)]
    header: bool,
    /// Fixed offset for HAProxy timestamps.
    #[arg(long, default_value = "+00:00", allow_hyphen_values = true)]
    timezone: String,
    /// Host when the log does not include one.
    #[arg(long)]
    host: Option<String>,
    /// Trust a forwarded address only behind these proxy CIDRs (repeatable).
    #[arg(long = "trusted-proxy")]
    trusted_proxies: Vec<IpNet>,
    /// Import only these crawler products or @groups (comma-separated).
    #[arg(long)]
    bot: Option<String>,
    /// Include paths and queries matching this regular expression.
    #[arg(long)]
    include_url: Option<String>,
    /// Exclude matches even if included above.
    #[arg(long)]
    exclude_url: Option<String>,
    /// Ignore exact query keys in grouped activity only.
    #[arg(long, value_delimiter = ',')]
    ignore_query_keys: Vec<String>,
    /// Independent stream identifier for identical files from different servers.
    #[arg(long, default_value = "default")]
    stream: String,
    #[arg(long, default_value_t = Self::default().max_events)]
    max_events: u64,
    #[arg(long, default_value_t = Self::default().storage_mib)]
    storage_mib: u64,
    #[arg(long, default_value_t = Self::default().input_mib)]
    input_mib: u64,
    #[arg(long, default_value_t = Self::default().cache_mib)]
    cache_mib: u64,
    #[arg(long, default_value_t = Self::default().seconds)]
    seconds: u64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            fields: "auto".into(),
            format: Default::default(),
            header: false,
            timezone: "+00:00".into(),
            trusted_proxies: Vec::new(),
            host: None,
            bot: None,
            include_url: None,
            exclude_url: None,
            ignore_query_keys: Vec::new(),
            stream: "default".into(),
            max_events: 1_000_000,
            storage_mib: 1024,
            input_mib: 1024,
            cache_mib: 4,
            seconds: 3600,
        }
    }
}

const CLIENTS: &str = "CREATE TABLE IF NOT EXISTS proxy_clients(
    source INTEGER NOT NULL, line INTEGER NOT NULL, client TEXT,
    PRIMARY KEY(source,line)) WITHOUT ROWID";

fn schema(db: &Connection) -> Result<()> {
    db.execute_batch(CLIENTS)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS preferences(id INTEGER PRIMARY KEY,data TEXT NOT NULL)",
    )?;
    if !db.column_exists(None, "events", "referer")? {
        db.execute_batch("ALTER TABLE events ADD COLUMN referer TEXT")?;
    }
    if !db.column_exists(None, "events", "upstream_status")? {
        db.execute_batch("ALTER TABLE events ADD COLUMN upstream_status INTEGER")?;
    }
    if !db.column_exists(None, "events", "duration_unit")? {
        db.execute_batch("ALTER TABLE events ADD COLUMN duration_unit TEXT")?;
    }
    db.execute_batch("CREATE TABLE IF NOT EXISTS mappings(source INTEGER PRIMARY KEY, format TEXT, columns TEXT, zone TEXT)")?;
    if !db.column_exists(None, "events", "grouped_variant")? {
        db.execute_batch("ALTER TABLE events ADD COLUMN grouped_variant BLOB")?;
    }
    db.execute_batch("CREATE TABLE IF NOT EXISTS policies(source INTEGER PRIMARY KEY, policy_id TEXT NOT NULL, settings TEXT NOT NULL, excluded INTEGER NOT NULL)")?;
    db.execute_batch(rotations::SCHEMA)?;
    // Older imports discarded query strings. NULL means unavailable, never "no query".
    if !db.column_exists(None, "events", "variant")? {
        db.execute_batch(
            "BEGIN;
            ALTER TABLE events ADD COLUMN variant BLOB;
            ALTER TABLE events ADD COLUMN location TEXT;
            COMMIT;",
        )?;
    }
    Ok(())
}

fn valid_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
}

impl Options {
    fn validate(&self) -> Result<parse::Format<'_>> {
        ensure!(
            valid_name(&self.stream)
                && self.fields.len() <= 512
                && (1..=1_000_000_000).contains(&self.max_events)
                && (1..=1_048_576).contains(&self.storage_mib)
                && (1..=1_048_576).contains(&self.input_mib)
                && (1..=64).contains(&self.cache_mib)
                && (1..=86400).contains(&self.seconds),
            "Invalid log stream or resource budget"
        );
        ensure!(
            self.timezone.len() == 6
                && format!("2000-01-01T00:00:00{}", self.timezone)
                    .parse::<jiff::Timestamp>()
                    .is_ok(),
            "Expected a fixed timezone offset"
        );
        ensure!(
            !self.header
                || self.fields != "auto"
                    && matches!(self.format, formats::Kind::Csv | formats::Kind::Tsv),
            "Use header only with manual CSV or TSV fields"
        );
        ensure!(
            self.fields == "auto"
                || matches!(
                    self.format,
                    formats::Kind::Auto
                        | formats::Kind::Common
                        | formats::Kind::Csv
                        | formats::Kind::Tsv
                ),
            "Use positional mappings only with Common, CSV or TSV"
        );
        let has = |key| self.fields.split(',').any(|s| s.trim() == key);
        ensure!(
            self.trusted_proxies.len() <= 32
                && self
                    .trusted_proxies
                    .iter()
                    .all(|n| n.prefix_len() > 0 && n.trunc() == *n)
                && (self.trusted_proxies.is_empty()
                    || self.fields == "auto"
                    || (has("ip") && has("forwarded"))),
            "Use ip and forwarded columns with up to 32 explicit proxy networks"
        );
        parse::Format::new(&self.fields, self.host.as_deref())
    }
}

fn directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)?;
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "Expected a local directory"
    );
    Ok(())
}

struct Project {
    name: String,
    _lock: File,
    path: PathBuf,
}

impl Project {
    fn acquire(root: &Path, project: &str) -> Result<Self> {
        ensure!(
            valid_name(project),
            "Use 1–64 lowercase letters, digits, hyphens or underscores for the project"
        );
        directory(root)?;
        let lock = File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(root.join(".lock"))?;
        lock.try_lock().context("Another log operation is active")?;
        let path = root.join(format!("project-{project}.db"));
        if let Ok(meta) = path.symlink_metadata() {
            ensure!(meta.is_file(), "Invalid log project file");
        }
        Ok(Self {
            name: project.to_owned(),
            _lock: lock,
            path,
        })
    }

    fn limit_storage(&self, db: &Connection, mib: u64) -> Result<()> {
        ensure!(
            (1..=1_048_576).contains(&mib),
            "Invalid project storage budget"
        );
        let bytes = mib * MIB;
        ensure!(
            self.path.metadata()?.len() <= bytes,
            "Project already exceeds storage budget"
        );
        let page_size: u64 = db.pragma_query_value(None, "page_size", |r| r.get(0))?;
        db.pragma_update(None, "max_page_count", bytes / page_size)?;
        Ok(())
    }

    fn open(&self, options: &Options) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.path, fs::Permissions::from_mode(0o600))?;
        }
        crate::resource::configure_database(&db)?;
        db.execute_batch(&format!(
            "PRAGMA page_size=4096; PRAGMA journal_mode=DELETE;
            PRAGMA synchronous=FULL; PRAGMA cache_size=-{};",
            options.cache_mib * 1024
        ))?;
        self.limit_storage(&db, options.storage_mib)?;
        db.execute_batch("
            CREATE TABLE IF NOT EXISTS project(id INTEGER PRIMARY KEY, salt BLOB NOT NULL, state TEXT NOT NULL, outcome TEXT NOT NULL);
            INSERT OR IGNORE INTO project VALUES(1,randomblob(32),'incomplete','{}');
            CREATE TABLE IF NOT EXISTS sources(
                id INTEGER PRIMARY KEY, digest BLOB UNIQUE NOT NULL, name TEXT NOT NULL,
                stream TEXT NOT NULL, fields TEXT NOT NULL, host TEXT,
                events INTEGER NOT NULL, malformed INTEGER NOT NULL, overlaps INTEGER NOT NULL,
                missing_ip INTEGER NOT NULL, missing_host INTEGER NOT NULL, missing_agent INTEGER NOT NULL,
                missing_status INTEGER NOT NULL, missing_bytes INTEGER NOT NULL, missing_duration INTEGER NOT NULL,
                start_us INTEGER, end_us INTEGER);
            CREATE TABLE IF NOT EXISTS events(
                source INTEGER NOT NULL, line INTEGER NOT NULL, at_us INTEGER NOT NULL, zone TEXT NOT NULL,
                host TEXT, target TEXT NOT NULL, status INTEGER, agent TEXT, ip TEXT,
                bytes INTEGER, duration_us INTEGER, fingerprint BLOB NOT NULL, variant BLOB, location TEXT);
            CREATE INDEX IF NOT EXISTS by_time ON events(at_us);
            CREATE INDEX IF NOT EXISTS by_source ON events(source,line);
            CREATE INDEX IF NOT EXISTS by_request ON events(fingerprint,source);")?;
        schema(&db)?;
        Ok(db)
    }

    // Describe the input files independently of report filters. Never export
    // filenames or proxy settings. Source numbers correspond to event rows.
    fn provenance(&self, db: &Connection) -> Result<Value> {
        let mut stmt = db
            .prepare("SELECT id,events,start_us,end_us,coalesce(m.columns,fields),m.format,m.zone,coalesce(p.policy_id,'default'),coalesce(p.excluded,0),json_extract(p.settings,'$.ignoreQueryKeys'),json_extract(p.settings,'$.bot') FROM sources s LEFT JOIN mappings m ON m.source=s.id LEFT JOIN policies p ON p.source=s.id ORDER BY id LIMIT 51")?;
        let mut rows = stmt.query([])?;
        let mut sources = Vec::new();
        let mut more = false;
        while let Some(row) = rows.next()? {
            if sources.len() == 50 {
                more = true;
                break;
            }
            let time = |i: usize| {
                row.get::<_, Option<i64>>(i)?
                    .map(activity::timestamp)
                    .transpose()
            };
            let fields = row
                .get_ref(4)?
                .as_str()?
                .split('|')
                .next()
                .unwrap_or_default();
            sources.push(
                json!({"id":row.get::<_,u64>(0)?,"events":row.get::<_,u64>(1)?,
                "policy":row.get_ref(7)?.as_str()?,"excluded":row.get::<_,u64>(8)?,"ignoreQueryKeys":row.get::<_,Option<String>>(9)?.map(|s|serde_json::from_str::<Value>(&s)).transpose()?,"bot":row.get_ref(10)?.as_str_or_null()?,
                "first":time(2)?,"last":time(3)?,"mapping":fields,"format":row.get_ref(5)?.as_str_or_null()?,"zone":row.get_ref(6)?.as_str_or_null()?}),
            );
        }
        let mixed:bool=db.query_row("SELECT count(DISTINCT coalesce(p.policy_id,'default'))>1 FROM sources s LEFT JOIN policies p ON s.id=p.source",[],|r|r.get(0))?;
        Ok(
            json!({"mixedPolicies":mixed,"counting":rotations::summary(db)?,"project":self.name,"generatedAt":crate::engine::now(),
            "projectSources":sources,"moreSources":more}),
        )
    }

    // Only aggregates cross the project boundary. Never export paths, agents, client IPs or filenames.
    fn report(&self, db: &Connection) -> Result<Value> {
        let mut result = db.query_row(
            "SELECT count(*),sum(events),sum(malformed),sum(overlaps),
                sum(missing_ip),sum(missing_host),sum(missing_agent),sum(missing_status),
                sum(missing_bytes),sum(missing_duration),min(start_us),max(end_us) FROM sources",
            [],
            |row| {
                let count = |i: usize| row.get::<_, Option<u64>>(i).map(Option::unwrap_or_default);
                let time = |i: usize| {
                    row.get::<_, Option<i64>>(i).map(|v| {
                        v.and_then(|us| jiff::Timestamp::from_microsecond(us).ok())
                            .map(|t| t.to_string())
                    })
                };
                Ok(json!({
                    "sources": row.get::<_,u64>(0)?, "events": count(1)?,
                    "malformed": count(2)?, "possibleOverlaps": count(3)?,
                    "missing": {
                        "ip":count(4)?, "host":count(5)?, "agent":count(6)?,
                        "status":count(7)?, "bytes":count(8)?, "duration":count(9)?
                    },
                    "first":time(10)?, "last":time(11)?
                }))
            },
        )?;
        result["counting"] = rotations::summary(db)?;
        result["preferences"] = json!(display::Preferences::load(db)?);
        result["datasets"] = coverage::datasets(db)?;
        result["storageBytes"] = json!(self.path.metadata()?.len());
        let (state, outcome): (String, String) =
            db.query_row("SELECT state,outcome FROM project", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        result["state"] = json!(state);
        result
            .as_object_mut()
            .unwrap()
            .extend(serde_json::from_str::<serde_json::Map<String, Value>>(
                &outcome,
            )?);
        Ok(result)
    }
}

#[derive(Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    file: usize,
    files: usize,
    decoded_bytes: u64,
    events: u64,
    malformed: u64,
    duplicates: u64,
}

struct Budget<'a> {
    cancel: &'a AtomicBool,
    start: Instant,
    options: &'a Options,
    update: &'a dyn Fn(&Progress),
    last: Instant,
    progress: Progress,
}

impl Budget<'_> {
    fn check(&mut self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Relaxed), "Import cancelled");
        ensure!(
            self.start.elapsed() < Duration::from_secs(self.options.seconds),
            "Time budget reached"
        );
        if self.last.elapsed() >= Duration::from_millis(250) {
            (self.update)(&self.progress);
            self.last = Instant::now();
        }
        Ok(())
    }
}

// Even a stream of empty gzip members must periodically return control.
struct Source<'a> {
    file: Box<dyn Read + 'a>,
    cancel: &'a AtomicBool,
    deadline: Instant,
}

impl Read for Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("Import cancelled"));
        }
        if Instant::now() >= self.deadline {
            return Err(std::io::Error::other("Time budget reached"));
        }
        self.file.read(buf)
    }
}

fn reader<'a>(
    file: &'a mut File,
    entry: &'a inputs::Entry,
    budget: &Budget<'a>,
) -> Result<BufReader<Box<dyn Read + 'a>>> {
    file.rewind()?;
    let file: Box<dyn Read + 'a> = match &entry.member {
        Some(m) => Box::new(m.as_ref().with_reader(file, Default::default())?),
        None => Box::new(file),
    };
    let mut raw = BufReader::new(Source {
        file,
        cancel: budget.cancel,
        deadline: budget.start + Duration::from_secs(budget.options.seconds),
    });
    let gzip = raw.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let input: Box<dyn Read> = if gzip {
        Box::new(MultiGzDecoder::new(raw))
    } else {
        Box::new(raw)
    };
    Ok(BufReader::with_capacity(MAX_LINE, input))
}

// Hash decoded bytes before writing so even a full project can recognize a rotated
// or recompressed file. Recheck on insertion to reject files changing under us.
fn fingerprint(
    file: &mut File,
    entry: &inputs::Entry,
    seed: &Sha256,
    budget: &mut Budget<'_>,
) -> Result<[u8; 32]> {
    let mut input = reader(file, entry, budget)?;
    let mut digest = seed.clone();
    loop {
        budget.check()?;
        let data = input.fill_buf()?;
        if data.is_empty() {
            break;
        }
        budget.progress.decoded_bytes += data.len() as u64;
        ensure!(
            budget.progress.decoded_bytes <= budget.options.input_mib * MIB,
            "Decoded input budget reached"
        );
        digest.update(data);
        let n = data.len();
        input.consume(n);
    }
    Ok(digest.finalize().into())
}

fn regular_file(path: &Path) -> Result<File> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected a regular log file"
    );
    let mut source = File::options();
    source.read(true);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        source.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = source.open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular log file");
    Ok(file)
}

fn variant_hash(salt: &[u8], host: &str, path: &str, query: &str) -> [u8; 12] {
    let digest = Sha256::new()
        .chain_update(salt)
        .chain_update(b"query")
        .chain_update(host)
        .chain_update(path)
        .chain_update(b"?")
        .chain_update(query)
        .finalize();
    digest[..12].try_into().unwrap()
}

fn import_file(
    db: &mut Connection,
    entry: &inputs::Entry,
    policy: &policy::Policy,
    format: &parse::Format<'_>,
    budget: &mut Budget<'_>,
) -> Result<Value> {
    let opt = budget.options;
    let mut file = regular_file(&entry.path)?;
    ensure!(
        file.metadata()?.len() <= opt.input_mib * MIB,
        "Source file exceeds input budget"
    );
    let salt: Vec<u8> = db.query_row("SELECT salt FROM project", [], |r| r.get(0))?;
    let seed = Sha256::new()
        .chain_update(&salt)
        .chain_update(&opt.stream)
        .chain_update([0]);
    let before = budget.progress.decoded_bytes;
    let digest = fingerprint(&mut file, entry, &seed, budget)?;
    let size = budget.progress.decoded_bytes - before;
    ensure!(size > 0, "Empty log input");
    let mut mapping = if opt.trusted_proxies.is_empty() {
        opt.fields.clone()
    } else {
        format!(
            "{}|{}",
            opt.fields,
            serde_json::to_string(&opt.trusted_proxies)?
        )
    };
    if opt.format != formats::Kind::Auto || opt.header || opt.timezone != "+00:00" {
        mapping.push_str(&format!(
            "|{:?}|{}|{}",
            opt.format, opt.header, opt.timezone
        ));
    }
    if let Some((matches, id)) = db
        .query_row(
            "SELECT fields=? AND host IS ? AND coalesce(p.policy_id,'default')=?,id FROM sources s LEFT JOIN policies p ON s.id=p.source WHERE digest=?",
            params![mapping, opt.host,policy.id, digest.as_slice()],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?
    {
        ensure!(
            matches,
            "Source already imported with a different mapping, host or import policy. Reimport into a new project to change scope."
        );
        budget.progress.duplicates += 1;
        return Ok(json!({"state":"duplicate","source":id}));
    }

    let tx = db.transaction()?;
    tx.execute(
        "INSERT INTO sources VALUES(NULL,?,?,?,?,?,0,0,0,0,0,0,0,0,0,NULL,NULL)",
        params![digest.as_slice(), entry.name, opt.stream, mapping, opt.host],
    )?;
    let source = tx.last_insert_rowid();
    let mut decoder = formats::Decoder::new(opt, format);
    let mut input = reader(&mut file, entry, budget)?;
    let mut check = seed;
    let mut seen = 0;
    let mut line = Vec::with_capacity(MAX_LINE);
    let mut number = 0;
    let (mut valid, mut bad, mut overlap) = (0u64, 0u64, 0u64);
    let mut excluded = 0u64;
    let mut matched = None;
    let mut missing = [0u64; 6];
    let (mut first, mut last) = (i64::MAX, i64::MIN);
    {
        let mut insert = tx.prepare("INSERT INTO events(source,line,at_us,zone,host,target,status,agent,ip,bytes,duration_us,fingerprint,variant,location,upstream_status,duration_unit,grouped_variant,referer) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
        let mut forwarded = tx.prepare("INSERT INTO proxy_clients VALUES(?,?,?)")?;
        let mut exists =
            tx.prepare("SELECT source FROM events e JOIN sources s ON s.id=e.source WHERE fingerprint=? AND source<? AND s.stream=? ORDER BY source DESC LIMIT 1")?;
        loop {
            budget.check()?;
            line.clear();
            let mut long = false;
            loop {
                let buf = input.fill_buf()?;
                if buf.is_empty() {
                    break;
                }
                let n = buf
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(buf.len(), |i| i + 1);
                seen += n as u64;
                ensure!(seen <= size, "Log changed during import");
                check.update(&buf[..n]);
                if line.len() + n > MAX_LINE {
                    long = true;
                }
                if !long {
                    line.extend_from_slice(&buf[..n]);
                }
                let end = buf[n - 1] == b'\n';
                input.consume(n);
                if end {
                    break;
                }
                budget.check()?;
            }
            if line.is_empty() && !long {
                break;
            }
            let text = std::str::from_utf8(&line)
                .ok()
                .filter(|_| !long)
                .map(|s| s.trim_end_matches(['\r', '\n']));
            number += 1i64;
            let parsed = decoder.record(text);
            if matches!(parsed, formats::Record::Header) {
                continue;
            }
            let (Some(text), formats::Record::Event(row)) = (text, parsed) else {
                bad += 1;
                budget.progress.malformed += 1;
                continue;
            };
            if !policy.keeps(&row) {
                excluded += 1;
                continue;
            }
            ensure!(
                budget.progress.events < opt.max_events,
                "Project event budget reached"
            );
            let hash = Sha256::new()
                .chain_update(&salt)
                .chain_update(text)
                .finalize();
            if source > 1
                && let Some(id) = exists
                    .query_row(params![hash.as_slice(), source, opt.stream], |r| {
                        r.get::<_, i64>(0)
                    })
                    .optional()?
            {
                matched.get_or_insert(id);
                overlap += 1;
            }
            valid += 1;
            budget.progress.events += 1;
            first = first.min(row.time);
            last = last.max(row.time);
            let mut client = row.ip.map(|v| v.to_canonical());
            if client.is_some_and(|peer| opt.trusted_proxies.iter().any(|net| net.contains(&peer)))
            {
                client = parse::forwarded_client(row.forwarded, &opt.trusted_proxies);
                forwarded.execute(params![source, number, client.map(|ip| ip.to_string())])?;
            }
            for (counter, absent) in missing.iter_mut().zip([
                client.is_none(),
                row.host.is_none(),
                row.agent.is_none(),
                row.status.is_none(),
                row.bytes.is_none(),
                row.micros.is_none(),
            ]) {
                *counter += u64::from(absent);
            }
            // URL inventories normalize host case. Keep the path and query case-sensitive.
            let host = row.host.map(str::to_ascii_lowercase);
            let variant = row.query.map(|query| {
                variant_hash(
                    &salt,
                    host.as_deref().unwrap_or_default(),
                    row.target,
                    query,
                )
            });
            insert.execute(params![
                source,
                number,
                row.time,
                row.zone,
                host,
                row.target,
                row.status,
                row.agent,
                row.ip.map(|v| v.to_string()),
                row.bytes,
                row.micros,
                hash.as_slice(),
                variant.as_ref().map_or(&[][..], |v| v.as_slice()),
                if matches!(row.status, Some(301 | 302 | 303 | 307 | 308)) {
                    row.location
                } else {
                    None
                },
                row.upstream,
                row.unit,
                policy::grouped(
                    &opt.ignore_query_keys,
                    &salt,
                    host.as_deref().unwrap_or_default(),
                    row.target,
                    row.query
                ),
                row.referer.map(|v| policy.catalog.referral(v))
            ])?;
        }
    }
    ensure!(
        check.finalize().as_slice() == digest,
        "Log changed during import"
    );
    budget.check()?;
    ensure!(
        valid + excluded > 0,
        "No valid events in this file ({bad} malformed lines). Check the field mapping."
    );
    tx.execute(
        "UPDATE sources SET events=?,malformed=?,overlaps=?,missing_ip=?,missing_host=?,missing_agent=?,
         missing_status=?,missing_bytes=?,missing_duration=?,start_us=?,end_us=? WHERE id=?",
        params![valid,bad,overlap,missing[0],missing[1],missing[2],missing[3],missing[4],missing[5],
            (valid>0).then_some(first),(valid>0).then_some(last),source],
    )?;
    tx.execute(
        "INSERT INTO mappings VALUES(?,?,?,?)",
        params![
            source,
            decoder.kind.name(),
            decoder.mapping(),
            decoder.zone()
        ],
    )?;
    tx.execute(
        "INSERT INTO policies VALUES(?,?,?,?)",
        params![source, policy.id, policy.settings.to_string(), excluded],
    )?;
    if let Some(id) = matched {
        rotations::detect(&tx, source, budget)?;
        tx.execute(
            "INSERT OR IGNORE INTO rotations(source,previous,boundary,through) VALUES(?,?,0,0)",
            params![source, id],
        )?;
    }
    tx.commit()?;
    Ok(
        json!({"state":"imported","source":source,"kept":valid,"rejected":bad,"excluded":excluded,"policy":policy.id}),
    )
}

impl Project {
    fn import(
        &self,
        paths: &[PathBuf],
        opt: &Options,
        cancel: &AtomicBool,
        update: &dyn Fn(&Progress),
    ) -> Result<Value> {
        ensure!((1..=MAX_FILES).contains(&paths.len()), "Select 1–256 files");
        let format = opt.validate()?;
        let policy = policy::Policy::new(self, opt)?;
        let mut db = self.open(opt)?;
        let mut budget = Budget {
            cancel,
            options: opt,
            start: Instant::now(),
            last: Instant::now(),
            update,
            progress: Progress {
                files: paths.len(),
                events: db.query_row("SELECT coalesce(sum(events),0) FROM sources", [], |r| {
                    r.get(0)
                })?,
                ..Progress::default()
            },
        };
        let entries = inputs::expand(paths, &mut budget)?;
        budget.progress.files = entries.len();
        let outcomes: Vec<_> = entries
            .iter()
            .map(|e| json!({"state":if e.skip {"skipped"}else{"pending"}}))
            .collect();
        let mut report = json!({"storageMib":opt.storage_mib,"files":outcomes});
        db.execute(
            "UPDATE project SET state='incomplete',outcome=?",
            [report.to_string()],
        )?;
        let mut failure = None;
        let mut file_start = 0;
        for (i, path) in entries.iter().enumerate() {
            if path.skip {
                continue;
            }
            file_start = budget.progress.malformed;
            budget.progress.file = i + 1;
            update(&budget.progress);
            match import_file(&mut db, path, &policy, &format, &mut budget) {
                Ok(outcome) => report["files"][i] = outcome,
                Err(e) => {
                    report["files"][i]["state"] = json!("failed");
                    failure = Some(
                        if matches!(
                            e.downcast_ref::<rusqlite::Error>()
                                .and_then(|e| e.sqlite_error_code()),
                            Some(rusqlite::ErrorCode::DiskFull)
                        ) {
                            "Database storage budget or disk space exhausted".to_owned()
                        } else {
                            e.to_string()
                        },
                    );
                    break;
                }
            }
        }
        let state = if failure.is_none() {
            "complete"
        } else if cancel.load(Ordering::Relaxed) {
            "cancelled"
        } else {
            "incomplete"
        };
        report["duplicateFiles"] = json!(budget.progress.duplicates);
        report["decodedBytes"] = json!(budget.progress.decoded_bytes);
        if let Some(reason) = failure {
            report["reason"] = json!(reason);
            report["stoppedAtFile"] = json!(budget.progress.file);
            report["uncommittedMalformed"] = json!(budget.progress.malformed - file_start);
        }
        db.execute(
            "UPDATE project SET state=?,outcome=?",
            [state, &report.to_string()],
        )?;
        self.report(&db)
    }

    fn status(&self) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown log project");
        let db = Connection::open(&self.path)?;
        schema(&db)?;
        self.report(&db)
    }

    fn delete(self) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown log project");
        // Opening and reading recovers any SQLite hot journal before deletion.
        self.status()?;
        fs::remove_file(self.path)?;
        Ok(json!({"state":"deleted"}))
    }
}

#[cfg(test)]
mod tests;
