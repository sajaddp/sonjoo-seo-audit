//! Persistence for audit measurements, history and comparisons.
use crate::engine;
use crate::explorer::architecture::Architecture;
use crate::report_fields::ScoreMetadata;
pub(crate) use crate::report_fields::is_unmeasured_zero;
use crate::reports::Deferred;
use crate::reports::professional::{ExportInventory, ExportReport};
use crate::reports::url_detail::{self, Findings, Inventory, Request, Section};
use anyhow::{Result, anyhow, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use rusqlite::{Connection, MAIN_DB, OptionalExtension, params};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{self, BufReader, BufWriter, Read, Seek, Write},
    path::PathBuf,
};

mod archive;
mod comparison;
mod detail;
mod domains;
mod graph;

const LARGE_CRAWL_PAGES: u64 = 1_000;
const NATIVE_TEXT_LIMIT: usize = 8 * 1024 * 1024;
// The existing SQLite score columns are required integers. A value outside
// the score range preserves absent scores without rebuilding historical tables.
pub(crate) const UNAVAILABLE_SCORE: i64 = -1;

pub(crate) fn sqlite_uses_utf8(connection: &Connection) -> rusqlite::Result<bool> {
    connection.pragma_query_value(None, "encoding", |row| {
        Ok(row.get_ref(0)?.as_str()? == "UTF-8")
    })
}

/// SQLite's TEXT accessor validates the entire value. Incremental BLOB reads
/// bypass that check, so validate before passing inline text to a projection.
fn validate_utf8_and_rewind(
    reader: &mut (impl Read + Seek),
    cancelled: &dyn Fn() -> bool,
) -> io::Result<bool> {
    let mut buffer = [0; 8 * 1024];
    let mut tail = 0;
    loop {
        if cancelled() {
            return Err(io::Error::other("Inventory read cancelled."));
        }
        let length = reader.read(&mut buffer[tail..])?;
        if length == 0 {
            reader.rewind()?;
            return Ok(tail == 0);
        }
        let end = tail + length;
        match std::str::from_utf8(&buffer[..end]) {
            Ok(_) => tail = 0,
            Err(error) if error.error_len().is_none() => {
                let start = error.valid_up_to();
                tail = end - start;
                buffer.copy_within(start..end, 0);
            }
            Err(_) => {
                reader.rewind()?;
                return Ok(false);
            }
        }
    }
}

fn stored_score(score: i64) -> Option<i64> {
    (score != UNAVAILABLE_SCORE).then_some(score)
}

fn observed_history_score(row: &Value) -> Option<i64> {
    ScoreMetadata::observed_history(row)
}

pub(crate) fn has_comparable_score_scope(report: &Value) -> bool {
    ScoreMetadata::version(report).is_none_or(|version| version < 10)
        || (report["scoreReliability"]["state"] == "measured"
            && report["scoreReliability"]["notApplicablePages"] == 0)
}

pub(crate) fn has_comparable_history_score_scope(report: &Value) -> bool {
    // Automatic deltas and trends do not verify that bounded samples contain the same URLs.
    has_comparable_score_scope(report) && report["scoreReliability"]["crawlScopeLimited"] != true
}

// The historical comparison table requires a non-null integer. A score
// difference on the 0–100 scale cannot equal this sentinel.
const INCOMPARABLE_SCORE_DELTA: i64 = i64::MIN;

// Stable encodings for compact indexed rows. The archive retains the exact strings.
const SCORE_ROLES: [&str; 6] = [
    "measured",
    "diagnostic",
    "advisory",
    "not-applicable",
    "unmeasured",
    "unknown-applicability",
];

fn score_role_name(code: Option<u8>) -> Option<&'static str> {
    code.and_then(|code| SCORE_ROLES.get(usize::from(code)).copied())
}

fn enable_indexed_score_roles(connection: &mut Connection) -> rusqlite::Result<()> {
    let has_role = |connection: &Connection| {
        connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('audit_results') WHERE name='scoring_role')",
            [],
            |row| row.get::<_, bool>(0),
        )
    };
    if !has_role(connection)? {
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !has_role(&tx)? {
            tx.execute_batch("ALTER TABLE audit_results ADD COLUMN scoring_role INTEGER")?;
        }
        tx.commit()?;
    }
    Ok(())
}

fn index_audit_history(connection: &mut Connection) -> rusqlite::Result<()> {
    let indexed = |db: &Connection| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo('audits') WHERE name='started_utc')",
            [],
            |row| row.get::<_, bool>(0),
        )
    };
    if indexed(connection)? {
        return Ok(());
    }
    let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if !indexed(&tx)? {
        // Keep the original timestamp. Only the indexes store the fixed-width UTC key.
        // Shift whole seconds by the inverse offset and pad fractions separately:
        // SQLite date functions would round sub-millisecond timestamps.
        tx.execute_batch(
            "ALTER TABLE audits ADD COLUMN started_utc TEXT GENERATED ALWAYS AS (
                coalesce(CASE WHEN
                    (started_at GLOB '????-??-?? ??:??:??' OR substr(started_at,-1) IN ('Z','z')
                        OR started_at GLOB '*[+-]??:??')
                    AND date(substr(started_at,1,10),'+0 days')=substr(started_at,1,10)
                    AND substr(started_at,12,2)<'24'
                THEN strftime('%Y-%m-%dT%H:%M:%S', replace(substr(started_at,1,19),'t','T'),
                    CASE substr(started_at,-6,1)
                        WHEN '+' THEN '-' || substr(started_at,-5)
                        WHEN '-' THEN '+' || substr(started_at,-5)
                        ELSE '+00:00' END)
                || '.' || substr((CASE WHEN substr(started_at,20,1)='.'
                    THEN substr(started_at,21,length(started_at)-20-
                        CASE WHEN substr(started_at,-1) IN ('Z','z') THEN 1 ELSE 6 END)
                    ELSE '' END) || '000000000',1,9) || 'Z' END, '')
            ) VIRTUAL;
            DROP INDEX IF EXISTS idx_audits_started;
            DROP INDEX IF EXISTS idx_completed_domains;
            CREATE INDEX idx_audits_started ON audits(started_utc DESC,id DESC);
            CREATE INDEX idx_completed_domains ON audits(domain,started_utc DESC,id DESC)
                WHERE status='completed' AND source IS NOT 'validation';",
        )?;
    }
    tx.commit()
}

#[derive(Clone)]
pub struct Store {
    pub path: PathBuf,
}

pub(crate) struct ValidationRecord {
    pub(crate) index: crate::validation::Index,
    pub number: i64,
    pub exact: bool,
    pub source: Option<String>,
    pub engine_version: Option<String>,
    pub config: Option<Value>,
    pub report: Value,
}
pub fn home() -> PathBuf {
    std::env::var_os("SONJOO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
            PathBuf::from(home.unwrap_or_else(|| ".".into())).join(".sonjoo")
        })
}
pub fn id() -> String {
    format!(
        "{}-{}",
        jiff::Timestamp::now().strftime("%Y-%m-%d"),
        hex::encode(rand::random::<[u8; 3]>())
    )
}
impl Store {
    pub fn open() -> Result<Self> {
        Self::at(home().join("audits.db"))
    }
    pub fn at(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path.parent() {
            let existed = parent.exists();
            std::fs::create_dir_all(parent)?;
            #[cfg(unix)]
            if !existed {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        let s = Self { path };
        s.connection()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&s.path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(s)
    }
    pub(crate) fn connection(&self) -> Result<Connection> {
        let mut c = Connection::open(&self.path)?;
        c.busy_timeout(std::time::Duration::from_millis(500))?;
        c.create_collation("audit_time", |a, b| stored_time(a).cmp(&stored_time(b)))?;
        crate::resource::configure_database(&c)?;
        c.execute_batch(AUDIT_SCHEMA)?;
        c.execute_batch(crate::captures::SCHEMA)?;
        c.execute_batch(archive::SCHEMA)?;
        c.execute_batch(graph::SCHEMA)?;
        enable_indexed_score_roles(&mut c)?;
        index_audit_history(&mut c)?;
        c.execute_batch(crate::profiles::SCHEMA)?;
        crate::schedule::initialize(&mut c)?;
        Ok(c)
    }
    pub fn save(&self, result: &Value, source: &str) -> Result<String> {
        self.save_with(result, source, None, None)
    }
    pub fn save_with(
        &self,
        result: &Value,
        source: &str,
        project: Option<&str>,
        config: Option<&Value>,
    ) -> Result<String> {
        let id = id();
        self.save_record(&id, result, source, project, config)?;
        Ok(id)
    }
    pub fn save_spooled_with(
        &self,
        result: &engine::SpooledAudit,
        source: &str,
        project: Option<&str>,
        config: Option<&Value>,
    ) -> Result<String> {
        self.publish_spooled(result, source, project, config, |_, _| Ok(()))
    }

    pub(crate) fn publish_spooled(
        &self,
        result: &engine::SpooledAudit,
        source: &str,
        project: Option<&str>,
        config: Option<&Value>,
        on_save: impl FnOnce(&Connection, &str) -> Result<()>,
    ) -> Result<String> {
        let id = id();
        let mut connection = self.connection()?;
        let transaction = connection.transaction()?;
        insert_spooled_record(&transaction, &id, result, source, project, config)?;
        if let Some(snapshot) = &result.search_console {
            snapshot.insert(&transaction, &id)?;
        }
        on_save(&transaction, &id)?;
        transaction.commit()?;
        result.published()?;
        Ok(id)
    }
    fn save_record(
        &self,
        id: &str,
        result: &Value,
        source: &str,
        project: Option<&str>,
        config: Option<&Value>,
    ) -> Result<()> {
        let mut c = self.connection()?;
        let tx = c.transaction()?;
        insert_record(&tx, id, result, source, project, config)?;
        tx.commit()?;
        Ok(())
    }
    pub fn raw(&self, id: &str) -> Result<Value> {
        self.read_agent_report(id, Self::decode_report)
    }

    fn decode_report(reader: &mut dyn Read) -> Result<Value> {
        crate::resource::OwnedDocument::default().decode(reader)
    }

    pub(crate) fn audit_run_snapshot(&self, id: &str) -> Result<Option<(String, Value)>> {
        let connection = self.connection()?;
        let record = connection
            .query_row(
                "SELECT start_url,run_json FROM audits WHERE audit_id=?1",
                [id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
            )
            .optional()?;
        record
            .map(|(url, run)| {
                Ok((
                    url,
                    run.as_deref()
                        .map(serde_json::from_str)
                        .transpose()?
                        .unwrap_or(Value::Null),
                ))
            })
            .transpose()
    }

    pub(crate) fn validation_record(&self, id: &str) -> Result<Option<ValidationRecord>> {
        let connection = self.connection()?;
        let snapshot = connection.unchecked_transaction()?;
        let record = snapshot
            .query_row(
                "SELECT a.id, COALESCE(json_extract(a.extras_json,'$._rulePageRows') = 1, 0),
                 a.source, a.engine_version, a.config_json,a.start_url,a.run_json
             FROM audits a JOIN native_audits n USING(audit_id) WHERE a.audit_id=?1",
                [id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((number, exact, source, engine_version, config, url, run)) = record else {
            return Ok(None);
        };
        let index = crate::validation::Index::new()?;
        let mut report = Self::read_native(&snapshot, id, |reader| index.read(reader))?;
        report["url"] = Value::String(url);
        report["run"] = serde_json::from_str(run.as_deref().unwrap_or("null"))?;
        if report["coverage"]["pages"].is_null() {
            let mut stmt = snapshot.prepare(
                "SELECT url FROM native_covered_pages WHERE audit_id=?1 ORDER BY ordinal",
            )?;
            let mut rows = stmt.query([id])?;
            while let Some(row) = rows.next()? {
                index.cover(0, row.get_ref(0)?.as_str()?)?;
                if !report["coverage"]["pages"].is_array() {
                    report["coverage"]["pages"] = json!([]);
                }
            }
        }
        if let Some((count, _)) = graph::counts(&snapshot, id)? {
            let mut query = snapshot.prepare(
                "SELECT url,data -> '$.finalUrl',data -> '$.status',data -> '$.finalStatus'
                 FROM native_crawl_rows WHERE audit_id=?1 ORDER BY url",
            )?;
            let mut cursor = query.query([id])?;
            let mut rows = 0;
            while let Some(row) = cursor.next()? {
                let field = |i: usize| -> Result<Value> {
                    Ok(row
                        .get_ref(i)?
                        .as_str_or_null()?
                        .map(serde_json::from_str)
                        .transpose()?
                        .unwrap_or(Value::Null))
                };
                let item = json!({"url":row.get_ref(0)?.as_str()?,"finalUrl":field(1)?,
                    "status":field(2)?,"finalStatus":field(3)?});
                index.document(0, &item)?;
                rows += 1;
            }
            ensure!(rows == count, "Incomplete validation inventory");
            report["extras"]["crawlIndex"]["rows"] = json!([]);
        }
        if exact && report["coverage"].is_object() {
            report["coverage"]["detail"] = json!("per-page");
        }
        Ok(Some(ValidationRecord {
            index,
            number,
            exact,
            source,
            engine_version,
            config: config.map(|raw| serde_json::from_str(&raw)).transpose()?,
            report,
        }))
    }

    pub(crate) fn validation_evidence(
        &self,
        id: i64,
        rules: &[&str],
        url: Option<&str>,
        visit: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            !rules.is_empty() || url.is_some(),
            "A validation target is required"
        );
        let connection = self.connection()?;
        let mut query = String::from(
            "SELECT rule_id,rule_name,page_url,status,score,substr(message,1,700),weight,reason,advisory,
                json_object('uncheckedCount',details_json -> '$.uncheckedCount',
                  'uncheckedTargets',CASE json_type(details_json,'$.uncheckedTargets') WHEN 'array' THEN json_array_length(details_json,'$.uncheckedTargets') ELSE details_json -> '$.uncheckedTargets' END,
                  'notCrawledCount',details_json -> '$.notCrawledCount',
                  'skippedSitemaps',CASE json_type(details_json,'$.skippedSitemaps') WHEN 'array' THEN json_array_length(details_json,'$.skippedSitemaps') ELSE details_json -> '$.skippedSitemaps' END,
                  'unmeasuredCount',details_json -> '$.unmeasuredCount',
                  'couldNotVerifyCount',details_json -> '$.couldNotVerifyCount',
                  'notChecked',CASE json_type(details_json,'$.notChecked') WHEN 'array' THEN json_array_length(details_json,'$.notChecked') ELSE details_json -> '$.notChecked' END,
                  'timedOutCount',details_json -> '$.timedOutCount',
                  'sizeUnknown',CASE json_type(details_json,'$.sizeUnknown') WHEN 'array' THEN json_array_length(details_json,'$.sizeUnknown') ELSE details_json -> '$.sizeUnknown' END,
                  'reason',details_json -> '$.reason',
                  'viewportFound',details_json -> '$.viewportFound',
                  'widthValue',substr(json_extract(details_json,'$.widthValue'),1,80),
                  'canonicalFound',details_json -> '$.canonicalFound',
                  'path',CASE WHEN rule_id='crawl-canonical-chain' AND status='pass'
                         THEN json_array_length(details_json,'$.path') END,
                  'count',details_json -> '$.count',
                  'hasHreflang',details_json -> '$.hasHreflang',
                  'hasCanonical',details_json -> '$.hasCanonical',
                  'hasLang',details_json -> '$.hasLang',
                  'hasSelfReference',details_json -> '$.hasSelfReference',
                  'uncheckedCanonicalUrls',json_array_length(details_json,'$.uncheckedCanonicalUrls'),
                  'unavailableReturnUrls',json_array_length(details_json,'$.unavailableReturnUrls'),
                  'timeoutUrls',json_array_length(details_json,'$.timeoutUrls')), scoring_role
             FROM audit_results WHERE audit_id=?1",
        );
        let mut args = vec![rusqlite::types::Value::Integer(id)];
        match rules {
            [] => {}
            [rule] => {
                query.push_str(" AND rule_id=?");
                args.push(rusqlite::types::Value::Text((*rule).into()));
            }
            _ => {
                query.push_str(" AND rule_id IN (SELECT value FROM json_each(?))");
                args.push(rusqlite::types::Value::Text(serde_json::to_string(rules)?));
            }
        }
        if let Some(url) = url {
            query.push_str(" AND page_url_hash=? AND page_url=?");
            let hash = hex::encode(Sha256::digest(url.as_bytes()));
            args.push(rusqlite::types::Value::Text(hash[..16].into()));
            args.push(rusqlite::types::Value::Text(url.into()));
        }
        query.push_str(" ORDER BY id");
        let mut statement = connection.prepare(&query)?;
        let mut rows = statement.query(rusqlite::params_from_iter(args))?;

        while let Some(row) = rows.next()? {
            let mut details: Value = serde_json::from_str(row.get_ref(9)?.as_str()?)?;
            details["pageUrl"] = json!(row.get_ref(2)?.as_str()?);
            let mut finding = json!({
                "ruleId":row.get_ref(0)?.as_str()?, "ruleName":row.get_ref(1)?.as_str()?,
                "status":row.get_ref(3)?.as_str()?, "score":stored_score(row.get(4)?),
                "message":row.get_ref(5)?.as_str()?, "weight":row.get::<_, Option<i64>>(6)?,
                "reason":row.get_ref(7)?.as_str_or_null()?, "advisory":row.get::<_, Option<i64>>(8)? == Some(1),
                "details":details,
            });
            if let Some(role) = score_role_name(row.get(10)?) {
                finding["scoringRole"] = json!(role);
            }
            visit(&finding)?;
        }
        Ok(())
    }

    pub(crate) fn validations_for(&self, id: &str) -> Result<Option<Vec<Value>>> {
        let connection = self.connection()?;
        if !connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM audits WHERE audit_id=?1)",
            [id],
            |row| row.get::<_, bool>(0),
        )? {
            return Ok(None);
        }
        let mut statement = connection.prepare(
            "SELECT audit_id,completed_at,json_extract(extras_json,'$.fixValidation.status') FROM audits
             WHERE source='validation' AND json_extract(extras_json,'$.fixValidation.baselineAuditId')=?1
             ORDER BY completed_at COLLATE audit_time DESC,id DESC LIMIT 10",
        )?;
        let rows = statement.query_map([id], |row| Ok(json!({"auditId":row.get::<_,String>(0)?,
            "completedAt":row.get::<_, Option<String>>(1)?.map(|date| iso(&date)), "status":row.get::<_,Option<String>>(2)?})))?;
        Ok(Some(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    }

    /// Read a saved report without materializing all of its evidence.
    pub fn agent_summary(&self, id: &str) -> Result<Value> {
        self.read_agent_report(id, |reader| crate::reports::agent::read_summary(reader))
    }

    /// Read evidence for one rule in a saved report.
    pub fn agent_evidence(
        &self,
        id: &str,
        filter: crate::reports::agent::EvidenceFilter<'_>,
    ) -> Result<Value> {
        let result = self.rule_pages(id, filter, 0, Some(crate::reports::agent::EVIDENCE_BYTES))?;
        Ok(crate::reports::agent::limit_evidence(
            result,
            crate::reports::agent::EVIDENCE_BYTES,
            0,
        ))
    }

    pub(crate) fn read_agent_report<T>(
        &self,
        id: &str,
        read: impl FnOnce(&mut dyn Read) -> Result<T>,
    ) -> Result<T> {
        let connection = self.connection()?;
        let snapshot = connection.unchecked_transaction()?;
        Self::read_snapshot(&snapshot, id, read)
    }

    // Metadata and report bytes must see the same
    // committed version even if another connection deletes the audit.
    fn read_snapshot<T>(
        snapshot: &rusqlite::Transaction<'_>,
        id: &str,
        read: impl FnOnce(&mut dyn Read) -> Result<T>,
    ) -> Result<T> {
        if let Some(archive) = archive::Reader::open(snapshot, id)? {
            return read(&mut BufReader::new(GzDecoder::new(archive)));
        }
        Self::read_native(snapshot, id, read)
    }

    fn read_native<T>(
        connection: &Connection,
        id: &str,
        read: impl FnOnce(&mut dyn Read) -> Result<T>,
    ) -> Result<T> {
        Self::read_native_until(connection, id, &|| false, read)
    }

    fn read_native_until<T>(
        connection: &Connection,
        id: &str,
        cancelled: &dyn Fn() -> bool,
        read: impl FnOnce(&mut dyn Read) -> Result<T>,
    ) -> Result<T> {
        let (rowid, is_text): (i64, bool) = connection.query_row(
            "SELECT rowid, typeof(result) = 'text' FROM native_audits WHERE audit_id=?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        ensure!(is_text, "Expected a stored text report");
        let mut text = connection.blob_open(MAIN_DB, "native_audits", "result", rowid, true)?;
        if sqlite_uses_utf8(connection)? {
            ensure!(
                validate_utf8_and_rewind(&mut text, cancelled)?,
                "Invalid UTF-8 in stored report"
            );
            return read(&mut BufReader::new(text));
        }
        // A TEXT query would convert the entire UTF-16 report in SQLite.
        // Validate and transcode across chunk boundaries before publishing.
        let encoding: String = connection.pragma_query_value(None, "encoding", |row| row.get(0))?;
        let decode = match encoding.as_str() {
            "UTF-16be" => u16::from_be_bytes,
            "UTF-16le" => u16::from_le_bytes,
            _ => anyhow::bail!("Unsupported report encoding"),
        };
        let mut out = BufWriter::new(tempfile::tempfile()?);
        let mut remaining = text.len();
        ensure!(remaining.is_multiple_of(2), "Truncated UTF-16 report");
        let mut buf = [0; 8192];
        let mut units = Vec::with_capacity(buf.len() / 2 + 1);
        while remaining > 0 {
            ensure!(!cancelled(), "Inventory read cancelled.");
            let n = remaining.min(buf.len());
            text.read_exact(&mut buf[..n])?;
            remaining -= n;
            units.extend(buf[..n].as_chunks::<2>().0.iter().copied().map(decode));
            let carry = remaining > 0 && matches!(units.last(), Some(0xd800..=0xdbff));
            let end = units.len() - usize::from(carry);
            out.write_all(String::from_utf16(&units[..end])?.as_bytes())?;
            units.drain(..end);
        }
        out.rewind()?;
        read(&mut BufReader::new(out.into_inner()?))
    }

    pub(crate) fn check_report_history(&self, id: &str) -> Result<()> {
        audit_history_row(&self.connection()?, id)?;
        Ok(())
    }

    /// Project a saved report without copying the compressed payload or materializing its rules.
    pub(crate) fn professional_report(
        &self,
        id: &str,
        rule: Option<&str>,
        inventory: ExportInventory<'_>,
    ) -> Result<ExportReport> {
        self.read_agent_report(id, |reader| ExportReport::read(reader, rule, inventory))
    }

    pub(crate) fn rule_pages(
        &self,
        id: &str,
        filter: crate::reports::agent::EvidenceFilter<'_>,
        offset: usize,
        bytes: Option<usize>,
    ) -> Result<Value> {
        let budget = crate::resource::MemoryBudget::reader();
        crate::reports::owned_pages(budget, bytes, |visit| {
            self.visit_rule_pages(id, &filter, offset, visit).map(Some)
        })?
        .ok_or_else(|| anyhow!("Missing audit evidence"))
    }
    #[cfg(test)]
    pub(crate) fn indexed_rule_pages(
        &self,
        id: &str,
        rule: &str,
        status: Option<&str>,
        url: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Option<Value>> {
        let filter = crate::reports::agent::EvidenceFilter {
            rule,
            status,
            url,
            limit,
        };
        let budget = crate::resource::MemoryBudget::reader();
        crate::reports::owned_pages(budget, None, |visit| {
            self.indexed_pages(id, &filter, offset, visit)
        })
    }
    // Only read compact keys for the requested rule, never the full evidence blobs.
    pub(crate) fn visit_reach(
        &self,
        id: &str,
        rule: &str,
        visit: &mut dyn FnMut(&str, bool) -> Result<()>,
    ) -> Result<bool> {
        let mut db = self.connection()?;
        let tx = db.transaction()?;
        let Some(key) = tx
            .query_row(
                "SELECT id FROM audits WHERE audit_id=?1 AND extras_json ->> '$._rulePageRows'=1",
                [id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(false);
        };
        let mut stmt=tx.prepare("SELECT page_url,status!='pass' FROM audit_results
            WHERE audit_id=?1 AND rule_id=?2 AND status IN ('pass','fail','warn')
            AND (scoring_role IN (0,1,2) OR (scoring_role IS NULL AND (weight IS NOT 0 OR advisory=1)))")?;
        let mut rows = stmt.query(params![key, rule])?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?, row.get(1)?)?;
        }
        Ok(true)
    }

    pub(crate) fn visit_rule_pages(
        &self,
        id: &str,
        filter: &crate::reports::agent::EvidenceFilter<'_>,
        offset: usize,
        mut visit: impl FnMut(crate::peers::Finding<'_>) -> Result<()>,
    ) -> Result<usize> {
        if let Some(total) = self.indexed_pages(id, filter, offset, &mut visit)? {
            return Ok(total);
        }
        self.read_agent_report(id, |reader| {
            crate::reports::visit_rule_pages(
                crate::reports::RuleSource::Archive(reader),
                *filter,
                offset,
                visit,
            )
        })
    }

    fn indexed_pages(
        &self,
        audit_id: &str,
        query: &crate::reports::agent::EvidenceFilter<'_>,
        offset: usize,
        mut visit: impl FnMut(crate::peers::Finding<'_>) -> Result<()>,
    ) -> Result<Option<usize>> {
        let crate::reports::agent::EvidenceFilter {
            rule: rule_id,
            status,
            url,
            limit,
        } = *query;
        let limit = i64::try_from(limit)?;
        let offset = i64::try_from(offset)?;
        let mut c = self.connection()?;
        let tx = c.transaction()?;
        let Some(id) = tx
            .query_row(
                "SELECT a.id FROM audits a JOIN native_audits n USING(audit_id)
                 WHERE a.audit_id=?1 AND json_extract(a.extras_json,'$._rulePageRows')=1",
                [audit_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let mut filter = String::from(if url.is_some() {
            "FROM audit_results INDEXED BY idx_results_page WHERE audit_id=? AND rule_id=?"
        } else {
            "FROM audit_results WHERE audit_id=? AND rule_id=?"
        });
        let mut args = vec![
            rusqlite::types::Value::Integer(id),
            rusqlite::types::Value::Text(rule_id.into()),
        ];
        match status {
            Some("issues") => {
                filter.push_str(" AND status IN ('fail','warn') AND advisory IS NULL")
            }
            Some(status) => {
                filter.push_str(" AND status=?");
                args.push(rusqlite::types::Value::Text(status.into()));
            }
            None => {}
        }
        if let Some(url) = url {
            let hash = hex::encode(Sha256::digest(url.as_bytes()));
            filter.push_str(" AND page_url_hash=? AND page_url=?");
            args.push(rusqlite::types::Value::Text(hash[..16].into()));
            args.push(rusqlite::types::Value::Text(url.into()));
        }
        let total: usize = tx.query_row(
            &format!("SELECT COUNT(*) {filter}"),
            rusqlite::params_from_iter(&args),
            |row| row.get(0),
        )?;
        let mut statement = tx.prepare(&format!(
            "SELECT page_url,status,score,message,details_json,advisory,reason,scoring_role {filter}
             ORDER BY id LIMIT ? OFFSET ?"
        ))?;
        args.extend([
            rusqlite::types::Value::Integer(limit),
            rusqlite::types::Value::Integer(offset),
        ]);
        let mut rows = statement.query(rusqlite::params_from_iter(&args))?;
        let budget = crate::resource::MemoryBudget::reader();
        let mut lease = budget.acquire("saved rule reader", 0)?;
        while let Some(row) = rows.next()? {
            let raw = row.get_ref(4)?.as_str()?;
            lease.cover_json(raw.as_bytes())?;
            let status: String = row.get(1)?;
            let details: Value = serde_json::from_str(raw)?;
            let mut page = json!({
                "pageUrl":row.get::<_, String>(0)?, "status":status, "score":stored_score(row.get(2)?),
                "message":row.get::<_, String>(3)?, "details":details,
                "advisory":row.get::<_, Option<i64>>(5)? == Some(1), "notMeasured":status == "not-measured"
            });
            let role = score_role_name(row.get(7)?);
            if let Some(role) = role {
                page["scoringRole"] = json!(role);
            }
            if (role.is_some() || matches!(rule_id.split_once('-'), Some(("eeat" | "geo", _))))
                && let Some(reason) = row.get_ref(6)?.as_str_or_null()?
            {
                page["reason"] = json!(reason);
            }
            visit(crate::peers::Finding(
                &page,
                crate::peers::Lists::Saved(&tx, id),
            ))?;
        }
        Ok(Some(total))
    }
    pub(crate) fn inventory_source(
        &self,
        id: &str,
        links: bool,
    ) -> Result<Option<crate::explorer::Source<'static>>> {
        self.inventory_source_until(id, links, &|| false)
    }

    pub(crate) fn inventory_source_until(
        &self,
        id: &str,
        links: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<crate::explorer::Source<'static>>> {
        let db = self.connection()?;
        db.execute_batch("BEGIN")?;
        Self::inventory_snapshot(db, id, links, cancelled)
    }

    pub(crate) fn inventory_snapshot(
        db: Connection,
        id: &str,
        links: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<crate::explorer::Source<'static>>> {
        use crate::explorer::{Source, SourceRows};
        if let Some(counts) = graph::counts(&db, id)? {
            let (header,run):(String,Option<String>)=db.query_row(
                "SELECT result -> '$.extras.crawlIndex', result -> '$.run' FROM native_audits WHERE audit_id=?1",[id],
                |r|Ok((r.get(0)?,r.get(1)?)))?;
            return Ok(Some(Source {
                header: serde_json::from_str(&header)?,
                run: serde_json::from_str(run.as_deref().unwrap_or("null"))?,
                rows: SourceRows::Indexed {
                    db,
                    id: id.into(),
                    counts,
                },
            }));
        }
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM native_audits WHERE audit_id=?1)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(None);
        }
        Self::read_native_until(&db, id, cancelled, |reader| {
            Source::archived(reader, links, cancelled)
        })
    }

    pub(crate) fn has_native_audit(&self, id: &str) -> Result<bool> {
        Ok(self.connection()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM native_audits WHERE audit_id=?1)",
            [id],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn crawl_architecture(&self, id: &str) -> Result<Option<Architecture>> {
        // Keep the graph, indexed findings and archive chunks on one version.
        let mut db = self.connection()?;
        let connection = db.transaction()?;
        if graph::counts(&connection, id)?.is_some() {
            let archive = archive::Reader::open(&connection, id)?
                .ok_or_else(|| anyhow!("Missing crawl archive"))?;
            return Architecture::read(BufReader::new(GzDecoder::new(archive)));
        }
        let Some(indexed) = connection
            .query_row(
                "SELECT CASE WHEN json_extract(a.extras_json,'$._rulePageRows') = 1 THEN a.id END
             FROM native_audits n LEFT JOIN audits a USING(audit_id) WHERE n.audit_id=?1",
                [id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let Some(indexed) = indexed else {
            return Self::read_snapshot(&connection, id, |reader| Architecture::read(reader));
        };
        let (graph, aggregate) =
            Self::read_native(&connection, id, |reader| Architecture::read_indexed(reader))?;
        let Some(mut graph) = graph else {
            return Ok(None);
        };
        if !aggregate {
            let mut query = connection.prepare(
                "SELECT page_url, details_json FROM audit_results
                 WHERE audit_id=?1 AND rule_id='links-broken-internal' AND status='fail'
                   AND COALESCE(advisory, 0)=0 AND details_json IS NOT NULL",
            )?;
            let mut findings = query.query([indexed])?;
            while let Some(row) = findings.next()? {
                graph
                    .apply_indexed_link_row(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?)?;
            }
        }
        Ok(Some(graph))
    }

    pub(crate) fn crawl_url_detail(
        &self,
        id: &str,
        request: Request<'_>,
    ) -> Result<(Inventory, Findings)> {
        let mut connection = self.connection()?;
        let snapshot = connection.transaction()?;
        let inventory = crawl_url_inventory(&snapshot, id, request)?;
        let findings = if inventory.row.is_none() || !request.wants(Section::Findings) {
            Findings::default()
        } else {
            Self::url_findings(&snapshot, id, request)?
        };
        Ok((inventory, findings))
    }

    fn url_findings(
        snapshot: &rusqlite::Transaction<'_>,
        id: &str,
        request: Request<'_>,
    ) -> Result<Findings> {
        if let Some(findings) = indexed_url_findings(snapshot, id, request)? {
            return Ok(findings);
        }
        let findings = Self::read_snapshot(snapshot, id, |reader| {
            Ok(url_detail::read(reader, request, false)?.findings)
        })?;
        match findings.next_page(request) {
            Some(window) => Self::read_snapshot(snapshot, id, |reader| {
                url_detail::read_page(reader, request, window)
            }),
            None => Ok(findings),
        }
    }

    pub fn list(&self, domain: Option<&str>, limit: usize, offset: usize) -> Result<Vec<Value>> {
        self.list_filtered(domain, None, None, limit, offset)
    }
    pub fn list_filtered(
        &self,
        domain: Option<&str>,
        project: Option<&str>,
        since: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Value>> {
        self.list_query(domain, project, since, (None, true), limit, offset)
    }
    pub fn list_with_status(
        &self,
        domain: Option<&str>,
        status: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Value>> {
        self.list_query(domain, None, None, (status, true), limit, offset)
    }
    pub fn list_ordinary(
        &self,
        domain: Option<&str>,
        status: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Value>> {
        self.list_query(domain, None, None, (status, false), limit, offset)
    }
    fn list_query(
        &self,
        domain: Option<&str>,
        project: Option<&str>,
        since: Option<&str>,
        filters: (Option<&str>, bool),
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Value>> {
        let c = self.connection()?;
        let (status, include_validation) = filters;
        let since = since
            .map(|value| {
                engine::parse_timestamp(value)
                    .or_else(|| engine::parse_timestamp(&format!("{value}T00:00:00Z")))
                    .map(|t| format!("{t:.9}"))
                    .ok_or_else(|| anyhow!("Invalid date: {value}"))
            })
            .transpose()?;
        let mut q = c.prepare(&format!(
            "{AUDIT_HISTORY_SELECT}, {AUDIT_HISTORY_BOUNDS}, EXISTS(SELECT 1 FROM capture_sets WHERE audit=audits.audit_id) FROM audits
             WHERE (?1 IS NULL OR domain=?1) AND (?2 IS NULL OR project_name=?2)
             AND started_utc>=coalesce(?3,'') AND (?4 IS NULL OR status=?4)
             AND (?7 OR source IS NOT 'validation')
             ORDER BY started_utc DESC,id DESC LIMIT ?5 OFFSET ?6"
        ))?;
        let rows = q.query_map(
            params![
                domain,
                project,
                since,
                status,
                limit.min(i64::MAX as usize) as i64,
                offset.min(i64::MAX as usize) as i64,
                include_validation
            ],
            |row| {
                let mut value = history_row(row)?;
                if row.get::<_, bool>(22)? {
                    value["hasCaptures"] = json!(true);
                }
                Ok(value)
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn delete(&self, id: &str) -> Result<bool> {
        let mut c = self.connection()?;
        let tx = c.transaction()?;
        let a = tx.execute("DELETE FROM audits WHERE audit_id=?1", [id])?;
        tx.commit()?;
        Ok(a > 0)
    }
    /// The empty URL holds the site checklist. Each page has its own target phrase.
    pub(crate) fn project_notes(&self, domain: &str, url: &str, input: &Value) -> Result<Value> {
        let db = self.connection()?;
        // Never persist query parameters just to associate a target with its page.
        let url_hash = hex::encode(Sha256::digest(url.as_bytes()));
        if let Some(data) = input.get("data") {
            let revision = input["revision"]
                .as_i64()
                .ok_or_else(|| anyhow!("Missing revision"))?;
            if !url.is_empty() && data == "" && revision == 0 {
                return Ok(json!({"revision":0}));
            }
            let body = serde_json::to_string(data)?;
            ensure!(body.len() <= 512 * 1024, "Project notes exceed 512 KiB.");
            let changed = if revision == 0 {
                db.execute("INSERT INTO project_notes VALUES(?1,?2,?3,1) ON CONFLICT(domain,url_hash) DO NOTHING", params![domain,url_hash,body])?
            } else {
                db.execute("UPDATE project_notes SET data=?3, revision=revision+1 WHERE domain=?1 AND url_hash=?2 AND revision=?4", params![domain,url_hash,body,revision])?
            };
            ensure!(
                changed == 1,
                "Notes changed elsewhere. Reload before saving."
            );
            return Ok(json!({"revision":revision+1}));
        }
        let stored: Option<(String, i64)> = db
            .query_row(
                "SELECT data,revision FROM project_notes WHERE domain=?1 AND url_hash=?2",
                params![domain, url_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match stored {
            Some((body, revision)) => {
                Ok(json!({"revision":revision,"data":serde_json::from_str::<Value>(&body)?}))
            }
            None => Ok(json!({"revision":0,"data":null})),
        }
    }

    pub(crate) fn clear(&self) -> Result<()> {
        let mut connection = self.connection()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        transaction.execute_batch(
            "DELETE FROM project_notes;
             DELETE FROM crawl_schedule_runs;
             DELETE FROM crawl_schedules;
             DELETE FROM audit_comparisons;
             DELETE FROM audits;
             DELETE FROM mcp_runs;
             DELETE FROM native_audits;",
        )?;
        transaction.commit()?;
        Ok(())
    }
    /// Check existing history without initializing or migrating it.
    pub fn inspect_history(&self, verbose: bool) -> Result<Option<Value>> {
        use rusqlite::OpenFlags;
        let path = self.path.canonicalize()?;
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
        // SQLite can create WAL sidecars even on a read-only open. Use the
        // checkpointed file only when no journal exists. A live WAL needs
        // normal locking and its existing shared memory index.
        let sidecar = |suffix: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name).try_exists()
        };
        ensure!(
            !sidecar("-journal")?,
            "History has a rollback journal. Retry after recovery."
        );
        let mut connection = if sidecar("-wal")? {
            ensure!(
                sidecar("-shm")?,
                "History needs WAL recovery. Open Sonjoo and retry."
            );
            Connection::open_with_flags(&path, flags)?
        } else {
            let mut uri =
                url::Url::from_file_path(&path).map_err(|_| anyhow!("Invalid database path"))?;
            uri.set_query(Some("immutable=1"));
            Connection::open_with_flags(uri.as_str(), flags | OpenFlags::SQLITE_OPEN_URI)?
        };
        connection.create_collation("audit_time", |a, b| stored_time(a).cmp(&stored_time(b)))?;
        connection.prepare("SELECT 1 FROM audits LIMIT 1")?;
        verbose
            .then(|| self.history_stats(&mut connection))
            .transpose()
    }
    pub fn stats(&self) -> Result<Value> {
        self.history_stats(&mut self.connection()?)
    }
    fn history_stats(&self, connection: &mut Connection) -> Result<Value> {
        let c = connection.transaction()?;
        let mut out = json!({"path":self.path});
        for table in [
            "audits",
            "audit_categories",
            "audit_results",
            "audit_comparisons",
        ] {
            out[table] = json!(
                c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))?
            );
        }
        out["dbSizeBytes"] = json!(
            c.query_row("PRAGMA page_count", [], |r| r.get::<_, i64>(0))?
                * c.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))?
        );
        Ok(out)
    }
    pub fn detail(&self, id: &str) -> Result<Value> {
        let connection = self.connection()?;
        Self::project_detail(&connection.unchecked_transaction()?, id, None)
    }
    pub fn report(&self, id: &str) -> Result<Value> {
        let connection = self.connection()?;
        let snapshot = connection.unchecked_transaction()?;
        let mut meta = audit_history_row(&snapshot, id)?;
        let raw = Self::read_snapshot(&snapshot, id, Self::decode_report)?;
        meta["totalRules"] = json!(finding_count(&raw));
        meta["run"] = raw["run"].clone();
        Ok(audit_data(raw, meta, false))
    }

    /// Render a saved text report by scanning its recorded page results.
    pub fn text_report(&self, id: &str, format: &str, max_findings: usize) -> Result<String> {
        let mut out = Vec::new();
        self.write_text_report(id, format, max_findings, &mut out)?;
        Ok(String::from_utf8(out)?)
    }
    pub fn write_text_report(
        &self,
        id: &str,
        format: &str,
        max_findings: usize,
        out: &mut dyn Write,
    ) -> Result<()> {
        self.check_report_history(id)?;
        self.read_agent_report(id, |reader| {
            crate::reports::write_archived_text_report(reader, format, max_findings, out)
        })
    }

    /// Prepare a large saved JSON report on disk, keeping its findings out of memory.
    /// Never retry a failed archive read or scratch write by loading the full report.
    pub fn spool_json_report(&self, id: &str) -> Result<Option<(File, u64)>> {
        let mut file = tempfile::tempfile()?;
        {
            let mut writer = BufWriter::with_capacity(64 * 1024, &mut file);
            self.write_streamed_json_report(id, &mut writer)?;
            writer.flush()?;
        }
        let length = file.stream_position()?;
        file.rewind()?;
        Ok(Some((file, length)))
    }

    /// Prepare a saved JSON download as gzip, using only compressed scratch data.
    pub fn spool_gzip_json_report(&self, id: &str, newline: bool) -> Result<(File, u64)> {
        let mut file = tempfile::tempfile()?;
        crate::reports::write_gzip_json(&mut file, |writer| {
            self.write_streamed_json_report(id, &mut *writer)?;
            if newline {
                writeln!(writer)?;
            }
            Ok(())
        })?;
        let length = file.stream_position()?;
        file.rewind()?;
        Ok((file, length))
    }

    fn write_streamed_json_report(&self, id: &str, writer: impl Write) -> Result<()> {
        let connection = self.connection()?;
        let snapshot = connection.unchecked_transaction()?;
        let mut meta = audit_history_row(&snapshot, id)?;
        let write = |reader: &mut dyn Read| {
            crate::reports::download::write(reader, writer, |header, count, selected| {
                meta["totalRules"] = json!(count);
                meta["run"] = header["run"].clone();
                let rule_metadata = selected_rule_metadata(|id| selected.contains(id));
                Map::from_iter([
                    ("audit".into(), meta),
                    ("ruleMetadata".into(), Value::Object(rule_metadata)),
                    ("categoryWeights".into(), json!(category_weights(header))),
                ])
            })
        };
        if let Some(archive) = archive::Reader::open(&snapshot, id)? {
            write(&mut BufReader::with_capacity(
                64 * 1024,
                GzDecoder::new(archive),
            ))?;
        } else {
            Self::read_native(&snapshot, id, write)?;
        }
        Ok(())
    }

    pub(crate) fn write_detail(&self, id: &str, out: &mut dyn Write) -> Result<()> {
        let connection = self.connection()?;
        let snapshot = connection.unchecked_transaction()?;
        if archive::write_dashboard(&snapshot, id, out)? {
            return Ok(());
        }
        let mut fields = Deferred::new()?;
        let detail = Self::prepare_dashboard(snapshot, id, &mut fields)?;
        fields.write(&detail, out)
    }

    pub(crate) fn dashboard_priorities(&self, id: &str) -> Result<Value> {
        let connection = self.connection()?;
        let snapshot = connection.unchecked_transaction()?;
        audit_history_row(&snapshot, id)?;
        if let Some(json) = archive::priorities(&snapshot, id)? {
            return Ok(serde_json::from_str(&json)?);
        }
        if archive::Reader::open(&snapshot, id)?.is_none() {
            return Self::read_snapshot(&snapshot, id, crate::reports::agent::read_priorities);
        }
        let detail = Self::prepare_dashboard(snapshot, id, &mut Deferred::new()?)?;
        Ok(crate::reports::agent::priorities(
            &detail["result"]["reportSummary"],
        ))
    }

    // Older archives pay for one scan, whichever view the user opens first.
    // Publish in the same snapshot so a concurrent delete cannot repopulate it.
    fn prepare_dashboard(
        snapshot: rusqlite::Transaction<'_>,
        id: &str,
        fields: &mut Deferred,
    ) -> Result<Value> {
        let detail = Self::project_detail(&snapshot, id, Some(fields))?;
        if archive::Reader::open(&snapshot, id)?.is_some()
            && archive::priorities(&snapshot, id)?.is_none()
        {
            let saved =
                archive::save_dashboard(&snapshot, id, &detail["result"]["reportSummary"], |out| {
                    fields.write(&detail, out)
                })
                .and_then(|_| Ok(snapshot.commit()?));
            // Reading an existing audit must still work when the optional index
            // cannot be saved (e.g. another writer changed the snapshot).
            if let Err(error) = saved {
                eprintln!("Could not cache the saved audit view: {error}");
            }
        }
        Ok(detail)
    }

    fn project_detail(
        snapshot: &rusqlite::Transaction<'_>,
        id: &str,
        fields: Option<&mut Deferred>,
    ) -> Result<Value> {
        let meta = audit_history_row(snapshot, id)?;
        let projected = Self::read_snapshot(snapshot, id, |reader| {
            detail::read_with_fields(reader, detail::Projection::Dashboard, None, fields)
        })?;
        Ok(dashboard_detail(projected, meta))
    }
    pub fn trend(&self, domain: &str, limit: usize) -> Result<Vec<Value>> {
        let mut out = self
            .list_ordinary(Some(domain), Some("completed"), limit, 0)?
            .into_iter()
            .map(|row| {
                let mut point = json!({"auditId":row["auditId"],"score":observed_history_score(&row),
                    "date":row["startedAt"],"engineVersion":row["engineVersion"],"scoringVersion":row["scoringVersion"]});
                for key in [
                    "failedCount", "warningCount", "pagesAudited", "scoringMethod", "scoreState",
                    "scoreScopeComparable", "scoreHeadlineAvailable", "scoreReliability",
                ] {
                    if let Some(value) = row.get(key) {
                        point[key] = value.clone();
                    }
                }
                point
            })
            .collect::<Vec<_>>();
        out.reverse();
        Ok(out)
    }
    pub fn compare(&self, current: &str, against: Option<&str>) -> Result<Value> {
        self.compare_with_settings(current, against)
            .map(|(value, _)| value)
    }

    /// Return the comparison and exact run differences for the terminal view.
    pub fn compare_with_settings(
        &self,
        current: &str,
        against: Option<&str>,
    ) -> Result<(Value, Vec<Value>)> {
        self.compare_audits(current, against, false)
    }

    pub(crate) fn compare_dashboard(&self, current: &str, against: Option<&str>) -> Result<Value> {
        self.compare_audits(current, against, true)
            .map(|(value, _)| value)
    }
    fn compare_audits(
        &self,
        current: &str,
        against: Option<&str>,
        profiles: bool,
    ) -> Result<(Value, Vec<Value>)> {
        let mut connection = self.connection()?;
        let snapshot = connection.transaction()?;
        let current_meta = audit_history_row_optional(&snapshot, current, true)?
            .ok_or_else(|| anyhow!("not-found"))?;
        let baseline = match against {
            Some(id) => audit_history_row_optional(&snapshot, id, true)?,
            None => {
                let previous = snapshot.query_row(
                    "SELECT a.audit_id FROM audits a JOIN audits b ON b.audit_id=?1
                     WHERE a.domain=b.domain AND a.status='completed' AND a.source IS NOT 'validation'
                       AND (a.started_utc,a.id)<(b.started_utc,b.id)
                     ORDER BY a.started_utc DESC,a.id DESC LIMIT 1",
                    [current], |row| row.get::<_, String>(0),
                ).optional()?;
                previous.as_deref().map(|id| audit_history_row_optional(&snapshot, id, true))
                    .transpose()?.flatten()
            }
        }.ok_or_else(|| anyhow!("No earlier audit of this domain"))?;
        let add_profiles = profiles
            || current_meta["scoringVersion"] != baseline["scoringVersion"]
            || current_meta["scoringVersion"].as_u64().unwrap_or(0) >= 9;
        let previous = baseline["auditId"].as_str().unwrap();
        if !add_profiles {
            let a = Self::comparison_detail(&snapshot, current, None)?;
            let b = Self::comparison_detail(&snapshot, previous, None)?;
            let settings = compare_run_profiles(&b["audit"]["run"], &a["audit"]["run"]);
            return Ok((compare_details(&a, &b, current_meta, baseline), settings));
        }
        let mut scratch = detail::coverage_database()?;
        let transaction = scratch.transaction()?;
        let mut current_pages = detail::CoveragePages::new(&transaction, 0)?;
        let mut previous_pages = detail::CoveragePages::new(&transaction, 1)?;
        let a = Self::comparison_detail(&snapshot, current, Some(&mut current_pages))?;
        let b = Self::comparison_detail(&snapshot, previous, Some(&mut previous_pages))?;
        let different_count = measured_page_counts_differ(&a, &b);
        let different_set = !different_count
            && detail::page_sets_differ(
                &transaction,
                current_pages.count(),
                previous_pages.count(),
            )?;
        let mut result = compare_details(&a, &b, current_meta, baseline);
        let settings = compare_run_profiles(&b["audit"]["run"], &a["audit"]["run"]);
        let population = result["current"]["pagesAudited"].as_u64().unwrap_or(0);
        let covered = [current_pages.count(), previous_pages.count()]
            .iter()
            .all(|n| {
                *n == Some(population as usize)
                    || (n.is_none()
                        && population == 1
                        && a["audit"]["run"]["crawl"] == false
                        && b["audit"]["run"]["crawl"] == false)
            });
        let comparable_pages = add_dashboard_comparison_with_scope(
            &mut result,
            &a,
            &b,
            different_count || different_set,
            &settings,
        );
        result["comparisonCoverage"]["samePagePopulation"] =
            json!(covered && !different_set && !different_count);
        result["ruleChanges"] =
            comparison::rule_changes(&b, &a, comparable_pages && covered, population);
        Ok((result, settings))
    }

    fn comparison_detail(
        snapshot: &rusqlite::Transaction<'_>,
        id: &str,
        pages: Option<&mut detail::CoveragePages<'_>>,
    ) -> Result<Value> {
        let projected = Self::read_snapshot(snapshot, id, |reader| {
            detail::read(reader, detail::Projection::Comparison, pages)
        })?;
        let mut wrapped = json!({"audit":{"run":projected.raw["run"]},"result":null});
        wrapped["result"] = projected.raw;
        Ok(wrapped)
    }
}

fn crawl_url_inventory(
    connection: &Connection,
    id: &str,
    request: Request<'_>,
) -> Result<Inventory> {
    if graph::counts(connection, id)?.is_some() {
        return graph::detail(connection, id, request);
    }
    if !connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM native_audits WHERE audit_id=?)",
        [id],
        |row| row.get::<_, bool>(0),
    )? {
        return Ok(Inventory::default());
    }
    let mut inventory = Store::read_native(connection, id, |reader| {
        url_detail::read_inventory(reader, request)
    })?;
    if request.section == Section::Overview
        && let Some(value) = graph::url_evidence(connection, id, request.url)?
    {
        inventory.evidence = value;
    }
    Ok(inventory)
}

fn indexed_url_findings(
    connection: &Connection,
    audit_id: &str,
    request: Request<'_>,
) -> Result<Option<Findings>> {
    let Some(id) = connection
        .query_row(
            "SELECT a.id FROM audits a JOIN native_audits n USING(audit_id)
         WHERE a.audit_id = ?1 AND json_extract(a.extras_json, '$._rulePageRows') = 1
           AND json_extract(n.result, '$.coverage.detail') IS NOT 'aggregated'",
            [audit_id],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let hash = hex::encode(Sha256::digest(request.url.as_bytes()));
    let hash = &hash[..16];
    let mut counts = connection.prepare(
        "SELECT CASE WHEN scoring_role IS NULL AND weight=0 AND advisory IS NOT 1 THEN 'not-measured' ELSE status END AS measurement, advisory, COUNT(*)
         FROM audit_results WHERE audit_id = ?1 AND page_url_hash = ?2 AND page_url = ?3
         GROUP BY measurement, advisory",
    )?;
    let mut counts = counts.query(params![id, hash, request.url])?;
    let mut findings = Findings::default();
    while let Some(row) = counts.next()? {
        findings.add_count(
            row.get_ref(0)?.as_str()?,
            row.get::<_, Option<i64>>(1)? == Some(1),
            row.get(2)?,
        );
    }
    if findings.total > request.offset {
        let mut issues = connection.prepare(
            "SELECT category_id, rule_id, rule_name, status, message, details_json, advisory, scoring_role
             FROM audit_results WHERE audit_id = ?1 AND page_url_hash = ?2 AND page_url = ?3
               AND status IN ('fail', 'warn') AND (scoring_role IS NOT NULL OR weight IS NOT 0 OR advisory=1)
             ORDER BY CASE WHEN advisory = 1 THEN 2 WHEN status = 'fail' THEN 0 ELSE 1 END,
                      id LIMIT ?4 OFFSET ?5",
        )?;
        let mut rows = issues.query(params![
            id,
            hash,
            request.url,
            request.limit,
            request.offset
        ])?;
        let mut lease = crate::resource::MemoryBudget::reader().acquire("URL details", 0)?;
        while let Some(row) = rows.next()? {
            let data = row.get_ref(5)?.as_str()?;
            lease.cover_json(data.as_bytes())?;
            let mut details: Value = serde_json::from_str(data)?;
            // URL detail shows only the first six items of any evidence array.
            crate::peers::preview_saved(connection, id, &mut details, 6)?;
            let mut issue = json!({"ruleId":row.get_ref(1)?.as_str()?,"ruleName":row.get_ref(2)?.as_str()?,
                "status":row.get_ref(3)?.as_str()?,"message":row.get_ref(4)?.as_str()?,
                "details":details,"advisory":row.get::<_, Option<i64>>(6)? == Some(1)});
            if let Some(role) = score_role_name(row.get(7)?) {
                issue["scoringRole"] = json!(role);
            }
            findings.items.push(url_detail::issue_row(
                &issue,
                Some(row.get_ref(0)?.as_str()?),
            ));
        }
    }
    Ok(Some(findings))
}

const AUDIT_HISTORY_SELECT: &str = "SELECT id,audit_id,domain,project_name,start_url,
    overall_score,pages_audited,passed_count,warning_count,failed_count,started_at,completed_at,
    status,source,engine_version,json_type(extras_json,'$.crawlIndex')='object',
    run_json ->> '$.scoringVersion', extras_json ->> '$.scoringMethod',
    extras_json ->> '$.scoreState', extras_json ->> '$.scoreScopeComparable',
    extras_json ->> '$.scoreHeadlineAvailable'";

const AUDIT_HISTORY_BOUNDS: &str =
    "CASE WHEN (extras_json ->> '$.scoreState') IN ('incomplete','unavailable')
           OR (extras_json ->> '$.scoreHeadlineAvailable') IS 0 THEN (
        SELECT CASE WHEN json_valid(n.result) THEN n.result -> '$.scoreReliability' END
        FROM native_audits n WHERE n.audit_id=audits.audit_id
    ) END";

fn audit_history_row(connection: &Connection, id: &str) -> Result<Value> {
    audit_history_row_optional(connection, id, false)?.ok_or_else(|| anyhow!("not-found"))
}

fn audit_history_row_optional(
    connection: &Connection,
    id: &str,
    include_bounds: bool,
) -> Result<Option<Value>> {
    let bounds = if include_bounds {
        AUDIT_HISTORY_BOUNDS
    } else {
        "NULL"
    };
    Ok(connection
        .query_row(
            &format!("{AUDIT_HISTORY_SELECT}, {bounds} FROM audits WHERE audit_id=?1"),
            [id],
            history_row,
        )
        .optional()?)
}

fn history_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let mut audit = json!({
        "id":row.get::<_,i64>(0)?, "auditId":row.get::<_,String>(1)?,
        "domain":row.get::<_,String>(2)?, "projectName":row.get::<_,Option<String>>(3)?,
        "startUrl":row.get::<_,String>(4)?, "overallScore":stored_score(row.get(5)?),
        "pagesAudited":row.get::<_,i64>(6)?, "passedCount":row.get::<_,i64>(7)?,
        "warningCount":row.get::<_,i64>(8)?, "failedCount":row.get::<_,i64>(9)?,
        "startedAt":iso(&row.get::<_,String>(10)?),
        "completedAt":row.get::<_,Option<String>>(11)?.map(|stamp| iso(&stamp)),
        "status":row.get::<_,String>(12)?, "source":row.get::<_,Option<String>>(13)?,
        "engineVersion":row.get::<_,Option<String>>(14)?, "scoringVersion":row.get::<_,Option<u64>>(16)?,
    });
    if row.get::<_, Option<bool>>(15)?.unwrap_or(false) {
        audit["hasCrawlInventory"] = json!(true);
    }
    if let Some(method) = row.get::<_, Option<String>>(17)? {
        audit["scoringMethod"] = json!(method);
    }
    if let Some(state) = row.get::<_, Option<String>>(18)? {
        audit["scoreState"] = json!(state);
    }
    if let Some(comparable) = row.get::<_, Option<bool>>(19)? {
        audit["scoreScopeComparable"] = json!(comparable);
    }
    if let Some(available) = row.get::<_, Option<bool>>(20)? {
        audit["scoreHeadlineAvailable"] = json!(available);
    }
    if let Some(bounds) = row
        .get::<_, Option<String>>(21)?
        .and_then(|bounds| serde_json::from_str::<Value>(&bounds).ok())
        .filter(|bounds| bounds["lowerBound"].is_number() && bounds["upperBound"].is_number())
    {
        audit["scoreReliability"] = bounds;
    }
    Ok(audit)
}

fn summary(n: i64, id: &str, domain: &str, source: &str, result: &Value) -> Value {
    let categories = result["categoryResults"].as_array();
    let count = |key: &str| {
        categories
            .map(|cs| cs.iter().map(|c| c[key].as_u64().unwrap_or(0)).sum::<u64>())
            .unwrap_or(0)
    };
    json!({"id":n,"auditId":id,"domain":domain,"projectName":null,"startUrl":result["url"],"overallScore":result["overallScore"],"pagesAudited":result["crawledPages"],"passedCount":count("passCount"),"warningCount":count("warnCount"),"failedCount":count("failCount"),"startedAt":result["timestamp"],"completedAt":result["timestamp"],"status":"completed","source":source,"engineVersion":format!("rust-{}",env!("CARGO_PKG_VERSION")),"scoringVersion":result["run"]["scoringVersion"]})
}
pub fn transient_detail(result: Value, run_id: &str) -> Value {
    let meta = transient_metadata(&result, run_id, finding_count(&result));
    detail(result, meta)
}

fn transient_metadata(result: &Value, run_id: &str, total_rules: usize) -> Value {
    let domain = url::Url::parse(result["url"].as_str().unwrap_or(""))
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    let mut meta = summary(0, run_id, &domain, "dashboard", result);
    meta["totalRules"] = json!(total_rules);
    meta["run"] = result["run"].clone();
    if crate::reports::score_is_withheld(result) {
        meta["scoreHeadlineAvailable"] = json!(false);
    }
    if crate::reports::is_weighted_scoring_report(result) {
        meta["scoringMethod"] = json!("weighted");
        meta["scoreState"] = result["scoreReliability"]["state"].clone();
        meta["scoreScopeComparable"] = json!(has_comparable_history_score_scope(result));
    }
    meta
}
fn rank(status: &str) -> u8 {
    match status {
        "fail" => 3,
        "warn" => 2,
        "pass" => 1,
        _ => 0,
    }
}
pub fn detail(raw: Value, meta: Value) -> Value {
    audit_data(raw, meta, true)
}
fn dashboard_detail(projected: detail::StoredDetail, mut meta: Value) -> Value {
    meta["totalRules"] = json!(projected.finding_count);
    meta["run"] = projected.raw["run"].clone();
    let weights = category_weights(&projected.raw);
    let mut value = wrap_audit(projected.raw, meta, weights);
    let result = value["result"]
        .as_object_mut()
        .expect("audit result object");
    if let Some(Value::Object(mut page)) = result.remove("page") {
        let metadata = page.contains_key("socialMeta");
        page.retain(|key, value| match key.as_str() {
            "customExtraction" => value.as_array().is_some_and(|entries| !entries.is_empty()),
            "openGraph" => true,
            "socialMeta" | "canonicalEvidence" | "contentStats" | "title" | "description"
            | "documentUrl" => metadata,
            _ => false,
        });
        if !page.is_empty() {
            result.insert("page".into(), Value::Object(page));
        }
    }
    let scoring_version = result
        .get("run")
        .and_then(|run| run.get("scoringVersion"))
        .cloned();
    let scoring_rules_selected = result
        .get("run")
        .and_then(|run| run.get("scoringRulesSelected"))
        .cloned();
    for key in ["schemaVersion", "run", "warnings"] {
        result.remove(key);
    }
    if let Some(version) = scoring_version {
        result.insert("scoringVersion".into(), version);
    }
    if let Some(selected) = scoring_rules_selected {
        result.insert("scoringRulesSelected".into(), selected);
    }
    let mut extras = result
        .get_mut("extras")
        .and_then(Value::as_object_mut)
        .map(std::mem::take)
        .unwrap_or_default();
    for key in ["scoreCap", "waivedCaps"] {
        if let Some(v) = result.get(key) {
            extras.insert(key.into(), v.clone());
        }
    }
    if !extras.is_empty() {
        result.insert("extras".into(), Value::Object(extras));
    }
    value
}

fn audit_data(mut raw: Value, meta: Value, aggregate: bool) -> Value {
    let cat_weights = category_weights(&raw);
    if aggregate {
        if let Err(error) = crate::reports::summary::prepare(&mut raw) {
            return json!({"error":format!("Preparing audit detail: {error:#}")});
        }
        if let Some(index) = raw.pointer_mut("/extras/crawlIndex") {
            *index = json!({"available":true,"coverage":index["coverage"],"scope":{"mode":index["scope"]["mode"]}});
        }
        detail::aggregate(&mut raw);
    }
    wrap_audit(raw, meta, cat_weights)
}

fn finding_count(report: &Value) -> usize {
    report["categoryResults"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|category| category["results"].as_array().map_or(0, Vec::len))
        .sum()
}

fn wrap_audit(raw: Value, meta: Value, cat_weights: BTreeMap<String, f64>) -> Value {
    let selected = raw["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            c["results"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|r| r["ruleId"].as_str())
        })
        .collect::<std::collections::HashSet<_>>();
    let rule_metadata = selected_rule_metadata(|id| selected.contains(id));
    let mut detail = json!({"audit":meta,"result":null,"ruleMetadata":rule_metadata,"categoryWeights":cat_weights});
    detail["result"] = raw;
    detail
}
fn category_weights(report: &Value) -> BTreeMap<String, f64> {
    engine::categories()
        .into_iter()
        .map(|category| {
            let id = category["id"].as_str().unwrap();
            (
                id.to_owned(),
                crate::reports::report_category_weight(report, id),
            )
        })
        .collect()
}

fn selected_rule_metadata(selected: impl Fn(&str) -> bool) -> Map<String, Value> {
    let mut selected: Map<_, _> = engine::rule_definitions()
        .iter()
        .filter(|rule| selected(rule.id))
        .map(|rule| {
            (rule.id.to_owned(), json!({"name":rule.name,"description":rule.description,"fix":crate::reports::fix(rule.id)}))
        })
        .collect();
    selected.sort_keys();
    selected
}

fn compare_details(a: &Value, b: &Value, current: Value, previous: Value) -> Value {
    let scoring_model_changed = current["scoringVersion"] != previous["scoringVersion"]
        || !crate::reports::reports_share_scoring_model(&a["result"], &b["result"]);
    let scores_comparable = !scoring_model_changed
        && has_comparable_score_scope(&a["result"])
        && has_comparable_score_scope(&b["result"]);
    let current_scoring_version = current["scoringVersion"].as_u64().unwrap_or(0);
    let compare_rule_outcomes = !scoring_model_changed
        || ![&current, &previous].iter().any(|audit| {
            audit["scoringVersion"]
                .as_u64()
                .is_some_and(|version| version >= 10)
        });
    let flatten = |d: &Value| {
        d["result"]["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| {
                compare_rule_outcomes
                    && (!scoring_model_changed
                        || !c["categoryId"]
                            .as_str()
                            .is_some_and(engine::is_evidence_category))
            })
            .flat_map(|c| {
                c["results"].as_array().unwrap().iter().map(move |r| {
                    (
                        r["ruleId"].as_str().unwrap().to_string(),
                        (c["categoryId"].clone(), r.clone()),
                    )
                })
            })
            .collect::<HashMap<_, _>>()
    };
    let aa = flatten(a);
    let bb = flatten(b);
    let mut regressed = vec![];
    let mut improved = vec![];
    let mut added = vec![];
    let mut removed = vec![];
    for (id, (cat, r)) in &aa {
        if r["notMeasured"] == true {
            continue;
        }
        let old = bb
            .get(id)
            .map(|(_, old)| old)
            .filter(|old| old["notMeasured"] != true);
        let change = json!({"ruleId":id,"ruleName":r["ruleName"],"categoryId":cat,"from":old.map(|r|r["status"].clone()),"to":r["status"],"message":r["message"],"affectedPages":r["affectedPages"],"totalPages":r["totalPages"]});
        if let Some(old) = old {
            let current_rank = rank(r["status"].as_str().unwrap());
            let previous_rank = rank(old["status"].as_str().unwrap());
            if current_rank > previous_rank {
                regressed.push(change);
            } else if current_rank < previous_rank {
                let mut change = change;
                change["message"] = old["message"].clone();
                improved.push(change);
            }
        } else {
            added.push(change);
        }
    }
    for (id, (cat, old)) in &bb {
        if old["notMeasured"] == true {
            continue;
        }
        let current = aa.get(id).map(|(_, r)| r);
        if current.is_some_and(|r| r["notMeasured"] != true) {
            continue;
        }
        removed.push(json!({"ruleId":id,"ruleName":old["ruleName"],"categoryId":cat,"from":old["status"],"to":null,"message":old["message"],"affectedPages":0,"totalPages":current.map(|r|r["totalPages"].clone()).unwrap_or(json!(0))}));
    }
    let severity_order = |a: &Value, b: &Value| {
        rank(b["to"].as_str().unwrap_or("pass"))
            .cmp(&rank(a["to"].as_str().unwrap_or("pass")))
            .then_with(|| a["ruleId"].as_str().cmp(&b["ruleId"].as_str()))
    };
    regressed.sort_by(severity_order);
    added.sort_by(severity_order);
    improved.sort_by(|a, b| a["ruleId"].as_str().cmp(&b["ruleId"].as_str()));
    removed.sort_by(|a, b| a["ruleId"].as_str().cmp(&b["ruleId"].as_str()));
    let mut evidence_changes = Map::new();
    if !scoring_model_changed && current_scoring_version >= 9 {
        for (kind, changes) in [
            ("regressed", &mut regressed),
            ("improved", &mut improved),
            ("added", &mut added),
            ("removed", &mut removed),
        ] {
            let (evidence, scored): (Vec<_>, Vec<_>) =
                std::mem::take(changes).into_iter().partition(|change| {
                    (current_scoring_version < 11
                        && change["categoryId"]
                            .as_str()
                            .is_some_and(engine::is_evidence_category))
                        || (current_scoring_version >= 10
                            && change["ruleId"].as_str().is_some_and(|id| {
                                aa.get(id).or_else(|| bb.get(id)).is_some_and(|(_, row)| {
                                    row["advisory"] == true
                                        || row["scoringRole"]
                                            .as_str()
                                            .is_some_and(|role| role != "measured")
                                })
                            }))
                });
            if !evidence.is_empty() {
                evidence_changes.insert(kind.into(), json!(evidence));
            }
            *changes = scored;
        }
    }
    let mut deltas = vec![];
    for c in a["result"]["categoryResults"].as_array().unwrap() {
        let old = b["result"]["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["categoryId"] == c["categoryId"]);
        let before = old.and_then(|v| v["score"].as_i64());
        let after = c["score"].as_i64();
        // Pre-versioned comparisons used zero for categories absent from the baseline.
        let before = if old.is_none() && !scoring_model_changed && current_scoring_version < 9 {
            Some(0)
        } else {
            before
        };
        let name = engine::categories()
            .iter()
            .find(|v| v["id"] == c["categoryId"])
            .map(|v| v["name"].clone())
            .unwrap_or_else(|| c["categoryId"].clone());
        let delta = if !scores_comparable {
            None
        } else {
            after.zip(before).map(|(after, before)| after - before)
        };
        deltas.push(json!({"categoryId":c["categoryId"],"categoryName":name,"previousScore":before,"currentScore":after,"delta":delta}));
    }
    sort_category_deltas(&mut deltas, &a["result"]);
    let delta = if !scores_comparable {
        None
    } else {
        observed_history_score(&current)
            .zip(observed_history_score(&previous))
            .map(|(current, previous)| current - previous)
    };
    let mut comparison = json!({"scoreDelta":delta,"scoringModelChanged":scoring_model_changed,"engineChanged":!current["engineVersion"].is_null()&&!previous["engineVersion"].is_null()&&current["engineVersion"]!=previous["engineVersion"],"current":current,"previous":previous,"categoryDeltas":deltas,"rules":{"regressed":regressed,"improved":improved,"added":added,"removed":removed}});
    if !evidence_changes.is_empty() {
        comparison["evidenceChanges"] = Value::Object(evidence_changes);
    }
    comparison
}

#[cfg(test)]
fn add_dashboard_comparison(comparison: &mut Value, current: &Value, previous: &Value) {
    let pages_differ = measured_page_sets_differ(current, previous);
    let settings = compare_run_profiles(&previous["audit"]["run"], &current["audit"]["run"]);
    add_dashboard_comparison_with_scope(comparison, current, previous, pages_differ, &settings);
}

fn scope_setting(change: &Value) -> bool {
    matches!(
        change["option"].as_str(),
        Some(
            "crawl mode"
                | "page limit"
                | "crawl depth limit"
                | "crawl URL filters"
                | "crawl time limit"
        )
    )
}

fn add_dashboard_comparison_with_scope(
    comparison: &mut Value,
    current: &Value,
    previous: &Value,
    pages_differ: bool,
    settings: &[Value],
) -> bool {
    let current_run = &current["audit"]["run"];
    let previous_run = &previous["audit"]["run"];
    let settings_recorded = [previous_run, current_run]
        .iter()
        .all(|run| run["crawl"].is_boolean());
    let crawl_differs = comparison["current"]["startUrl"] != comparison["previous"]["startUrl"]
        || comparison["current"]["pagesAudited"] != comparison["previous"]["pagesAudited"]
        || settings.iter().any(scope_setting)
        || pages_differ;
    let compatible = settings_recorded
        && !crawl_differs
        && comparison["engineChanged"] != true
        && comparison["scoringModelChanged"] != true
        && !settings.iter().any(|change| change["material"] == true);

    let scope_differs = crawl_differs
        || !has_comparable_score_scope(&current["result"])
        || !has_comparable_score_scope(&previous["result"]);
    let comparable = compatible && !scope_differs;

    let current_categories = audit_categories(current);
    let previous_categories = audit_categories(previous);
    let mut seen = HashSet::new();
    let mut deltas = Vec::new();
    let mut previous_score_measured = false;
    let mut current_score_measured = false;
    let mut same_scored_categories = true;
    let names = engine::categories();
    for id in current_categories
        .iter()
        .chain(previous_categories)
        .filter_map(|category| category["categoryId"].as_str())
        .filter(|id| seen.insert(*id))
    {
        let find = |items: &[Value], run: &Value| {
            category_measurement(
                items.iter().find(|category| category["categoryId"] == id),
                run,
            )
        };
        let (before, previous_state) = find(previous_categories, previous_run);
        let (after, current_state) = find(current_categories, current_run);
        if previous_state == "not-selected" && current_state == "not-selected" {
            continue;
        }
        previous_score_measured |= before.is_some();
        current_score_measured |= after.is_some();
        same_scored_categories &= before.is_some() == after.is_some();
        let delta = if comparable {
            after.zip(before).map(|(after, before)| after - before)
        } else {
            None
        };
        let name = names
            .iter()
            .find(|item| item["id"] == id)
            .and_then(|item| item["name"].as_str())
            .unwrap_or(id);
        deltas.push(json!({
            "categoryId": id, "categoryName": name,
            "previousScore": before, "currentScore": after, "delta": delta,
            "previousState": previous_state, "currentState": current_state,
        }));
    }
    sort_category_deltas(&mut deltas, &current["result"]);
    comparison["categoryDeltas"] = json!(deltas);
    comparison["measurementDifferences"] = json!(settings);
    let scores_comparable = if current_run["scoringVersion"]
        .as_u64()
        .is_some_and(|version| version >= 10)
    {
        // A verified eligibility blocker can produce a real zero without any
        // eligible pages on which to assess category quality.
        previous_score_measured = observed_history_score(&comparison["previous"]).is_some();
        current_score_measured = observed_history_score(&comparison["current"]).is_some();
        previous_score_measured && current_score_measured
    } else {
        previous_score_measured && current_score_measured && same_scored_categories
    };
    comparison["comparisonCoverage"] = json!({
        "comparable": comparable,
        "scopeDiffers": scope_differs,
        "settingsRecorded": settings_recorded,
        "previousScoreMeasured": previous_score_measured,
        "currentScoreMeasured": current_score_measured,
    });
    if !(comparable && scores_comparable) {
        comparison["scoreDelta"] = Value::Null;
    }
    // A provisional score does not invalidate independent page measurements.
    compatible
        && current_run["evidenceScope"] == previous_run["evidenceScope"]
        && [&current["result"], &previous["result"]]
            .iter()
            .all(|report| report["scoreReliability"]["crawlScopeLimited"] != true)
        && comparison["current"]["source"] != "validation"
        && comparison["previous"]["source"] != "validation"
}

fn audit_categories(audit: &Value) -> &[Value] {
    audit["result"]["categoryResults"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn measured_page_counts_differ(current: &Value, previous: &Value) -> bool {
    let checked = |audit: &Value| audit["result"]["coverage"]["measured"].as_u64();
    checked(current)
        .zip(checked(previous))
        .is_some_and(|(current, previous)| current != previous)
}

#[cfg(test)]
fn measured_page_sets_differ(current: &Value, previous: &Value) -> bool {
    fn urls(audit: &Value) -> Option<HashSet<&str>> {
        let pages = audit.pointer("/result/coverage/pages")?.as_array()?;
        pages.iter().map(Value::as_str).collect()
    }
    measured_page_counts_differ(current, previous)
        || urls(current)
            .zip(urls(previous))
            .is_some_and(|(current, previous)| current != previous)
}

fn category_measurement(category: Option<&Value>, run: &Value) -> (Option<i64>, &'static str) {
    let Some(category) = category else {
        return (None, "not-selected");
    };
    let scoring_version = run["scoringVersion"].as_u64().unwrap_or(0);
    if scoring_version >= 9
        && (scoring_version < 11 || run["scoringRulesSelected"] == false)
        && category["categoryId"]
            .as_str()
            .is_some_and(engine::is_evidence_category)
        && category["score"].is_null()
    {
        return (None, "evidence-only");
    }
    if category["scoreState"] == "not-applicable" {
        return (None, "not-applicable");
    }
    let scored_rows = engine::category_has_scored_results(category);
    if let Some(score) = category["score"].as_i64()
        && (scored_rows || scoring_version >= 10)
    {
        let state = if category["scoreState"] == "incomplete" {
            "incomplete"
        } else {
            "measured"
        };
        return (Some(score), state);
    }
    if scored_rows {
        return (None, "not-measured");
    }
    let recorded = category["results"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty())
        || ["notMeasuredCount", "advisoryCount"]
            .iter()
            .any(|key| category[*key].as_u64().unwrap_or_default() > 0);
    (
        None,
        if recorded {
            "not-measured"
        } else {
            "not-selected"
        },
    )
}

fn sort_category_deltas(deltas: &mut [Value], report: &Value) {
    let active_model = crate::reports::scoring_version(report) == Some(engine::SCORING_VERSION);
    let weights = engine::categories()
        .into_iter()
        .map(|c| {
            let id = c["id"].as_str().unwrap();
            let weight = if active_model {
                c["weight"].as_f64().unwrap_or(0.)
            } else {
                crate::reports::report_category_weight(report, id)
            };
            (id.to_owned(), weight)
        })
        .collect::<HashMap<_, _>>();
    let weight = |category: &Value| {
        weights
            .get(category["categoryId"].as_str().unwrap_or(""))
            .copied()
            .unwrap_or(0.)
    };
    deltas.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
}

const AUDIT_SCHEMA: &str = r###"
PRAGMA journal_mode=WAL;
PRAGMA synchronous=FULL;
PRAGMA foreign_keys=ON;
CREATE TABLE IF NOT EXISTS native_audits (
      id INTEGER PRIMARY KEY,
      audit_id TEXT UNIQUE NOT NULL,
      domain TEXT NOT NULL,
      source TEXT NOT NULL,
      result TEXT NOT NULL
    );
CREATE TABLE IF NOT EXISTS url_evidence_imports (
      id INTEGER PRIMARY KEY,
      audit_id TEXT NOT NULL REFERENCES native_audits(audit_id) ON DELETE CASCADE,
      source TEXT NOT NULL,
      observed TEXT NOT NULL,
      imported TEXT NOT NULL,
      data TEXT NOT NULL
    );
CREATE INDEX IF NOT EXISTS evidence_by_audit ON url_evidence_imports(audit_id, id);
CREATE TABLE IF NOT EXISTS mcp_runs (
      run_id TEXT PRIMARY KEY NOT NULL,
      snapshot BLOB NOT NULL,
      arguments BLOB,
      request TEXT,
      audit_id TEXT UNIQUE REFERENCES native_audits(audit_id) ON DELETE CASCADE
    );
CREATE TABLE IF NOT EXISTS project_notes (
      domain TEXT NOT NULL, url_hash TEXT NOT NULL, data TEXT NOT NULL, revision INTEGER NOT NULL,
      PRIMARY KEY(domain,url_hash)
    ) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS audit_checkpoints (
      token BLOB PRIMARY KEY NOT NULL,
      audit_id TEXT UNIQUE NOT NULL REFERENCES native_audits(audit_id) ON DELETE CASCADE
    ) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS native_crawl_url_evidence (
      audit_id TEXT NOT NULL REFERENCES native_audits(audit_id) ON DELETE CASCADE,
      url TEXT NOT NULL,
      evidence BLOB NOT NULL,
      PRIMARY KEY (audit_id, url)
    ) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS audits (
      id INTEGER PRIMARY KEY,
      audit_id TEXT NOT NULL UNIQUE,
      domain TEXT NOT NULL,
      project_name TEXT,
      crawl_id TEXT,
      start_url TEXT NOT NULL,
      overall_score INTEGER NOT NULL,
      total_rules INTEGER DEFAULT 0,
      passed_count INTEGER DEFAULT 0,
      warning_count INTEGER DEFAULT 0,
      failed_count INTEGER DEFAULT 0,
      pages_audited INTEGER DEFAULT 1,
      config_json TEXT,
      started_at TEXT DEFAULT (datetime('now')),
      completed_at TEXT,
      status TEXT DEFAULT 'running',
      source TEXT,
      engine_version TEXT,
      run_json TEXT,
      extras_json TEXT
    );
CREATE TABLE IF NOT EXISTS audit_categories (
      id INTEGER PRIMARY KEY,
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      category_id TEXT NOT NULL,
      category_name TEXT NOT NULL,
      score INTEGER NOT NULL,
      weight INTEGER NOT NULL,
      pass_count INTEGER DEFAULT 0,
      warn_count INTEGER DEFAULT 0,
      fail_count INTEGER DEFAULT 0,
      UNIQUE(audit_id, category_id)
    );
CREATE TABLE IF NOT EXISTS audit_results (
      id INTEGER PRIMARY KEY,
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      category_id TEXT NOT NULL,
      rule_id TEXT NOT NULL,
      rule_name TEXT NOT NULL,
      page_url TEXT NOT NULL,
      page_url_hash TEXT NOT NULL,
      status TEXT NOT NULL,
      score INTEGER NOT NULL,
      message TEXT NOT NULL,
      details_json TEXT,
      executed_at TEXT DEFAULT (datetime('now')),
      weight INTEGER,
      reason TEXT,
      advisory INTEGER,
      scoring_role INTEGER
    );
CREATE TABLE IF NOT EXISTS audit_url_evidence (
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      cohort TEXT NOT NULL,
      ordinal INTEGER NOT NULL,
      identity TEXT,
      url TEXT NOT NULL,
      PRIMARY KEY(audit_id,cohort,ordinal)
    ) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS audit_comparisons (
      id INTEGER PRIMARY KEY,
      current_audit_id INTEGER REFERENCES audits(id) ON DELETE CASCADE,
      previous_audit_id INTEGER REFERENCES audits(id) ON DELETE CASCADE,
      domain TEXT NOT NULL,
      score_delta INTEGER NOT NULL,
      category_deltas_json TEXT,
      new_issues_count INTEGER DEFAULT 0,
      fixed_issues_count INTEGER DEFAULT 0,
      compared_at TEXT DEFAULT (datetime('now'))
    );
CREATE INDEX IF NOT EXISTS idx_audits_domain ON audits(domain);
CREATE INDEX IF NOT EXISTS idx_audits_score ON audits(overall_score);
CREATE INDEX IF NOT EXISTS idx_audits_status ON audits(status);
CREATE INDEX IF NOT EXISTS idx_categories_audit ON audit_categories(audit_id);
CREATE INDEX IF NOT EXISTS idx_results_audit ON audit_results(audit_id);
CREATE INDEX IF NOT EXISTS idx_results_rule ON audit_results(audit_id, rule_id);
-- Cross-rule comparisons only scan failures. Keep other outcomes out of this index.
CREATE INDEX IF NOT EXISTS idx_results_fail ON audit_results(audit_id, rule_id, category_id)
    WHERE status='fail';
DROP INDEX IF EXISTS idx_results_status;
CREATE INDEX IF NOT EXISTS idx_results_page ON audit_results(audit_id, page_url_hash);
CREATE INDEX IF NOT EXISTS idx_comparisons_current ON audit_comparisons(current_audit_id);
CREATE INDEX IF NOT EXISTS idx_comparisons_domain ON audit_comparisons(domain);
CREATE TRIGGER IF NOT EXISTS native_audit_source_delete
AFTER DELETE ON audits BEGIN
    DELETE FROM native_audits WHERE audit_id=OLD.audit_id;
END;"###;
fn stored_time(raw: &str) -> Option<jiff::Timestamp> {
    engine::parse_timestamp(raw).or_else(|| {
        let time = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", raw).ok()?;
        jiff::tz::Offset::UTC.to_timestamp(time).ok()
    })
}
fn iso(raw: &str) -> String {
    stored_time(raw)
        .map(|t| format!("{t:.3}"))
        .unwrap_or_else(|| raw.to_owned())
}
pub(crate) fn domain_for_url(raw: &str) -> Result<String> {
    let url = url::Url::parse(raw)?;
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("URL hostname is missing"))?
        .to_ascii_lowercase();
    Ok(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}
pub(crate) fn insert_record(
    c: &Connection,
    id: &str,
    result: &Value,
    source: &str,
    project: Option<&str>,
    config: Option<&Value>,
) -> Result<()> {
    insert_saved_audit(c, id, AuditSource::Memory(result), source, project, config)
}

pub(crate) fn insert_spooled_record(
    c: &Connection,
    id: &str,
    result: &engine::SpooledAudit,
    source: &str,
    project: Option<&str>,
    config: Option<&Value>,
) -> Result<()> {
    let _lease = result.budget.acquire("persistence", 12 * 1024 * 1024)?;
    insert_saved_audit(c, id, AuditSource::Spooled(result), source, project, config)?;
    if let Some(set) = &result.captures {
        set.persist(c, id)?;
    }
    // A public report ID alone cannot distinguish a collision from a crash
    // after publication. Commit a private receipt in the same transaction.
    if let Some(token) = result.checkpoint_token()? {
        c.execute(
            "INSERT INTO audit_checkpoints(token, audit_id) VALUES (?1,?2)",
            params![token, id],
        )?;
    }
    Ok(())
}

enum AuditSource<'a> {
    Memory(&'a Value),
    Spooled(&'a engine::SpooledAudit),
}

impl AuditSource<'_> {
    fn header(&self) -> &Value {
        match self {
            Self::Memory(report) => report,
            Self::Spooled(report) => &report.header,
        }
    }

    fn category_row_count(&self, index: usize, category: &Value) -> usize {
        match self {
            Self::Memory(_) => category["results"].as_array().map_or(0, Vec::len),
            Self::Spooled(report) => report.row_count(index),
        }
    }

    fn visit_category_rows(
        &self,
        index: usize,
        category: &Value,
        mut visit: impl FnMut(&Value) -> Result<()>,
    ) -> Result<()> {
        match self {
            Self::Memory(_) => category["results"]
                .as_array()
                .into_iter()
                .flatten()
                .try_for_each(visit),
            Self::Spooled(report) => {
                let mut rows = report.rows(index)?;
                while let Some(row) = rows.next_compact()? {
                    visit(&row)?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeSummary<'a> {
    run: &'a Value,
    completion_state: &'a Value,
    crawled_pages: &'a Value,
    coverage: &'a Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    score_reliability: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scoring_category_weights: Option<&'a Value>,
    page: Value,
    extras: NativeSummaryExtras<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeSummaryExtras<'a> {
    #[serde(serialize_with = "serialize_crawl_index_summary")]
    crawl_index: &'a Value,
    link_scores: &'a Value,
    link_score_summary: &'a Value,
}

fn serialize_crawl_index_summary<S: Serializer>(
    index: &Value,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let Some(fields) = index.as_object() else {
        return index.serialize(serializer);
    };
    let mut map = serializer.serialize_map(Some(
        fields.len() - usize::from(fields.contains_key("details")),
    ))?;
    for (key, value) in fields.iter().filter(|(key, _)| key.as_str() != "details") {
        map.serialize_entry(key, value)?;
    }
    map.end()
}

enum NativePayload {
    Text(Vec<u8>),
    Gzip(Box<GzEncoder<BufWriter<File>>>),
}

impl NativePayload {
    fn encoder() -> io::Result<Box<GzEncoder<BufWriter<File>>>> {
        Ok(Box::new(GzEncoder::new(
            BufWriter::new(tempfile::tempfile()?),
            Compression::fast(),
        )))
    }
}

impl Write for NativePayload {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Text(text) if bytes.len() <= NATIVE_TEXT_LIMIT - text.len() => text.write(bytes),
            Self::Text(text) => {
                let mut compressed = Self::encoder()?;
                compressed.write_all(text)?;
                let written = compressed.write(bytes)?;
                *self = Self::Gzip(compressed);
                Ok(written)
            }
            Self::Gzip(compressed) => compressed.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Text(_) => Ok(()),
            Self::Gzip(compressed) => compressed.flush(),
        }
    }
}

fn insert_saved_audit(
    c: &Connection,
    id: &str,
    audit: AuditSource<'_>,
    source: &str,
    project: Option<&str>,
    config: Option<&Value>,
) -> Result<()> {
    let result = audit.header();
    // Skip the text buffer when the compact findings alone exceed its limit.
    // Smaller spools can still cross it as indexed evidence expands.
    let large = result["crawledPages"].as_u64().unwrap_or(0) > LARGE_CRAWL_PAGES
        || matches!(&audit, AuditSource::Spooled(report) if report.finding_bytes > NATIVE_TEXT_LIMIT);
    let mut grouped = match audit {
        AuditSource::Spooled(report) if large => Some(detail::DashboardIndex::new(report)),
        _ => None,
    };
    insert_audit_rows(c, id, &audit, source, project, config, &mut grouped)?;
    let payload = if large {
        NativePayload::Gzip(NativePayload::encoder()?)
    } else {
        NativePayload::Text(Vec::new())
    };
    // Coalesce JSON tokens before compression, including when a small
    // in-memory payload crosses the streaming threshold during serialization.
    let mut payload = BufWriter::with_capacity(64 * 1024, payload);
    match audit {
        AuditSource::Memory(report) => serde_json::to_writer(&mut payload, report)?,
        AuditSource::Spooled(report) => {
            crate::reports::write_spooled_audit_raw(report, &mut payload)?
        }
    }
    let (raw, compressed) = match payload
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
    {
        NativePayload::Text(text) => (String::from_utf8(text)?, None),
        NativePayload::Gzip(encoder) => {
            // Keep fields read by SQLite JSON queries in the native row.
            let raw = serde_json::to_string(&NativeSummary {
                run: &result["run"],
                completion_state: &result["completionState"],
                crawled_pages: &result["crawledPages"],
                coverage: &result["coverage"],
                score_reliability: result.get("scoreReliability"),
                scoring_category_weights: result.get("scoringCategoryWeights"),
                page: json!({"responseStatus":result["page"]["responseStatus"], "documentUrl":result["page"]["documentUrl"]}),
                extras: NativeSummaryExtras {
                    crawl_index: &result["extras"]["crawlIndex"],
                    link_scores: &result["extras"]["linkScores"],
                    link_score_summary: &result["extras"]["linkScoreSummary"],
                },
            })?;
            (raw, Some(encoder.finish()?.into_inner()?))
        }
    };
    c.execute(
        "INSERT INTO native_audits(audit_id,domain,source,result)VALUES(?1,?2,?3,?4)",
        params![
            id,
            domain_for_url(result["url"].as_str().unwrap_or(""))?,
            source,
            raw
        ],
    )?;
    if let Some(mut compressed) = compressed {
        let length = compressed.metadata()?.len();
        compressed.rewind()?;
        archive::write(c, id, compressed, length)?;
        if let AuditSource::Spooled(report) = audit {
            if let Some(urls) = &report.covered {
                let mut insert = c.prepare("INSERT INTO native_covered_pages VALUES(?1,?2,?3)")?;
                let mut ordinal = 0usize;
                urls.visit(|url| {
                    ordinal += insert.execute(params![id, ordinal, url])?;
                    Ok(())
                })?;
            }
            if let Some(index) = &report.inventory {
                graph::write(c, id, index)?;
            }
            if let Some(mut groups) = grouped {
                let mut fields = Deferred::new()?;
                let raw = detail::spooled(report, &mut fields, Some(&mut groups))?;
                let finding_count = (0..raw["categoryResults"].as_array().unwrap().len())
                    .map(|index| report.row_count(index))
                    .sum();
                let value = dashboard_detail(
                    detail::StoredDetail { raw, finding_count },
                    audit_history_row(c, id)?,
                );
                archive::save_dashboard(c, id, &value["result"]["reportSummary"], |out| {
                    fields.write(&value, out)
                })?;
            }
        }
        if let Some(details) = result["extras"]["crawlIndex"]["details"].as_object() {
            let mut statement = c.prepare(
                "INSERT INTO native_crawl_url_evidence(audit_id,url,evidence) VALUES (?1,?2,?3)",
            )?;
            for (url, evidence) in details {
                let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
                serde_json::to_writer(&mut encoder, evidence)?;
                statement.execute(params![id, url, encoder.finish()?])?;
            }
        }
    }
    Ok(())
}
pub(crate) fn scrub_url(raw: &str) -> String {
    if let Ok(mut url) = url::Url::parse(raw)
        && (!url.username().is_empty() || url.password().is_some())
    {
        let _ = url.set_username("");
        let _ = url.set_password(None);
        return url.to_string();
    }
    raw.into()
}
fn insert_audit_rows(
    c: &Connection,
    id: &str,
    audit: &AuditSource<'_>,
    source: &str,
    project: Option<&str>,
    config: Option<&Value>,
    grouped: &mut Option<detail::DashboardIndex>,
) -> Result<()> {
    let result = audit.header();
    let url = scrub_url(
        result["url"]
            .as_str()
            .ok_or_else(|| anyhow!("Audit URL is missing"))?,
    );
    let domain = domain_for_url(&url)?;
    let categories = result["categoryResults"]
        .as_array()
        .ok_or_else(|| anyhow!("Audit categories are missing"))?;
    let total = |field: &str| {
        categories
            .iter()
            .map(|c| c[field].as_i64().unwrap_or(0))
            .sum::<i64>()
    };
    let count = categories
        .iter()
        .enumerate()
        .map(|(index, category)| audit.category_row_count(index, category))
        .sum::<usize>();
    let timestamp = result["timestamp"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(engine::now);
    // The history list can advertise a crawl without opening the full raw report.
    let mut history = Map::new();
    if result["extras"]["crawlIndex"].is_object() {
        history.insert("crawlIndex".into(), json!({}));
    }
    let weighted_scoring = crate::reports::is_weighted_scoring_report(result);
    if weighted_scoring {
        history.insert("scoringMethod".into(), json!("weighted"));
        history.insert(
            "scoreState".into(),
            result["scoreReliability"]["state"].clone(),
        );
        history.insert(
            "scoreScopeComparable".into(),
            json!(has_comparable_history_score_scope(result)),
        );
    }
    if crate::reports::score_is_withheld(result) {
        history.insert("scoreHeadlineAvailable".into(), json!(false));
    }
    let validation = &result["extras"]["fixValidation"];
    if source == "validation" && validation.is_object() {
        history.insert(
            "fixValidation".into(),
            json!({"baselineAuditId":validation["baselineAuditId"],
            "status":validation["outcome"]["status"]}),
        );
    }
    let inventory_marker = (!history.is_empty()).then(|| Value::Object(history).to_string());
    let mut public = config.cloned();
    if let Some(o) = public.as_mut().and_then(Value::as_object_mut) {
        o.remove("_runtime");
    }
    c.execute("INSERT INTO audits(audit_id,domain,project_name,start_url,overall_score,total_rules,passed_count,warning_count,failed_count,pages_audited,config_json,started_at,completed_at,status,source,engine_version,run_json,extras_json)VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12,'completed',?13,?14,?15,?16)",params![id,domain,project,url,result["overallScore"].as_i64().unwrap_or(UNAVAILABLE_SCORE),count as i64,total("passCount"),total("warnCount"),total("failCount"),result["crawledPages"].as_i64().unwrap_or(1),public.as_ref().map(serde_json::to_string).transpose()?,timestamp,source,format!("rust-{}",env!("CARGO_PKG_VERSION")),result.get("run").map(serde_json::to_string).transpose()?,inventory_marker])?;
    let row = c.last_insert_rowid();
    let defs = engine::categories();
    let mut insert_result = c.prepare(
        "INSERT INTO audit_results(audit_id,category_id,rule_id,rule_name,page_url,page_url_hash,status,score,message,details_json,weight,reason,advisory,scoring_role)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
    )?;
    let mut exact_rule_pages = result["coverage"]["detail"] != "aggregated";
    // Rule rows for the same crawled page are usually consecutive within a category.
    let (mut cached_url, mut page, mut hash) = (None::<String>, String::new(), String::new());
    for (index, category) in categories.iter().enumerate() {
        let cid = category["categoryId"].as_str().unwrap_or("");
        let def = defs.iter().find(|d| d["id"] == cid);
        c.execute("INSERT INTO audit_categories(audit_id,category_id,category_name,score,weight,pass_count,warn_count,fail_count)VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![row,cid,def.and_then(|d|d["name"].as_str()).unwrap_or(cid),category["score"].as_i64().unwrap_or(UNAVAILABLE_SCORE),crate::reports::report_category_weight(result,cid) as i64,category["passCount"].as_i64().unwrap_or(0),category["warnCount"].as_i64().unwrap_or(0),category["failCount"].as_i64().unwrap_or(0)])?;
        // Fold the dashboard groups while indexing each finding, without rereading the archive.
        audit.visit_category_rows(index, category, |r| {
            let rid = r["ruleId"].as_str().unwrap_or("");
            if let Some(groups) = grouped
                && !groups.record(index, rid, r)
            {
                *grouped = None;
            }
            let page_url = r["details"]["pageUrl"].as_str();
            let raw_url = page_url.unwrap_or(&url);
            if cached_url.as_deref() != Some(raw_url) {
                cached_url = Some(raw_url.to_owned());
                page = scrub_url(raw_url);
                hash = hex::encode(Sha256::digest(page.as_bytes()));
            }
            let same_page = page_url == Some(page.as_str());
            let role = r["scoringRole"].as_str().and_then(|role| {
                SCORE_ROLES
                    .iter()
                    .position(|&known| known == role)
                    .map(|code| code as u8)
            });
            // Only use indexed rows when their storage normalization preserves the raw API fields.
            exact_rule_pages &= same_page
                && r.get("samplePages").is_none()
                && r.get("affectedPages").is_none()
                && r["ruleId"].is_string()
                && r["status"].is_string()
                && (r.get("scoringRole").is_none() || role.is_some())
                && (r["score"].as_i64().is_some() || r.get("score") == Some(&Value::Null))
                && r["message"].is_string();
            if let AuditSource::Spooled(report) = audit
                && let Some(peers) = &report.peers
            {
                peers.save_lists(c, row, &r["details"])?;
            }
            let details = r
                .get("details")
                .map(|details| {
                    if same_page || !details.is_object() {
                        return serde_json::to_string(details);
                    }
                    let mut details = details.clone();
                    details["pageUrl"] = json!(page);
                    serde_json::to_string(&details)
                })
                .transpose()?;
            insert_result.execute(params![
                row,
                cid,
                rid,
                engine::rule_definition(rid).map_or(rid, |rule| rule.name.as_str()),
                page,
                &hash[..16],
                r["status"].as_str().unwrap_or("not-measured"),
                r["score"]
                    .as_i64()
                    .unwrap_or_else(|| if r.get("score") == Some(&Value::Null) {
                        UNAVAILABLE_SCORE
                    } else {
                        50
                    }),
                r["message"].as_str().unwrap_or(""),
                details,
                r["weight"].as_i64(),
                r["reason"].as_str(),
                (r["advisory"] == true).then_some(1),
                role,
            ])?;
            Ok(())
        })?;
    }
    if exact_rule_pages {
        c.execute(
            "UPDATE audits SET extras_json=json_set(COALESCE(extras_json,'{}'),'$._rulePageRows',json('true'))
             WHERE id=?1",
            [row],
        )?;
    }
    if source == "validation" {
        return Ok(());
    }
    if let Some((previous, before, previous_model, previous_scope_known, previous_weighted)) = c
        .query_row(
            "SELECT a.id,a.overall_score,a.run_json ->> '$.scoringVersion',
            CASE WHEN (a.run_json ->> '$.scoringVersion') >= 10 THEN COALESCE((
                SELECT json_extract(n.result,'$.scoreReliability.state')='measured'
                    AND json_extract(n.result,'$.scoreReliability.notApplicablePages') IS 0
                    AND json_extract(n.result,'$.scoreReliability.crawlScopeLimited') IS NOT 1
                FROM native_audits n WHERE n.audit_id=a.audit_id
            ),0) ELSE 1 END,
            (a.extras_json ->> '$.scoringMethod') IS 'weighted'
         FROM audits a JOIN audits b ON b.id=?2 WHERE a.domain=?1 AND a.status='completed'
           AND a.source IS NOT 'validation'
           AND (a.started_utc,a.id)<(b.started_utc,b.id)
         ORDER BY a.started_utc DESC,a.id DESC LIMIT 1",
            params![domain, row],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<u64>>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            },
        )
        .optional()?
    {
        let current_model = result["run"]["scoringVersion"].as_u64();
        let same_model = current_model == previous_model && weighted_scoring == previous_weighted;
        let scores_comparable = previous_scope_known && has_comparable_history_score_scope(result);
        let compare_rule_outcomes = same_model
            || ![current_model, previous_model]
                .into_iter()
                .flatten()
                .any(|version| version >= 10);
        let compare_focus = same_model && current_model.unwrap_or(0) < 9;
        let mut deltas = Vec::new();
        for category in categories {
            let cid = category["categoryId"].as_str().unwrap_or("");
            let old = c
                .query_row(
                    "SELECT score FROM audit_categories WHERE audit_id=?1 AND category_id=?2",
                    params![previous, cid],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            let old = if same_model && current_model.unwrap_or(0) < 9 {
                stored_score(old.unwrap_or(0))
            } else {
                old.and_then(stored_score)
            };
            let delta = if same_model && scores_comparable {
                category["score"]
                    .as_i64()
                    .zip(old)
                    .map(|(after, before)| after - before)
            } else {
                None
            };
            deltas.push(json!({"categoryId":cid,"categoryName":defs.iter().find(|d|d["id"]==cid).and_then(|d|d["name"].as_str()).unwrap_or(cid),"previousScore":old,"currentScore":category["score"],"delta":delta}));
        }
        sort_category_deltas(&mut deltas, result);
        let (new_issues, fixed_issues) = if compare_rule_outcomes {
            (
                changed_issue_count(c, row, previous, compare_focus)?,
                changed_issue_count(c, previous, row, compare_focus)?,
            )
        } else {
            (0, 0)
        };
        c.execute("INSERT INTO audit_comparisons(current_audit_id,previous_audit_id,domain,score_delta,category_deltas_json,new_issues_count,fixed_issues_count)VALUES(?1,?2,?3,?4,?5,?6,?7)", params![row,previous,domain,
            if same_model && !scores_comparable { INCOMPARABLE_SCORE_DELTA } else if same_model { result["overallScore"].as_i64().zip(stored_score(before)).map(|(after, before)| after - before).unwrap_or(0) } else { 0 },
            serde_json::to_string(&deltas)?,new_issues,fixed_issues])?;
    }
    Ok(())
}
// A rule with a failing row changes when the other audit has no row for it or
// has at least one non-failing row. Deduplicate candidates before looking up
// the other audit so multiple outcomes for the same rule do not form a join.
fn changed_issue_count(
    connection: &Connection,
    failing_audit: i64,
    other_audit: i64,
    include_focus: bool,
) -> rusqlite::Result<i64> {
    connection.query_row(
        "SELECT COUNT(*) FROM (
            SELECT DISTINCT rule_id FROM audit_results
            WHERE audit_id=?1 AND status='fail' AND (?3 OR category_id NOT IN ('eeat','geo'))
         ) failed
         WHERE NOT EXISTS (
            SELECT 1 FROM audit_results WHERE audit_id=?2 AND rule_id=failed.rule_id
         ) OR EXISTS (
            SELECT 1 FROM audit_results WHERE audit_id=?2 AND rule_id=failed.rule_id AND status!='fail'
         )",
        params![failing_audit, other_audit, include_focus],
        |row| row.get(0),
    )
}

pub fn transient_detail_with_state(result: Value, id: &str, state: &Value) -> Value {
    add_transient_state(transient_detail(result, id), state)
}

pub(crate) fn write_transient_archive(
    reader: impl Read,
    id: &str,
    state: &Value,
    out: &mut dyn Write,
) -> Result<()> {
    let mut fields = Deferred::new()?;
    let projected = detail::read_with_fields(
        reader,
        detail::Projection::Dashboard,
        None,
        Some(&mut fields),
    )?;
    let weights = category_weights(&projected.raw);
    let detail = transient_projected_detail(projected.raw, id, state, weights);
    fields.write(&detail, out)
}

pub(crate) fn write_transient_spool(
    result: &engine::SpooledAudit,
    id: &str,
    state: &Value,
    out: &mut dyn Write,
) -> Result<()> {
    let mut fields = Deferred::new()?;
    let weights = category_weights(&result.header);
    let raw = detail::spooled(result, &mut fields, None)?;
    let detail = transient_projected_detail(raw, id, state, weights);
    fields.write(&detail, out)
}

fn transient_projected_detail(
    raw: Value,
    id: &str,
    state: &Value,
    weights: BTreeMap<String, f64>,
) -> Value {
    let meta = transient_metadata(&raw, id, 0);
    add_transient_state(wrap_audit(raw, meta, weights), state)
}

fn add_transient_state(mut detail: Value, state: &Value) -> Value {
    if state["error"]["code"] == "save-failed" {
        detail["saveFailed"] = json!(true);
    }
    let meta = &mut detail["audit"];
    for k in ["passedCount", "warningCount", "failedCount", "totalRules"] {
        meta[k] = json!(0);
    }
    meta["startedAt"] = state["startedAt"].clone();
    meta["completedAt"] = state["finishedAt"].clone();
    let mut run = meta["run"]
        .as_object()
        .map_or_else(|| json!({}), |_| meta["run"].clone());
    for k in [
        "crawl",
        "maxPages",
        "maxDepth",
        "concurrency",
        "measureCwv",
        "discoverSitemaps",
        "mobile",
        "simulateInteraction",
        "categories",
        "timeout",
    ] {
        run[k] = state["args"][k].clone();
    }
    if let Some(budget) = state["args"].get("mobileBudget") {
        run["mobileBudget"] = budget.clone();
    }
    meta["run"] = run;
    detail
}

/// Known material measurement changes, in upstream presentation order.
pub fn compare_run_profiles(previous: &Value, current: &Value) -> Vec<Value> {
    fn canonical(v: &Value) -> Value {
        match v {
            Value::Object(o) => {
                let sorted = o
                    .iter()
                    .map(|(k, v)| (k.clone(), canonical(v)))
                    .collect::<std::collections::BTreeMap<_, _>>();
                Value::Object(sorted.into_iter().collect())
            }
            Value::Array(a) => json!(a.iter().map(canonical).collect::<Vec<_>>()),
            _ => v.clone(),
        }
    }
    fn render(key: &str, value: &Value) -> String {
        if value.is_null() {
            return if key == "maxDepth" {
                "unlimited"
            } else {
                "not recorded"
            }
            .into();
        }
        if let Some(a) = value.as_array() {
            if key == "enableRules" && a == &vec![json!("*")] {
                return "all".into();
            }
            if a.is_empty() {
                return if key == "disableRules" { "none" } else { "all" }.into();
            }
            return a
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string())
                })
                .collect::<Vec<_>>()
                .join(", ");
        }
        if let Some(o) = value.as_object() {
            return if o.is_empty() {
                "defaults".into()
            } else {
                canonical(value).to_string()
            };
        }
        value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string())
    }
    if !previous.is_object() || !current.is_object() {
        return Vec::new();
    }
    let mut changes = [
        ("measureCwv", "Core Web Vitals", true),
        ("renderingProfile", "Chromium rendering profile", true),
        ("networkProfile", "Network profile", true),
        ("robotsSimulation", "Local robots.txt simulation", true),
        ("javascriptExtraction", "Isolated extraction scripts", true),
        ("crawl", "crawl mode", false),
        ("sitemapOnly", "sitemap-only scope", true),
        ("discoverSitemaps", "sitemap discovery", true),
        ("discoverJavascript", "JavaScript URL discovery", true),
        ("mobile", "mobile parity", true),
        ("mobileBudget", "mobile attempt budget", true),
        ("simulateInteraction", "simulated interaction", true),
        ("categories", "categories", true),
        ("scoringVersion", "scoring model", true),
        ("enableRules", "enabled rules", true),
        ("disableRules", "disabled rules", true),
        ("maxPages", "page limit", false),
        ("maxDepth", "crawl depth limit", true),
        ("concurrency", "crawl concurrency", false),
        ("timeout", "request timeout", false),
        ("maxDuration", "crawl time limit", false),
        ("crawlFilters", "crawl URL filters", false),
        ("ignoreCrawlDelay", "crawl delay override", false),
        ("staging", "staging mode", true),
        ("ruleOptions", "rule options", true),
    ]
    .into_iter()
    .filter_map(|(key, label, material)| {
        let default = match key {
            "staging" | "sitemapOnly" | "discoverSitemaps" | "discoverJavascript"
            | "ignoreCrawlDelay" => {
                json!(false)
            }
            "mobileBudget" => json!(crate::engine::MobileBudget::default()),
            "ruleOptions" | "renderingProfile" => json!({}),
            _ => Value::Null,
        };
        let a = render(
            key,
            previous
                .get(key)
                .filter(|v| !v.is_null())
                .unwrap_or(&default),
        );
        let b = render(
            key,
            current
                .get(key)
                .filter(|v| !v.is_null())
                .unwrap_or(&default),
        );
        (a != b).then(|| json!({"option":label,"previous":a,"current":b,"material":material}))
    })
    .collect::<Vec<_>>();
    if previous["effectiveOptions"].is_object() && current["effectiveOptions"].is_object() {
        let before = &previous["effectiveOptions"]["seedUrls"];
        let after = &current["effectiveOptions"]["seedUrls"];
        if before != after {
            let count = |value: &Value| value.as_array().map_or(0, Vec::len);
            changes.push(
                json!({"option":"URL list","previous":format!("{} URLs",count(before)),
                "current":format!("{} URLs",count(after)),"material":true}),
            );
        }
    }

    let defaults = crate::config::default_config();
    let (a, b) = (&previous["effectiveConfig"], &current["effectiveConfig"]);
    for (path, label, material) in [
        ("/crawler/respect_robots", "robots policy", true),
        ("/crawler/user_agent", "crawler user agent", true),
        ("/crawler/delay_ms", "crawl request delay", false),
        (
            "/crawler/per_host_delay_ms",
            "per-host request delay",
            false,
        ),
        (
            "/crawler/per_host_concurrency",
            "per-host concurrency",
            false,
        ),
        (
            "/crawler/respect_crawl_delay",
            "robots crawl delay policy",
            false,
        ),
        ("/crawler/max_retry_after_ms", "maximum retry delay", false),
        ("/external_links/enabled", "external link checks", true),
        ("/external_links/timeout_ms", "external link timeout", false),
        (
            "/external_links/cache_ttl_days",
            "external link cache lifetime",
            false,
        ),
        (
            "/external_links/concurrency",
            "external link concurrency",
            false,
        ),
        ("/rules/override", "rule overrides", true),
    ] {
        let before = a.pointer(path).unwrap_or(&Value::Null);
        let after = b.pointer(path).unwrap_or(&Value::Null);
        let default = defaults.pointer(path).unwrap_or(&Value::Null);
        if before != after
            && !(before.is_null() && after == default || after.is_null() && before == default)
        {
            let short = |value| render("", value).chars().take(240).collect::<String>();
            changes.push(json!({"option":label,"previous":short(before),"current":short(after),"material":material}));
        }
    }
    changes
}
pub fn list_rule_ids(category: Option<&str>) -> Vec<Value> {
    let mut out = engine::rule_definitions()
        .iter()
        .filter(|r| category.is_none_or(|c| r.category == c))
        .map(|r| json!({"id":r.id,"name":r.name,"category":r.category}))
        .collect::<Vec<_>>();
    out.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    out
}
pub fn unknown_rule(id: &str) -> String {
    fn distance(a: &str, b: &str) -> usize {
        let b = b.chars().collect::<Vec<_>>();
        let mut p = (0..=b.len()).collect::<Vec<_>>();
        for (i, a) in a.chars().enumerate() {
            let mut n = vec![i + 1];
            for (j, b) in b.iter().enumerate() {
                n.push(
                    (n[j] + 1)
                        .min(p[j + 1] + 1)
                        .min(p[j] + usize::from(a != *b)),
                );
            }
            p = n;
        }
        p[b.len()]
    }
    let needle = id.to_ascii_lowercase();
    let budget = needle.len().div_ceil(6).max(2) as f64;
    let mut scored = engine::rule_definitions()
        .iter()
        .map(|rule| rule.id)
        .map(|candidate| {
            let lower = candidate.to_ascii_lowercase();
            let d = if lower.contains(&needle) || needle.contains(&lower) {
                0.5
            } else {
                distance(&needle, &lower) as f64
            };
            (candidate, d)
        })
        .filter(|(_, d)| *d <= budget)
        .collect::<Vec<_>>();
    scored.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(b.0)));
    let best = scored.first().map(|s| s.1).unwrap_or(0.);
    let close = scored
        .into_iter()
        .filter(|s| s.1 <= best + 1.)
        .take(3)
        .map(|s| s.0)
        .collect::<Vec<_>>();
    format!(
        "Unknown rule id \"{id}\".{} Run `sonjoo explain --list` for every id.",
        if close.is_empty() {
            String::new()
        } else {
            format!(" Did you mean: {}?", close.join(", "))
        }
    )
}
pub fn explain_rule(id: &str) -> Result<Value> {
    let rule = engine::rule_definition(id)
        .ok_or_else(|| anyhow!(unknown_rule(id)))?
        .registry_entry();
    let category = engine::categories()
        .into_iter()
        .find(|c| c["id"] == rule["category"]);
    let options=rule["options"].as_object().map(|o|o.iter().map(|(key,spec)|{let mut v=json!({"key":key,"type":spec["type"],"default":spec["default"],"description":spec["description"]});for key in["min","max"]{if let Some(value)=spec.get(key){v[key]=value.clone();}}v}).collect::<Vec<_>>()).unwrap_or_default();
    let mut out = json!({"id":id,"name":rule["name"],"category":rule["category"],"categoryName":category.as_ref().map(|c|c["name"].clone()).unwrap_or_else(||rule["category"].clone()),"weight":rule["weight"],"categoryWeight":category.as_ref().map(|c|c["weight"].clone()).unwrap_or(json!(0)),"description":rule["description"],"fix":crate::reports::fix(id),"advisory":rule["advisory"]==true,"requiresRender":rule["requiresRender"]==true,"options":options,"overrideExample":format!("[rules.override]\n\"{id}\" = {{ priority = \"low\" }}    # high | normal | low | ignore\n# \"{id}\" = {{ fail_ci = true }}  # exit 1 when it fails, at any score")});
    if !options.is_empty() {
        let mut lines = vec![format!("[rule_options.\"{id}\"]")];
        for option in options {
            lines.push(format!(
                "{} = {}",
                option["key"].as_str().unwrap(),
                option["default"]
            ));
        }
        out["optionsExample"] = json!(lines.join("\n"));
    }
    Ok(out)
}
pub fn format_explanation(e: &Value) -> String {
    let text = |k: &str| e[k].as_str().unwrap_or("");
    let mut lines = vec![
        format!("{}: {}", text("id"), text("name")),
        format!(
            "Category: {} ({}, nominal category weight {})",
            text("categoryName"),
            text("category"),
            e["categoryWeight"]
        ),
        if e["weight"].as_u64().unwrap_or_default() > 0 {
            format!(
                "Criterion weight: {}. Applicable, verified evidence can contribute to scoring.",
                e["weight"]
            )
        } else if e["advisory"] == true {
            "Advisory evidence. This rule has zero scoring weight.".into()
        } else {
            "Diagnostic evidence. This rule has zero scoring weight.".into()
        },
    ];
    if e["requiresRender"] == true {
        lines.push(
            "Needs a browser render: run with --render, or it is reported as not measured".into(),
        );
    }
    lines.extend([
        String::new(),
        text("description").into(),
        String::new(),
        format!("How to fix: {}", text("fix")),
    ]);
    if let Some(options) = e["options"].as_array().filter(|a| !a.is_empty()) {
        lines.extend([String::new(), "Options:".into()]);
        for o in options {
            let range = if o.get("min").is_some() || o.get("max").is_some() {
                format!(
                    ", {} to {}",
                    o.get("min").map(Value::to_string).unwrap_or("-inf".into()),
                    o.get("max").map(Value::to_string).unwrap_or("inf".into())
                )
            } else {
                String::new()
            };
            lines.push(format!(
                "  {} ({}, default {}{}): {}",
                o["key"].as_str().unwrap_or(""),
                o["type"].as_str().unwrap_or(""),
                o["default"],
                range,
                o["description"].as_str().unwrap_or("")
            ));
        }
    }
    lines.extend([
        String::new(),
        "Configure it in sonjoo.toml:".into(),
        text("overrideExample").into(),
    ]);
    if let Some(example) = e["optionsExample"].as_str() {
        lines.extend([String::new(), example.into()]);
    }
    lines.join("\n")
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_fixture_history_distinguishes_zero_from_no_score() {
        let mut row = json!({"scoringVersion":9,"passedCount":0,"warningCount":0,"failedCount":0,"overallScore":0});
        assert_eq!(observed_history_score(&row), None);
        row["failedCount"] = json!(1);
        assert_eq!(observed_history_score(&row), Some(0));
        row["failedCount"] = json!(0);
        row["scoringVersion"] = json!(11);
        assert_eq!(observed_history_score(&row), Some(0));
        for score in [Value::Null, json!("0"), json!([])] {
            row["overallScore"] = score;
            assert_eq!(observed_history_score(&row), None);
        }
    }

    #[test]
    fn doctor_reads_history_without_initializing_or_leaving_sidecars() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history #1.db");
        let store = Store::at(path.clone())?;
        let original = std::fs::read(&path)?;
        assert!(store.inspect_history(false)?.is_none());
        assert_eq!(store.inspect_history(true)?.unwrap()["audits"], 0);
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        assert_eq!(std::fs::read(&path)?, original);

        let writer = store.connection()?;
        writer.execute_batch("CREATE TABLE live(value INTEGER)")?;
        assert_eq!(store.inspect_history(true)?.unwrap()["audits"], 0);
        Ok(())
    }

    #[test]
    fn stored_dates_keep_utc_milliseconds_and_sqlite_compatibility() {
        assert_eq!(
            iso("2024-03-01T00:15:00.123987+01:00"),
            "2024-02-29T23:15:00.123Z"
        );
        assert_eq!(iso("2024-03-01 05:06:07"), "2024-03-01T05:06:07.000Z");
        for raw in ["2023-02-29T10:00:00Z", "2024-03-01T10:00:00", "not a date"] {
            assert_eq!(iso(raw), raw);
        }
    }

    #[test]
    fn history_migration_preserves_timestamps_and_orders_equal_instants_by_id() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("audits.db");
        let db = Connection::open(&path)?;
        db.execute_batch(AUDIT_SCHEMA)?;
        db.execute_batch(
            "CREATE INDEX idx_audits_started ON audits(started_at DESC);
             CREATE INDEX idx_completed_domains ON audits(domain,started_at DESC,id DESC)
                WHERE status='completed' AND source IS NOT 'validation';",
        )?;
        let stamps = [
            "2024-03-01T00:15:00.123456789+01:00",
            "2024-02-29t23:15:00.1234567891z",
            "2024-02-29T18:15:00.123456788-05:00",
            "2024-02-29 23:15:00",
            "2025-02-29T23:15:00Z",
            "2025-03-01T00:00:00",
        ];
        for stamp in stamps {
            db.execute(
                "INSERT INTO audits(audit_id,domain,start_url,overall_score,started_at)
                 VALUES(?1,'example.test','https://example.test/',100,?1)",
                [stamp],
            )?;
        }
        let store = Store::at(path)?;
        for stamp in stamps {
            let key: String = db.query_row(
                "SELECT started_utc FROM audits WHERE audit_id=?1 AND started_at=?1",
                [stamp],
                |r| r.get(0),
            )?;
            assert_eq!(
                key,
                stored_time(stamp)
                    .map(|t| format!("{t:.9}"))
                    .unwrap_or_default()
            );
        }
        let rows = store.list_filtered(None, None, Some(stamps[0]), 10, 0)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["auditId"], stamps[1]);
        assert_eq!(rows[1]["auditId"], stamps[0]);
        Ok(())
    }

    #[test]
    fn history_compares_instants_before_limiting_the_result() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().join("audits.db")).unwrap();
        let db = store.connection().unwrap();
        for (id, stamp) in [
            ("before", "2026-03-21T03:29:59.999+03:30"),
            ("at", "2026-03-21 00:00:00"),
            ("after", "2026-03-20T19:00:00.001-05:00"),
        ] {
            db.execute(
                "INSERT INTO audits(audit_id,domain,start_url,overall_score,started_at)
                 VALUES(?1,'example.test','https://example.test/',100,?2)",
                params![id, stamp],
            )
            .unwrap();
        }
        let list = |since| store.list_filtered(None, None, Some(since), 2, 0).unwrap();
        assert_eq!(store.list(None, 1, 0).unwrap()[0]["auditId"], "after");
        assert_eq!(store.list(None, 1, 1).unwrap()[0]["auditId"], "at");
        for since in [
            "2026-03-21",
            "2026-03-21T03:30:00+03:30",
            "2026-03-20T19:00:00-05:00",
        ] {
            let rows = list(since);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["auditId"], "after");
            assert_eq!(rows[1]["auditId"], "at");
        }
        assert_eq!(list("2026-03-21T00:00:00.000001Z").len(), 1);
        assert!(list("2026-03-21T00:00:00.002Z").is_empty());
        assert!(store.list_filtered(None, None, Some("bad"), 2, 0).is_err());
    }

    #[test]
    fn comparisons_and_domains_use_the_previous_instant_across_offsets() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::at(directory.path().join("audits.db"))?;
        let mut report = audit_for(vec![result_for("pass", "Title", "https://example.com/")]);
        let older = store.save(&report, "cli")?;
        let db = store.connection()?;
        // Existing databases can store local offsets. This instant is 23:59 UTC.
        db.execute(
            "UPDATE audits SET started_at='2026-03-21T03:29:00+03:30' WHERE audit_id=?1",
            [&older],
        )?;
        report["timestamp"] = json!("2026-03-21T00:00:00Z");
        let newer = store.save(&report, "cli")?;
        let domain = &store.domains()?[0];
        assert_eq!(domain["latest"]["auditId"], newer);
        assert_eq!(domain["scoreDelta"], 0);
        assert_eq!(store.compare(&newer, None)?["previous"]["auditId"], older);
        report["timestamp"] = json!("2026-03-21T00:00:00.000000002Z");
        let latest = store.save(&report, "cli")?;
        report["timestamp"] = json!("2026-03-21T00:00:00.000000001Z");
        let previous = store.save(&report, "cli")?;
        assert_eq!(store.domains()?[0]["latest"]["auditId"], latest);
        assert_eq!(
            store.compare(&latest, None)?["previous"]["auditId"],
            previous
        );
        Ok(())
    }

    #[test]
    fn recent_run_detail_matches_full_report_from_spool_and_archive() {
        let url = "https://www.example.com/";
        let mut pages = engine::pipeline::PageSpool::new().unwrap();
        pages
            .append(crate::context::Context::from_html(
                url,
                "<html><title>Hello</title><body>First page</body></html>",
            ))
            .unwrap();
        pages
            .append(crate::context::Context::from_html(
                "https://www.example.com/second",
                "<html><body>Second page</body></html>",
            ))
            .unwrap();
        let opts = engine::AuditOptions {
            url: url.into(),
            crawl: true,
            categories: vec!["core".into()],
            ..Default::default()
        };
        let collected = engine::SpoolCollected {
            pages,
            attempted: 2,
            failures: 0,
            crawl_report: json!({}),
            page_records: crate::crawl_inventory::Inventory::new().unwrap(),
            crawl_snapshot: None,
        };
        let mut config = crate::config::default_config();
        config["external_links"]["enabled"] = json!(false);
        let mut report = engine::analyze_spooled_contexts(
            &opts,
            &config,
            collected,
            std::sync::Arc::default(),
            |_| {},
        )
        .unwrap();
        report.header["extras"]["crawlIndex"] = json!({
            "scope":{"mode":"crawl","maxPages":2},
            "coverage":{"measured":2},
            "rows":[{"url":url}],
            "details":{(url):{"title":"Hello"}}
        });
        let state = json!({
            "startedAt":"2026-11-23T00:00:00.000Z",
            "finishedAt":"2026-11-23T00:00:02.000Z",
            "args":{"crawl":true,"maxPages":2,"categories":["core"]},
            "error":{"code":"save-failed"}
        });
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let audit_id = store
            .save_spooled_with(&report, "dashboard", None, None)
            .unwrap();
        let expected = transient_detail_with_state(store.raw(&audit_id).unwrap(), "run", &state);

        let mut bytes = Vec::new();
        write_transient_spool(&report, "run", &state, &mut bytes).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
        bytes.clear();
        store
            .read_agent_report(&audit_id, |reader| {
                write_transient_archive(reader, "run", &state, &mut bytes)
            })
            .unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
        bytes.clear();
        store.write_detail(&audit_id, &mut bytes).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            store.detail(&audit_id).unwrap()
        );
        // Simulate a large spool without allocating a multi-megabyte fixture.
        let original_bytes = report.finding_bytes;
        report.finding_bytes = NATIVE_TEXT_LIMIT + 1;
        // The dashboard must derive its repair queue from the archived rows.
        report.report_summary = json!({"fixQueue":[]});
        let large = store
            .save_spooled_with(&report, "dashboard", None, None)
            .unwrap();
        let db = store.connection().unwrap();
        assert!(archive::Reader::open(&db, &audit_id).unwrap().is_none());
        assert!(archive::Reader::open(&db, &large).unwrap().is_some());
        assert_eq!(store.raw(&large).unwrap(), store.raw(&audit_id).unwrap());
        let mut fast = Vec::new();
        store.write_detail(&large, &mut fast).unwrap();
        let priorities = store.dashboard_priorities(&large).unwrap();
        assert_eq!(
            db.execute("DELETE FROM native_dashboard WHERE audit_id=?1", [&large])
                .unwrap(),
            1
        );
        let mut scanned = Vec::new();
        store.write_detail(&large, &mut scanned).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fast).unwrap(),
            serde_json::from_slice::<Value>(&scanned).unwrap()
        );
        assert!(archive::priorities(&db, &large).unwrap().is_some());
        assert_eq!(priorities, store.dashboard_priorities(&large).unwrap());
        db.execute("UPDATE native_dashboard SET version='stale', priorities='[]', detail=x'01' WHERE audit_id=?1",[&large]).unwrap();
        assert_eq!(priorities, store.dashboard_priorities(&large).unwrap());
        let mut refreshed = Vec::new();
        store.write_detail(&large, &mut refreshed).unwrap();
        assert_eq!(scanned, refreshed);
        assert!(store.delete(&large).unwrap());
        assert!(archive::priorities(&db, &large).unwrap().is_none());
        report.finding_bytes = original_bytes;

        // The compressed path keeps ordered coverage available for validation.
        report.header["crawledPages"] = json!(LARGE_CRAWL_PAGES + 1);
        let archived = store
            .save_spooled_with(&report, "dashboard", None, None)
            .unwrap();
        let complete = store.raw(&archived).unwrap();
        let baseline = store.validation_record(&archived).unwrap().unwrap();
        let mut expected = complete["coverage"]["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect::<Vec<_>>();
        expected.sort();
        assert_eq!(baseline.index.covered().unwrap(), expected);
        assert_eq!(complete["coverage"]["pages"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn inline_text_preserves_multibyte_scalars_across_reads() {
        let mut bytes = vec![b'a'; 8 * 1024 - 1];
        bytes.extend_from_slice("𐐷界".as_bytes());
        let mut input = io::Cursor::new(&bytes);
        assert!(validate_utf8_and_rewind(&mut input, &|| true).is_err());
        assert_eq!(input.position(), 0);
        assert!(validate_utf8_and_rewind(&mut input, &|| false).unwrap());
        assert_eq!(input.position(), 0);

        bytes.pop();
        let mut input = io::Cursor::new(&bytes);
        assert!(!validate_utf8_and_rewind(&mut input, &|| false).unwrap());
        assert_eq!(input.position(), 0);
    }

    #[test]
    fn utf16_database_streams_surrogate_pairs_across_blocks() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("audits.db");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("PRAGMA encoding='UTF-16be'; CREATE TABLE encoding_marker (value)")
            .unwrap();
        assert!(!sqlite_uses_utf8(&connection).unwrap());
        drop(connection);

        let store = Store::at(path).unwrap();
        let result = audit_for(vec![result_for(
            "fail",
            "Missing 界",
            "https://example.com/",
        )]);
        let audit = store.save(&result, "cli").unwrap();
        let mut expected = result;
        expected["padding"] = json!("");
        let mut raw = serde_json::to_string(&expected).unwrap();
        let offset = raw[..raw.len() - 2].encode_utf16().count();
        let pad = format!("{}🚀", "a".repeat(4095 - offset % 4096));
        raw.insert_str(raw.len() - 2, &pad);
        expected["padding"] = json!(pad);
        let db = store.connection().unwrap();
        db.execute(
            "UPDATE native_audits SET result=? WHERE audit_id=?",
            params![raw, audit],
        )
        .unwrap();
        let projected = store
            .read_agent_report(&audit, |reader| {
                Ok(serde_json::from_reader::<_, Value>(reader)?)
            })
            .unwrap();
        assert_eq!(projected, expected);
    }

    #[test]
    fn inline_report_rejects_invalid_utf8_outside_the_projection() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("audits.db");
        let store = Store::at(path.clone()).unwrap();
        let audit = store.save(&audit_for(vec![]), "cli").unwrap();
        let connection = Connection::open(path).unwrap();
        connection
            .execute(
                "UPDATE native_audits SET result=CAST(?1 AS TEXT) WHERE audit_id=?2",
                params![b"{\"ignored\":\"\xff\"}".as_slice(), audit],
            )
            .unwrap();
        let expected = store.raw(&audit).unwrap_err();
        let error = store
            .read_agent_report::<()>(&audit, |_| panic!("archive must validate before reading"))
            .unwrap_err();
        assert_eq!(error.to_string(), expected.to_string());
    }

    #[test]
    fn saved_single_page_summary_includes_editor_evidence_without_body() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let mut result = audit_for(vec![result_for("pass", "Present", "https://example.com/")]);
        let editor = json!({"title":"عنوان","openGraph":"Incomplete","socialMeta":{},
            "canonicalEvidence":{"state":"Missing"},"contentStats":{"titles":1}});
        result["page"] = editor.clone();
        result["page"]["headings"] = json!(["Not needed"]);
        let saved = store.save(&result, "dashboard").unwrap();
        assert_eq!(store.detail(&saved).unwrap()["result"]["page"], editor);
        assert!(
            store
                .text_report(&saved, "markdown", 20)
                .unwrap()
                .contains("**Open Graph:** Incomplete")
        );
    }

    #[test]
    fn saved_single_page_summary_retains_only_custom_extraction_evidence() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let mut result = audit_for(vec![result_for("pass", "Present", "https://example.com/")]);
        let extraction = json!([{"name":"Heading","source":"original","status":"matched",
            "values":["Captured heading"]}]);
        result["page"] = json!({"title":"Other evidence","customExtraction":extraction});
        let saved = store.save(&result, "dashboard").unwrap();
        assert_eq!(
            store.detail(&saved).unwrap()["result"]["page"],
            json!({"customExtraction": extraction})
        );
        assert_eq!(store.raw(&saved).unwrap()["page"], result["page"]);
    }

    #[test]
    fn deleting_an_audit_removes_its_report_payload() {
        let path = std::env::temp_dir().join(format!("seo-delete-{}.db", id()));
        let store = Store::at(path.clone()).unwrap();
        let result = audit_for(vec![result_for("pass", "Present", "https://example.com/")]);
        let audit = store.save(&result, "cli").unwrap();
        Connection::open(&path)
            .unwrap()
            .execute("DELETE FROM audits WHERE audit_id=?1", [&audit])
            .unwrap();
        assert!(store.list(None, 100, 0).unwrap().is_empty());
        assert!(store.raw(&audit).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn gzip_exports_reconstruct_text_and_streamed_reports_with_any_key_order() {
        use std::io::Read;

        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        for (pages, late_url) in [
            (1, false),
            (LARGE_CRAWL_PAGES + 1, false),
            (LARGE_CRAWL_PAGES + 1, true),
        ] {
            let mut result = audit_for(vec![result_for("fail", "Missing", "https://example.com/")]);
            result["crawledPages"] = json!(pages);
            if late_url {
                let url = result.as_object_mut().unwrap().shift_remove("url").unwrap();
                result["url"] = url;
            }
            let id = store.save(&result, "cli").unwrap();
            let mut expected = Vec::new();
            crate::reports::write_audit_json(&mut store.report(&id).unwrap(), &mut expected)
                .unwrap();
            for newline in [false, true] {
                let (file, length) = store.spool_gzip_json_report(&id, newline).unwrap();
                assert_eq!(length, file.metadata().unwrap().len());
                let mut decoded = Vec::new();
                GzDecoder::new(file).read_to_end(&mut decoded).unwrap();
                assert_eq!(decoded.ends_with(b"\n"), newline);
                assert!(
                    !decoded
                        .strip_suffix(b"\n")
                        .unwrap_or(&decoded)
                        .contains(&b'\n')
                );
                assert_eq!(
                    serde_json::from_slice::<Value>(&decoded).unwrap(),
                    serde_json::from_slice::<Value>(&expected).unwrap(),
                );
            }
        }
    }

    #[test]
    fn saved_sitemap_counts_survive_dashboard_and_download_projection() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::at(directory.path().join("audits.db"))?;
        let rows = (0..8)
            .map(|page| {
                json!({
                    "ruleId":"crawl-sitemap-non-200","status":"fail","weight":10,"score":0,
                    "message":"Broken sitemap URL","details":{
                        "pageUrl":format!("https://example.com/{page}"),"checkedCount":8,
                        "clientErrorCount":1,"serverErrorCount":0,"redirectCount":0
                    }
                })
            })
            .collect();
        let report = json!({"url":"https://example.com/","timestamp":"2026-11-23T00:00:00.000Z",
            "run":{"scoringVersion":engine::SCORING_VERSION,"crawl":true},"crawledPages":8,
            "categoryResults":[engine::category_result("crawl",rows)]});
        let id = store.save(&report, "dashboard")?;
        let mut bytes = Vec::new();
        store.write_detail(&id, &mut bytes)?;
        let dashboard: Value = serde_json::from_slice(&bytes)?;
        let (file, _) = store.spool_json_report(&id)?.unwrap();
        let download: Value = serde_json::from_reader(file)?;
        for key in ["auditHealth", "auditCoverage"] {
            assert!(dashboard["result"][key].is_string());
            assert!(download["result"].get(key).is_none());
        }
        for report in [dashboard, download] {
            for queue in ["fixQueue", "repairQueue"] {
                let action = &report["result"]["reportSummary"][queue][0];
                assert_eq!(action["affectedUrls"], 1, "{queue}: {action}");
                assert_eq!(action["checkedUrls"], 8);
            }
        }
        Ok(())
    }

    #[test]
    fn compressed_json_download_matches_materialized_report() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let mut result = audit_for(vec![result_for("fail", "Missing", "https://example.com/")]);
        result["crawledPages"] = json!(LARGE_CRAWL_PAGES + 1);
        result["categoryResults"][0]["results"][0]["details"]
            .as_object_mut()
            .unwrap()
            .remove("pageUrl");
        result["extras"]["recorded"] = json!({"nested":[false, {}, [], "</script>", 0.125]});
        let id = store.save(&result, "cli").unwrap();
        let mut materialized = store.report(&id).unwrap();
        let mut expected = Vec::new();
        crate::reports::write_audit_json(&mut materialized, &mut expected).unwrap();
        let (file, length) = store.spool_json_report(&id).unwrap().unwrap();
        assert_eq!(length, file.metadata().unwrap().len());
        let first = std::io::read_to_string(file).unwrap();
        let (repeat, _) = store.spool_json_report(&id).unwrap().unwrap();
        assert_eq!(first, std::io::read_to_string(repeat).unwrap());
        let download: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(
            download,
            serde_json::from_slice::<Value>(&expected).unwrap()
        );
        assert_eq!(
            download["result"]["reportSummary"]["fixQueue"][0]["affectedUrls"],
            1
        );
    }

    #[test]
    fn compressed_json_download_resolves_late_url_while_streaming() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let mut result = audit_for(vec![result_for("fail", "Missing", "https://example.com/")]);
        result["crawledPages"] = json!(LARGE_CRAWL_PAGES + 1);
        let peers: Vec<_> = (0..4096)
            .map(|n| format!("https://example.com/صفحه/{n}"))
            .collect();
        let details = &mut result["categoryResults"][0]["results"][0]["details"];
        details["sameTitleUrls"] = json!(peers);
        details["pageType"] = json!("article");
        details["nested"] = json!({"sameTitleUrls":[0,5],"observations":peers});
        result["extras"]["custom"] =
            json!({"extractions":[{"pages":[{"url":"https://example.com/"}]}]});
        result["extras"]["linkScores"] = json!({"https://example.com/":73.5});
        let url = result.as_object_mut().unwrap().shift_remove("url").unwrap();
        result["url"] = url;
        let id = store.save(&result, "cli").unwrap();
        let (file, _) = store.spool_json_report(&id).unwrap().unwrap();
        let streamed: Value = serde_json::from_reader(file).unwrap();
        let mut expected = store.report(&id).unwrap();
        assert_eq!(expected["result"], result);
        let mut bytes = Vec::new();
        crate::reports::write_audit_json(&mut expected, &mut bytes).unwrap();
        let mut dashboard = Vec::new();
        store.write_detail(&id, &mut dashboard).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&dashboard).unwrap(),
            store.detail(&id).unwrap()
        );
        assert_eq!(streamed, serde_json::from_slice::<Value>(&bytes).unwrap());
    }

    #[test]
    fn large_audit_roundtrips_with_queryable_inventory_and_cascading_delete() {
        let path = std::env::temp_dir().join(format!("sonjoo-large-audit-{}.db", id()));
        let store = Store::at(path.clone()).unwrap();
        let mut result = audit_for(vec![result_for("fail", "Missing", "https://example.com/")]);
        result["crawledPages"] = json!(10_000);
        result["run"] = json!({"maxPages":10_000,"crawl":true});
        result["completionState"] = json!("completed");
        let url = "https://example.com/";
        let evidence = json!({"headings":{"items":[{"level":1,"text":"Home"}]}});
        result["extras"]["crawlIndex"] = json!({"scope":{"mode":"crawl"},
            "rows":[{"url":url,"status":200}],"details":{(url):evidence}});
        let audit_id = store.save(&result, "cli").unwrap();
        assert_eq!(store.raw(&audit_id).unwrap(), result);
        let source = store.inventory_source(&audit_id, true).unwrap().unwrap();
        let mut inventory = source.header.clone();
        inventory["rows"] = json!([]);
        source
            .visit("rows", |row| {
                inventory["rows"].as_array_mut().unwrap().push(row.clone());
                Ok(())
            })
            .unwrap();
        let run = source.run.clone();
        drop(source);
        assert_eq!(inventory["rows"], result["extras"]["crawlIndex"]["rows"]);
        assert!(inventory.get("details").is_none());
        assert_eq!(run, result["run"]);
        let (projection, _) = store
            .crawl_url_detail(
                &audit_id,
                Request {
                    url,
                    section: Section::Overview,
                    offset: 0,
                    limit: 25,
                },
            )
            .unwrap();
        assert_eq!(projection.evidence, evidence);
        let report = store
            .professional_report(&audit_id, Some("core-title-present"), ExportInventory::All)
            .unwrap();
        let issue = report.issue.unwrap();
        assert_eq!(issue.affected_urls, 1);
        issue
            .for_each_row(|row| {
                assert_eq!(row["pageUrl"], url);
                assert_eq!(row["message"], "Missing");
                Ok(())
            })
            .unwrap();
        let exported = report.inventory.unwrap().snapshot();
        assert_eq!(exported["rows"][0]["url"], url);
        assert!(exported.get("details").is_none());
        let db = store.connection().unwrap();
        let summary: String = db.query_row("SELECT json_extract(result,'$.completionState') FROM native_audits WHERE audit_id=?1", [&audit_id], |row| row.get(0)).unwrap();
        assert_eq!(summary, "completed");
        let compressed_evidence: bool = db
            .query_row(
                "SELECT json_type(result,'$.extras.crawlIndex.details') IS NULL
              AND (SELECT COUNT(*) FROM native_crawl_url_evidence WHERE audit_id=?1)=1
             FROM native_audits WHERE audit_id=?1",
                [&audit_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(compressed_evidence);
        assert!(store.delete(&audit_id).unwrap());
        let remaining: i64 = db
            .query_row("SELECT COUNT(*) FROM native_audit_chunks", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(remaining, 0);
        let evidence_rows: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM native_crawl_url_evidence",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(evidence_rows, 0);
        drop(db);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn domains_uses_saved_comparison_and_completed_history() {
        let path = std::env::temp_dir().join(format!("seo-domains-{}.db", id()));
        let store = Store::at(path.clone()).unwrap();
        let mut latest = audit_for(vec![result_for("pass", "Present", "https://example.com/")]);
        latest["timestamp"] = json!("2026-11-24T00:00:00.000Z");
        let latest_id = store.save(&latest, "cli").unwrap();
        let mut older = latest.clone();
        older["timestamp"] = json!("2026-11-23T00:00:00.000Z");
        older["overallScore"] = json!(25);
        store
            .save_record("older", &older, "cli", None, None)
            .unwrap();
        let domain = &store.domains().unwrap()[0];
        assert_eq!(domain["auditCount"], 2);
        assert_eq!(domain["latest"]["auditId"], latest_id);
        for key in ["scoreDelta", "regressedRules", "improvedRules"] {
            assert!(
                domain[key].is_null(),
                "{key} must stay null without a saved comparison"
            );
        }
        let c = store.connection().unwrap();
        c.execute("INSERT INTO audit_comparisons(current_audit_id,previous_audit_id,domain,score_delta,new_issues_count,fixed_issues_count)SELECT a.id,b.id,a.domain,7,3,2 FROM audits a,audits b WHERE a.audit_id=?1 AND b.audit_id='older'", [&latest_id]).unwrap();
        let mut incomplete = latest.clone();
        incomplete["timestamp"] = json!("2026-11-25T00:00:00.000Z");
        store
            .save_record("incomplete", &incomplete, "cli", None, None)
            .unwrap();
        c.execute(
            "UPDATE audits SET status='failed' WHERE audit_id='incomplete'",
            [],
        )
        .unwrap();
        let domain = &store.domains().unwrap()[0];
        assert_eq!(domain["auditCount"], 2);
        assert_eq!(domain["latest"]["auditId"], latest_id);
        assert_eq!(domain["scoreDelta"], 7);
        assert_eq!(domain["regressedRules"], 3);
        assert_eq!(domain["improvedRules"], 2);
        assert_eq!(domain["sparkline"], json!([25, 75]));
        assert_eq!(store.trend("example.com", 10).unwrap().len(), 2);
        drop(c);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn history_projects_archived_bounds_without_rewriting_the_report() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let mut report = audit_for(vec![result_for("fail", "Missing", "https://example.com/")]);
        report["run"]["scoringVersion"] = json!(11);
        report["scoreHeadlineAvailable"] = json!(false);
        report["scoreReliability"] = json!({
            "state":"incomplete","lowerBound":0.049999999999999996,"upperBound":95.
        });
        let id = store.save(&report, "cli").unwrap();
        let list = store.list(None, 1, 0).unwrap();
        let domains = store.domains().unwrap();
        let trend = store.trend("example.com", 1).unwrap();
        for row in [&list[0], &domains[0]["latest"], &trend[0]] {
            assert_eq!(row["scoreReliability"], report["scoreReliability"]);
            assert_eq!(row["scoreHeadlineAvailable"], false);
        }
        let envelope = store.detail(&id).unwrap();
        assert!(envelope["audit"].get("scoreReliability").is_none());
        assert_eq!(
            envelope["result"]["scoreReliability"],
            report["scoreReliability"]
        );
        assert_eq!(store.raw(&id).unwrap(), report);
    }

    #[test]
    fn historical_trends_preserve_measured_zero_and_skip_unmeasured_zero() {
        let url = "https://example.com/";
        for version in [8, 9] {
            let directory = tempfile::tempdir().unwrap();
            let store = Store::at(directory.path().join("audits.db")).unwrap();
            let save = |day, score, status| {
                let mut report = audit_for(vec![result_for(status, "Title observation", url)]);
                report["timestamp"] = json!(format!("2026-11-{day}T00:00:00.000Z"));
                report["run"] = json!({"scoringVersion":version,"crawl":false});
                report["overallScore"] = json!(score);
                store.save(&report, "cli").unwrap()
            };
            let unavailable = save(21, 0, "not-measured");
            let passing = save(22, 100, "pass");
            let domain = &store.domains().unwrap()[0];
            assert!(domain["scoreDelta"].is_null());
            assert_eq!(domain["sparkline"], json!([100]));
            assert_eq!(store.raw(&unavailable).unwrap()["overallScore"], 0);
            assert!(store.compare(&passing, Some(&unavailable)).unwrap()["scoreDelta"].is_null());

            let measured_zero = save(23, 0, "fail");
            let domain = &store.domains().unwrap()[0];
            assert_eq!(domain["scoreDelta"], -100);
            assert_eq!(domain["sparkline"], json!([100, 0]));
            assert_eq!(domain["latest"]["auditId"], measured_zero);
            let trend = store.trend("example.com", 10).unwrap();
            assert_eq!(
                trend
                    .iter()
                    .map(|row| row["score"].clone())
                    .collect::<Vec<_>>(),
                vec![Value::Null, json!(100), json!(0)]
            );
        }
    }

    #[test]
    fn history_preserves_legacy_scores_and_keeps_model_changes_out_of_deltas() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let url = "https://example.com/";
        let prior = json!({
            "url":url,"timestamp":"2026-11-23T00:00:00.000Z","overallScore":65,
            "run":{"scoringVersion":8,"crawl":false},
            "crawledPages":1,"categoryResults":[{"categoryId":"geo","score":65,"failCount":1,
                "results":[{"ruleId":"geo-semantic-html","status":"fail","score":0,"weight":20,
                    "message":"Old scored finding","details":{"pageUrl":url}}]}],
        });
        store
            .save_record("prior", &prior, "cli", None, None)
            .unwrap();

        let current = json!({
            "url":url,"timestamp":"2026-11-24T00:00:00.000Z","overallScore":null,
            "run":{"scoringVersion":engine::SCORING_VERSION,"crawl":false,"scoringRulesSelected":false},
            "crawledPages":1,"categoryResults":[{"categoryId":"geo","score":null,"advisoryCount":1,
                "results":[{"ruleId":"geo-semantic-html","status":"pass","score":null,"weight":0,
                    "advisory":true,"message":"Landmark observed","details":{"pageUrl":url}},
                    {"ruleId":"geo-llms-txt","status":"not-measured","score":null,"weight":0,
                    "advisory":true,"reason":"not-applicable","message":"Optional file absent",
                    "details":{"pageUrl":url}}]}],
        });
        store
            .save_record("current", &current, "cli", None, None)
            .unwrap();
        assert_eq!(store.raw("prior").unwrap(), prior);
        assert_eq!(store.raw("current").unwrap(), current);

        let details = store.detail("current").unwrap();
        assert!(details["audit"]["overallScore"].is_null());
        let category = &details["result"]["categoryResults"][0];
        assert!(category["score"].is_null());
        assert_eq!(category["results"][0]["measuredPages"], 1);
        assert_eq!(category["results"][0]["notMeasured"], false);
        assert!(category["results"][0]["points"].is_null());
        for (rule, unavailable) in [("geo-semantic-html", false), ("geo-llms-txt", true)] {
            let pages = store
                .indexed_rule_pages("current", rule, None, None, 20, 0)
                .unwrap()
                .unwrap();
            assert!(pages["pages"][0]["score"].is_null());
            assert_eq!(pages["pages"][0]["notMeasured"], unavailable);
            assert_eq!(pages["pages"][0]["advisory"], true);
            if unavailable {
                assert_eq!(pages["pages"][0]["reason"], "not-applicable");
            }
        }

        let domain = &store.domains().unwrap()[0];
        assert_eq!(domain["scoringModelChanged"], true);
        assert!(domain["scoreDelta"].is_null());
        assert_eq!(domain["sparkline"], json!([]));
        assert_eq!(domain["improvedRules"], 0);
        let trend = store.trend("example.com", 10).unwrap();
        assert_eq!(trend[0]["scoringVersion"], 8);
        assert_eq!(trend[0]["score"], 65);
        assert_eq!(trend[1]["scoringVersion"], engine::SCORING_VERSION);
        assert!(trend[1]["score"].is_null());
        let comparison = store.compare("current", Some("prior")).unwrap();
        assert_eq!(
            comparison,
            store.compare_dashboard("current", Some("prior")).unwrap()
        );
        assert_eq!(comparison["scoringModelChanged"], true);
        assert_eq!(comparison["comparisonCoverage"]["comparable"], false);
        assert!(comparison["scoreDelta"].is_null());
        assert_eq!(comparison["categoryDeltas"][0]["previousScore"], 65);
        assert_eq!(
            comparison["categoryDeltas"][0]["currentState"],
            "evidence-only"
        );
        assert!(comparison["categoryDeltas"][0]["delta"].is_null());
        assert_eq!(comparison["rules"]["improved"], json!([]));

        let mut repeat = current;
        repeat["timestamp"] = json!("2026-11-25T00:00:00.000Z");
        repeat["categoryResults"][0]["results"][0]["status"] = json!("warn");
        store
            .save_record("repeat", &repeat, "cli", None, None)
            .unwrap();
        let comparison = store.compare("repeat", Some("current")).unwrap();
        assert_eq!(comparison["scoringModelChanged"], false);
        assert!(comparison["scoreDelta"].is_null());
        assert_eq!(comparison["rules"]["regressed"], json!([]));
        assert_eq!(
            comparison["evidenceChanges"]["regressed"][0]["ruleId"],
            "geo-semantic-html"
        );
    }

    #[test]
    fn model_nine_archive_keeps_its_score_when_a_new_model_is_saved() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let url = "https://example.test/";
        let model_nine = json!({
            "url":url,"timestamp":"2026-11-23T00:00:00.000Z","overallScore":92,
            "completionState":"completed","crawledPages":LARGE_CRAWL_PAGES+1,
            "run":{"scoringVersion":9,"crawl":true},
            "categoryResults":[{"categoryId":"core","score":92,"failCount":1,
                "results":[{"ruleId":"core-title-present","status":"fail","score":0,"weight":25,
                    "message":"Title absent from the source document",
                    "details":{"pageUrl":url,"documentSource":"response"}}]}]
        });
        store
            .save_record("model-nine", &model_nine, "dashboard", None, None)
            .unwrap();
        let old_detail = store.detail("model-nine").unwrap();

        let mut next_model = model_nine.clone();
        next_model["timestamp"] = json!("2026-11-24T00:00:00.000Z");
        next_model["run"]["scoringVersion"] = json!(10);
        next_model["overallScore"] = json!(77);
        next_model["categoryResults"][0]["score"] = json!(77);
        next_model["scoringImpact"] = json!({"core-title-present": 23.});
        next_model["scoreReliability"] = json!({"state":"measured","measuredPages":1});
        store
            .save_record("next-model", &next_model, "dashboard", None, None)
            .unwrap();

        assert_eq!(store.raw("model-nine").unwrap(), model_nine);
        assert_eq!(store.detail("model-nine").unwrap(), old_detail);
        assert_eq!(store.raw("next-model").unwrap(), next_model);
        let projected = &store.detail("next-model").unwrap()["result"];
        assert_eq!(
            projected["scoreReliability"],
            next_model["scoreReliability"]
        );
        assert_eq!(projected["categoryResults"][0]["results"][0]["points"], 23.);
        assert_eq!(
            projected["reportSummary"]["fixQueue"][0]["estimatedPoints"],
            23.
        );
        assert_eq!(
            projected["reportSummary"]["lostPointsByCategory"],
            json!([])
        );
        let comparison = store
            .compare_dashboard("next-model", Some("model-nine"))
            .unwrap();
        assert_eq!(comparison["scoringModelChanged"], true);
        assert_eq!(comparison["previous"]["overallScore"], 92);
        assert_eq!(comparison["current"]["overallScore"], 77);
        assert!(comparison["scoreDelta"].is_null());
        assert!(comparison["categoryDeltas"][0]["delta"].is_null());
        assert_eq!(store.domains().unwrap()[0]["sparkline"], json!([77]));
        for (id, model, expected) in [("model-nine", 9, 92.), ("next-model", 10, 77.)] {
            let summary = store.agent_summary(id).unwrap();
            assert_eq!(summary["schemaVersion"], 3);
            assert_eq!(summary["scoringVersion"], model);
            assert_eq!(summary["score"], expected);
        }
    }

    #[test]
    fn model_ten_comparison_requires_known_unchanged_eligibility_scope() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let entry = "https://example.test/";
        let nested = "https://example.test/other";
        let mut result = json!({
            "url":entry,"timestamp":"2026-11-23T00:00:00.000Z","overallScore":50,
            "completionState":"completed","crawledPages":2,
            "coverage":{"pages":[entry,nested],"detail":"per-page","measured":2},
            "run":{"scoringVersion":engine::SCORING_VERSION,"crawl":true},
            "scoringCategoryWeights":{"core":1},
            "scoreReliability":{"state":"measured","measuredPages":2,"notApplicablePages":0},
            "categoryResults":[{"categoryId":"core","score":50,"passCount":1,"failCount":1,
                "results":[{"ruleId":"core-title-present","status":"pass","score":100,"weight":1,
                    "message":"Title present","details":{"pageUrl":entry}},
                {"ruleId":"core-title-present","status":"fail","score":0,"weight":1,
                    "message":"Title missing","details":{"pageUrl":nested}}]}]
        });
        store
            .save_record("both", &result, "cli", None, None)
            .unwrap();
        result["timestamp"] = json!("2026-11-24T00:00:00.000Z");
        result["overallScore"] = json!(100);
        result["categoryResults"][0]["score"] = json!(100);
        result["scoreReliability"] =
            json!({"state":"measured","measuredPages":1,"notApplicablePages":1});
        store
            .save_record("excluded", &result, "cli", None, None)
            .unwrap();
        assert_eq!(store.raw("excluded").unwrap()["overallScore"], 100);
        for comparison in [
            store.compare("excluded", Some("both")).unwrap(),
            store.compare_dashboard("excluded", Some("both")).unwrap(),
        ] {
            assert!(comparison["scoreDelta"].is_null());
            assert!(comparison["categoryDeltas"][0]["delta"].is_null());
            assert_eq!(comparison["comparisonCoverage"]["comparable"], false);
        }
        assert!(store.domains().unwrap()[0]["scoreDelta"].is_null());
    }

    #[test]
    fn weighted_and_prototype_reports_do_not_compare_even_with_the_same_version() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let url = "https://example.test/";
        let mut report = json!({
            "url":url,"timestamp":"2026-11-23T00:00:00.000Z","overallScore":60,
            "completionState":"completed","crawledPages":1,
            "coverage":{"pages":[url],"detail":"per-page","measured":1},
            "run":{"scoringVersion":engine::SCORING_VERSION,"crawl":true},
            "scoreReliability":{"state":"measured","measuredPages":1,"notApplicablePages":0},
            "categoryResults":[{"categoryId":"core","score":60,"warnCount":1,
                "results":[{"ruleId":"core-title-present","status":"warn","score":50,"weight":1,
                    "message":"Evaluate","details":{"pageUrl":url}}]}]
        });
        store
            .save_record("prototype", &report, "cli", None, None)
            .unwrap();
        report["timestamp"] = json!("2026-11-24T00:00:00.000Z");
        report["overallScore"] = json!(77);
        report["categoryResults"][0]["score"] = json!(77);
        report["scoringCategoryWeights"] = json!({"core":1});
        store
            .save_record("weighted", &report, "cli", None, None)
            .unwrap();
        let comparison = store.compare("weighted", Some("prototype")).unwrap();
        assert_eq!(comparison["scoringModelChanged"], true);
        assert!(comparison["scoreDelta"].is_null());
        assert!(comparison["categoryDeltas"][0]["delta"].is_null());
        let history = store.domains().unwrap();
        assert_eq!(history[0]["scoringModelChanged"], true);
        assert!(history[0]["scoreDelta"].is_null());
        assert_eq!(history[0]["sparkline"], json!([77]));
    }

    #[test]
    fn existing_indexed_database_preserves_raw_status_and_diagnostic_score_role() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("audits.db");
        let old_schema = AUDIT_SCHEMA.replace(
            "advisory INTEGER,\n      scoring_role INTEGER",
            "advisory INTEGER",
        );
        assert_ne!(old_schema, AUDIT_SCHEMA);
        Connection::open(&path)
            .unwrap()
            .execute_batch(&old_schema)
            .unwrap();
        let store = Store::at(path).unwrap();
        let url = "https://example.test/";
        let report = json!({
            "url":url,"overallScore":80,"crawledPages":1,
            "run":{"scoringVersion":engine::SCORING_VERSION,"crawl":false},
            "scoringCategoryWeights":{"core":1},
            "categoryResults":[{"categoryId":"security","score":null,
                "results":[{"ruleId":"security-https","status":"warn","score":null,"weight":0,
                    "scoringRole":"diagnostic","message":"Review the evidence","details":{"pageUrl":url}}]}]
        });
        let id = store.save(&report, "dashboard").unwrap();
        let indexed = store
            .indexed_rule_pages(&id, "security-https", None, None, 10, 0)
            .unwrap()
            .unwrap();
        assert_eq!(
            indexed,
            crate::reports::rule_pages_json(&report, "security-https", None, None, 0, 10)
        );
        assert_eq!(indexed["pages"][0]["status"], "warn");
        assert_eq!(indexed["pages"][0]["scoringRole"], "diagnostic");
        assert!(indexed["pages"][0]["score"].is_null());
        assert_eq!(store.raw(&id).unwrap(), report);
    }

    #[test]
    fn saved_comparisons_match_executed_source_goldens() {
        let golden: Value =
            serde_json::from_str(include_str!("../tests/fixtures/comparison-reference.json"))
                .unwrap();
        for case in golden["cases"].as_array().unwrap() {
            let path = std::env::temp_dir().join(format!("seo-comparison-{}.db", id()));
            let store = Store::at(path.clone()).unwrap();
            store
                .save_record("before", &case["before"], "cli", None, None)
                .unwrap();
            store
                .save_record("after", &case["after"], "cli", None, None)
                .unwrap();
            let c = store.connection().unwrap();
            let actual = c.query_row("SELECT score_delta,category_deltas_json,new_issues_count,fixed_issues_count FROM audit_comparisons ORDER BY id DESC LIMIT 1", [], |r| Ok(json!({"scoreDelta":r.get::<_,i64>(0)?,"categoryDeltas":serde_json::from_str::<Value>(&r.get::<_,String>(1)?).unwrap(),"newIssuesCount":r.get::<_,i64>(2)?,"fixedIssuesCount":r.get::<_,i64>(3)?}))).unwrap();
            assert_eq!(actual, case["expected"], "{}", case["name"]);
            let before = c
                .query_row("SELECT count(*) FROM audit_comparisons", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap();
            let mut first = store.compare("after", Some("before")).unwrap();
            assert!(!first["engineChanged"].as_bool().unwrap());
            c.execute(
                "UPDATE audits SET engine_version=NULL WHERE audit_id='before'",
                [],
            )
            .unwrap();
            first = store.compare("after", Some("before")).unwrap();
            assert!(!first["engineChanged"].as_bool().unwrap());
            assert_eq!(first["categoryDeltas"], case["expected"]["categoryDeltas"]);
            assert_eq!(
                c.query_row("SELECT count(*) FROM audit_comparisons", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                before,
                "comparison reads must not store rows"
            );
            drop(c);
            let _ = std::fs::remove_file(path);
        }
    }
    #[test]
    fn url_findings_survive_deletion_after_inventory_read() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::at(directory.path().join("audits.db"))?;
        let url = "https://example.com/";
        let request = Request {
            url,
            section: Section::Findings,
            offset: 1,
            limit: 1,
        };
        let mut report = audit_for(vec![
            result_for("fail", "First", url),
            result_for("warn", "Second", url),
        ]);
        report["extras"]["crawlIndex"] = json!({"rows":[{"url":url}]});
        let mut db = store.connection()?;
        for indexed in [true, false] {
            if !indexed {
                report["crawledPages"] = json!(LARGE_CRAWL_PAGES + 1);
            }
            let id = store.save(&report, "test")?;
            if !indexed {
                db.execute(
                    "UPDATE audits SET extras_json=json_remove(extras_json, '$._rulePageRows') WHERE audit_id=?1",
                    [&id],
                )?;
            }
            let snapshot = db.transaction()?;
            assert!(crawl_url_inventory(&snapshot, &id, request)?.row.is_some());
            assert!(store.delete(&id)?);
            assert_eq!(
                indexed_url_findings(&snapshot, &id, request)?.is_some(),
                indexed
            );
            let findings = Store::url_findings(&snapshot, &id, request)?;
            assert_eq!(findings.total, 2);
            assert_eq!(findings.items.len(), 1);
            assert_eq!(findings.items[0]["message"], "Second");
        }
        Ok(())
    }

    #[test]
    fn report_snapshot_survives_deletion_by_another_connection() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::at(directory.path().join("audits.db"))?;
        let report = audit_for(vec![result_for("pass", "Title", "https://example.com/")]);
        let id = store.save(&report, "test")?;
        let mut connection = store.connection()?;
        let snapshot = connection.transaction()?;
        assert_eq!(audit_history_row(&snapshot, &id)?["auditId"], id);

        assert!(store.delete(&id)?);
        assert!(store.raw(&id).is_err());
        assert_eq!(
            Store::read_snapshot(&snapshot, &id, Store::decode_report)?,
            report
        );
        assert!(Store::comparison_detail(&snapshot, &id, None)?.is_object());
        snapshot.commit()?;
        assert!(!connection.prepare("PRAGMA foreign_key_check")?.exists([])?);
        Ok(())
    }

    #[test]
    fn storage_round_trip_and_delete() {
        let path = std::env::temp_dir().join(format!("seo-rust-{}.db", id()));
        let s = Store::at(path.clone()).unwrap();
        let r = json!({"url":"https://example.com","timestamp":engine::now(),"overallScore":75,"crawledPages":1,"categoryResults":[],"coverage":{"pages":["https://example.com"],"detail":"per-page"}});
        let id = s.save(&r, "cli").unwrap();
        assert_eq!(s.raw(&id).unwrap(), r);
        assert_eq!(s.detail(&id).unwrap()["audit"]["overallScore"], 75);
        assert!(s.delete(&id).unwrap());
        assert!(s.raw(&id).is_err());
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn crawl_inventory_visits_every_stored_row() {
        let path = std::env::temp_dir().join(format!("sonjoo-inventory-{}.db", id()));
        let store = Store::at(path.clone()).unwrap();
        let mut result = audit_for(Vec::new());
        result["run"] = json!({"maxPages": 1000});
        result["extras"]["crawlIndex"] = json!({
            "available": true,
            "rows": (0..1000).map(|i| json!({
                "url": format!("https://example.com/{i}/{}", "a".repeat(1024)),
                "httpStatus": 200,
            })).collect::<Vec<_>>()
        });
        let audit_id = store.save(&result, "cli").unwrap();
        let source = store.inventory_source(&audit_id, true).unwrap().unwrap();
        let mut inventory = source.header.clone();
        inventory["rows"] = json!([]);
        source
            .visit("rows", |row| {
                inventory["rows"].as_array_mut().unwrap().push(row.clone());
                Ok(())
            })
            .unwrap();
        let run = source.run.clone();
        drop(source);
        assert_eq!(inventory, result["extras"]["crawlIndex"]);
        assert_eq!(run, result["run"]);
        assert_eq!(
            store.list(None, 1, 0).unwrap()[0]["hasCrawlInventory"],
            true
        );
        let _ = std::fs::remove_file(path);
    }
    fn result_for(status: &str, message: &str, url: &str) -> Value {
        json!({"ruleId":"core-title-present","status":status,"score":if status=="fail"{0}else if status=="pass"{100}else{50},"message":message,"weight":if status=="not-measured"{0}else{25},"details":{"pageUrl":url}})
    }
    fn audit_for(results: Vec<Value>) -> Value {
        json!({"url":"https://example.com/","overallScore":75,"timestamp":"2026-11-23T00:00:00.000Z","crawledPages":results.len(),"categoryResults":[engine::category_result("core",results)],"coverage":{"pages":["https://example.com/"],"detail":"per-page"}})
    }

    #[test]
    fn failure_index_preserves_existing_results_and_counts_each_rule_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::at(dir.path().join("audits.db"))?;
        let report = audit_for(vec![
            result_for("fail", "Missing", "https://example.com/a"),
            result_for("fail", "Missing", "https://example.com/b"),
            result_for("warn", "Short", "https://example.com/c"),
        ]);
        let saved = store.save(&report, "cli")?;
        store.connection()?.execute_batch(
            "DROP INDEX idx_results_fail;
             CREATE INDEX idx_results_status ON audit_results(audit_id, status);",
        )?;
        let db = store.connection()?;
        let fixed = store.save(
            &audit_for(vec![result_for("pass", "OK", "https://example.com/a")]),
            "cli",
        )?;
        let id = |audit: &str| {
            db.query_row("SELECT id FROM audits WHERE audit_id=?", [audit], |r| {
                r.get::<_, i64>(0)
            })
        };
        assert_eq!(
            changed_issue_count(&db, id(&saved)?, id(&fixed)?, false)?,
            1
        );
        assert_eq!(store.raw(&saved)?, report);
        let rule = "core-title-present";
        for (status, offset) in [("fail", 1), ("warn", 0), ("pass", 0), ("issues", 1)] {
            assert_eq!(
                store.indexed_rule_pages(&saved, rule, Some(status), None, 1, offset)?,
                Some(crate::reports::rule_pages_json(
                    &report,
                    rule,
                    Some(status),
                    None,
                    offset,
                    1
                ))
            );
        }
        let (old, partial): (bool, bool) = db.query_row(
            "SELECT count(*) FILTER (WHERE name='idx_results_status'),
             count(*) FILTER (WHERE name='idx_results_fail' AND partial)
             FROM pragma_index_list('audit_results')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert!(!old && partial);
        Ok(())
    }

    #[test]
    fn validation_evidence_keeps_exact_urls_and_history_excludes_scoped_scores() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let url = "https://example.com/page?q=a%26b";
        let near = "https://example.com/page?q=ab";
        let mut failure = result_for("fail", "Original failure", url);
        failure["details"]["uncheckedTargets"] = json!(2);
        let mut original = audit_for(vec![failure, result_for("pass", "Other page", near)]);
        original["run"] = engine::AuditOptions::default().profile();
        original["page"] = json!({"responseStatus":200,"documentUrl":url});
        let first = store.save(&original, "dashboard").unwrap();
        let record = store.validation_record(&first).unwrap().unwrap();
        assert!(record.exact);
        let mut coverage = record.report["coverage"].clone();
        if coverage["pages"].is_array() {
            coverage["pages"] = json!(record.index.covered().unwrap());
        }
        assert_eq!(coverage, original["coverage"]);
        assert_eq!(record.report["page"], original["page"]);
        let mut rows = Vec::new();
        store
            .validation_evidence(
                record.number,
                &["core-title-present"],
                Some(url),
                &mut |row| {
                    rows.push(row.clone());
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["details"]["pageUrl"], url);
        assert_eq!(rows[0]["details"]["uncheckedTargets"], 2);

        let mut validation = audit_for(vec![result_for("pass", "Rechecked", url)]);
        validation["timestamp"] = json!("2026-11-24T00:00:00.000Z");
        validation["overallScore"] = json!(100);
        validation["extras"]["fixValidation"] =
            json!({"baselineAuditId":first,"outcome":{"status":"resolved"}});
        let check = store.save(&validation, "validation").unwrap();
        assert_eq!(
            store.validations_for(&first).unwrap().unwrap()[0]["auditId"],
            check
        );
        assert_eq!(store.list(None, 1, 0).unwrap()[0]["auditId"], check);
        assert_eq!(
            store.list_ordinary(None, Some("completed"), 1, 0).unwrap()[0]["auditId"],
            first
        );
        assert_eq!(store.trend("example.com", 1).unwrap()[0]["auditId"], first);
        assert_eq!(store.raw(&first).unwrap(), original);

        let mut later = original.clone();
        later["timestamp"] = json!("2026-11-25T00:00:00.000Z");
        let latest = store.save(&later, "dashboard").unwrap();
        assert_eq!(
            store.compare(&latest, None).unwrap()["previous"]["auditId"],
            first
        );
    }

    #[test]
    fn compressed_validation_baselines_keep_coverage_in_the_native_row() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let mut report = audit_for(vec![result_for(
            "fail",
            "Original failure",
            "https://example.com/",
        )]);
        report["crawledPages"] = json!(1_001);
        report["coverage"]["measured"] = json!(1);
        let id = store.save(&report, "dashboard").unwrap();
        let record = store.validation_record(&id).unwrap().unwrap();
        assert_eq!(record.report["coverage"]["measured"], 1);
        assert_eq!(
            json!(record.index.covered().unwrap()),
            report["coverage"]["pages"]
        );
    }

    #[test]
    fn project_notes_survive_reopening_and_reject_stale_writes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("audits.db");
        let store = Store::at(path.clone()).unwrap();
        let input = json!({"revision":0,"data":[{"title":"Review"}]});
        store.project_notes("a.test", "", &input).unwrap();
        let reopened = Store::at(path).unwrap();
        assert_eq!(
            reopened.project_notes("a.test", "", &Value::Null).unwrap()["data"],
            input["data"]
        );
        assert!(reopened.project_notes("a.test", "", &input).is_err());
        for (domain, url) in [("b.test", ""), ("a.test", "https://a.test/p")] {
            assert_eq!(
                reopened.project_notes(domain, url, &Value::Null).unwrap()["revision"],
                0
            );
        }
        let page = "https://a.test/p?token=private";
        let empty = json!({"revision":0,"data":""});
        reopened.project_notes("a.test", page, &empty).unwrap();
        let db = reopened.connection().unwrap();
        let count = |sql| db.query_row(sql, [], |row| row.get::<_, usize>(0)).unwrap();
        assert_eq!(count("SELECT count(*) FROM project_notes"), 1);
        reopened
            .project_notes("a.test", page, &json!({"revision":0,"data":"green"}))
            .unwrap();
        assert_eq!(
            count("SELECT count(*) FROM project_notes WHERE url_hash LIKE '%private%'"),
            0
        );
        assert_eq!(
            reopened
                .project_notes("a.test", page, &Value::Null)
                .unwrap()["data"],
            "green"
        );
        reopened.clear().unwrap();
        assert_eq!(
            reopened.project_notes("a.test", "", &Value::Null).unwrap()["revision"],
            0
        );
    }

    #[test]
    fn clearing_the_store_removes_saved_data_and_schedule_history() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().join("audits.db")).unwrap();
        let result = audit_for(vec![result_for("fail", "missing", "https://example.com/")]);
        let first = store.save(&result, "cli").unwrap();
        store.save(&result, "cli").unwrap();
        let connection = store.connection().unwrap();
        connection.execute(
            "INSERT INTO crawl_schedules(id, domain, origin, url, options, source_audit_id, interval_hours, next_at)
             VALUES (1, 'example.com', 'https://example.com', 'https://example.com/', '{}', ?1, 24, 0)",
            [&first],
        ).unwrap();
        connection.execute(
            "INSERT INTO crawl_schedule_runs(schedule_id,due_at,status,audit_id) VALUES (1,0,'completed',?1)",
            [&first],
        ).unwrap();
        store.clear().unwrap();
        for table in [
            "audits",
            "native_audits",
            "native_audit_archives",
            "native_audit_chunks",
            "audit_results",
            "audit_categories",
            "audit_comparisons",
            "crawl_schedules",
            "crawl_schedule_runs",
        ] {
            let count: u64 = connection
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "{table}");
        }
        let next = store.save(&result, "cli").unwrap();
        assert_eq!(store.raw(&next).unwrap(), result);
    }
    #[test]
    fn aggregate_matches_upstream_worst_first_and_sample_contract() {
        let raw = audit_for(vec![
            result_for("pass", "present", "https://example.com/a"),
            result_for("fail", "first missing", "https://example.com/b"),
            result_for("fail", "second missing", "https://example.com/c"),
            result_for("not-measured", "unread", "https://example.com/d"),
        ]);
        let value = detail(raw, json!({}));
        let r = &value["result"]["categoryResults"][0]["results"][0];
        assert_eq!(r["message"], "first missing");
        assert_eq!(r["weight"], 1);
        assert_eq!(r["totalPages"], 4);
        assert_eq!(r["measuredPages"], 3);
        assert_eq!(r["affectedPages"], 2);
        assert_eq!(r["samplePages"].as_array().unwrap().len(), 4);
        assert_eq!(r["samplePages"][0]["pageUrl"], "https://example.com/b");
        assert_eq!(r["samplePages"][3]["status"], "not-measured");
    }
    #[test]
    fn aggregate_reads_authoritative_impacts_without_recalculating_archives() {
        let url = "https://example.com/";
        let mut raw = audit_for(vec![result_for("fail", "missing", url)]);
        raw["overallScore"] = json!(0);
        raw["categoryResults"].as_array_mut().unwrap().extend([
            engine::category_result(
                "js",
                vec![
                    json!({"ruleId":"js-rendered-canonical","status":"not-measured",
                    "weight":0,"reason":"needs-render","details":{"pageUrl":url}}),
                ],
            ),
            engine::category_result("technical", vec![]),
        ]);
        raw["run"]["scoringVersion"] = json!(engine::SCORING_VERSION);
        raw["scoringCategoryWeights"] = json!({"core":1});
        raw["scoringImpact"] = json!({"core-title-present":37.5});
        let current = detail(raw.clone(), json!({}));
        let points = "/result/categoryResults/0/results/0/points";
        let fix = "/result/reportSummary/fixQueue/0/estimatedPoints";
        assert_eq!(current.pointer(points), Some(&json!(37.5)));
        assert_eq!(current.pointer(points), current.pointer(fix));
        assert_eq!(current["result"]["overallScore"], 0);
        assert_eq!(
            current["result"]["reportSummary"]["fixQueue"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        raw.as_object_mut()
            .unwrap()
            .remove("scoringCategoryWeights");
        raw.as_object_mut().unwrap().remove("scoringImpact");
        raw["run"]["scoringVersion"] = json!(8);
        let previous = detail(raw.clone(), json!({}));
        assert_eq!(previous.pointer(points), Some(&Value::Null));
        assert_eq!(previous.pointer(fix), Some(&Value::Null));
        assert_eq!(previous["result"]["overallScore"], 0);
    }
    #[test]
    fn unmeasured_reading_is_added_instead_of_regressed() {
        let a = detail(
            audit_for(vec![result_for("pass", "present", "https://example.com/")]),
            json!({}),
        );
        let b = detail(
            audit_for(vec![result_for(
                "not-measured",
                "unread",
                "https://example.com/",
            )]),
            json!({}),
        );
        let diff = compare_details(
            &a,
            &b,
            json!({"overallScore":100}),
            json!({"overallScore":0}),
        );
        assert_eq!(diff["rules"]["added"].as_array().unwrap().len(), 1);
        assert!(diff["rules"]["regressed"].as_array().unwrap().is_empty());
        assert!(diff["rules"]["added"][0]["from"].is_null());
    }

    #[test]
    fn dashboard_comparison_keeps_measured_zero_and_drops_unsupported_deltas() {
        let url = "https://example.com/";
        let page = |status| result_for(status, "fixture check", url);
        let previous = json!({
            "audit": {"run":{"crawl":true}},
            "result": {
                "coverage":{"pages":[url, "https://example.com/a"]},
                "categoryResults":[
                    engine::category_result("core", vec![page("fail")]),
                    engine::category_result("js", vec![page("not-measured")]),
                    engine::category_result("images", vec![page("pass")]),
                    engine::category_result("schema", vec![]),
                ],
            },
        });
        let mut current = json!({
            "audit": {"run":{"crawl":true}},
            "result": {
                "coverage":{"pages":["https://example.com/a", url]},
                "categoryResults":[
                    engine::category_result("core", vec![page("pass")]),
                    engine::category_result("js", vec![page("pass")]),
                    engine::category_result("schema", vec![page("pass")]),
                ],
            },
        });
        let meta = json!({"startUrl":url,"pagesAudited":2});
        let mut comparison = json!({"current":meta,"previous":meta,"scoreDelta":20});

        add_dashboard_comparison(&mut comparison, &current, &previous);
        let category = |id| {
            comparison["categoryDeltas"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["categoryId"] == id)
                .unwrap()
        };
        assert_eq!(comparison["comparisonCoverage"]["comparable"], true);
        assert_eq!(category("core")["previousScore"], 0);
        assert_eq!(category("core")["delta"], 100);
        assert_eq!(category("js")["previousState"], "not-measured");
        assert!(category("js")["previousScore"].is_null());
        assert!(category("js")["delta"].is_null());
        assert_eq!(category("schema")["previousState"], "not-selected");
        assert_eq!(category("images")["currentState"], "not-selected");
        assert!(comparison["scoreDelta"].is_null());

        current["result"]["coverage"]["pages"][0] = json!("https://example.com/b");
        add_dashboard_comparison(&mut comparison, &current, &previous);
        assert_eq!(comparison["comparisonCoverage"]["scopeDiffers"], true);
        assert!(
            comparison["categoryDeltas"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["delta"].is_null())
        );
    }

    #[test]
    fn dashboard_preserves_recorded_structured_data_guidance() {
        let url = "https://example.com/";
        let mut result = audit_for(Vec::new());
        let mut row = result_for("fail", "No structured data found on the page", url);
        row["ruleId"] = json!("schema-present");
        result["categoryResults"] = json!([engine::category_result("schema", vec![row])]);
        result["coverage"]["detail"] = json!("aggregated");
        result["reportSummary"] = json!({"fixQueue":[{
            "ruleId":"schema-present", "ruleName":"Structured data presence", "status":"fail",
            "estimatedPoints":4, "affectedUrls":3,
            "recommendation":crate::reports::fix("schema-present")
        }]});

        let result = detail(result, json!({}));
        let fix = &result["result"]["reportSummary"]["fixQueue"][0];
        assert_eq!(fix["ruleName"], "Structured data presence");
        assert_eq!(fix["recommendation"], crate::reports::fix("schema-present"));
        assert_eq!(fix["estimatedPoints"], 4);
        assert_eq!(fix["affectedUrls"], 3);
    }
}
