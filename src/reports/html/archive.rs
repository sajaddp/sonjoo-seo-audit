//! Keep the archived finding lexemes in exact order with a bounded page cache.
use super::{
    brief_candidate, row_rank, write_brief_row, write_document, write_row, Overview, Source,
};
use crate::reports::{registry, s, summary};
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, Rows};
use serde::de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::{json, value::RawValue, Value};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    io::{Read, Write},
};

#[derive(Debug)]
pub(crate) struct ArchiveReadError(serde_json::Error);

impl fmt::Display for ArchiveReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for ArchiveReadError {}

/// A duplicate key or wrapped input delegates legacy normalization to the owned
/// reader. No output has been written when such a layout is detected.
pub(crate) fn write(reader: impl Read, out: &mut impl Write) -> Result<bool> {
    let mut stage = Stage::new(&crate::resource::MemoryBudget::reader())?;
    stage.technical = Some(crate::reports::Deferred::new()?);
    let mut scan = Scan {
        stage: &mut stage,
        overview: Overview::default(),
        counts: Vec::new(),
        coverage: summary::RuleCoverage::new(registry().len(), None),
        summary: summary::ReportSummary::default(),
        url: None,
        fallback: false,
        stage_error: None,
    };
    let mut parser = serde_json::Deserializer::from_reader(crate::resource::json::input(reader));
    let parsed = Input {
        scan: &mut scan,
        part: Part::Report,
    }
    .deserialize(&mut parser);
    if scan.fallback {
        return Ok(false);
    }
    if let Some(error) = scan.stage_error.take() {
        return Err(error);
    }
    let mut report = parsed.map_err(ArchiveReadError)?;
    parser.end().map_err(ArchiveReadError)?;
    let Scan {
        overview,
        counts,
        coverage,
        summary,
        ..
    } = scan;
    if !report["categoryResults"].is_array() {
        return Ok(false);
    }
    if !report["ruleCoverage"].is_object() {
        report["ruleCoverage"] = coverage.finish();
    }
    if !summary::refresh_legacy(&mut report) {
        report["reportSummary"] = summary.try_finish(&report, |i| counts[i])?;
    }
    stage.finish()?;
    write_document(&report, overview, &mut stage, out, None)?;
    Ok(true)
}

pub(crate) fn write_spooled(
    report: &crate::engine::SpooledAudit,
    header: &Value,
    out: &mut impl Write,
    live: bool,
) -> Result<()> {
    let _lease = report.budget.acquire("HTML staging", 8 * 1024 * 1024)?;
    let mut stage = Stage::new(&report.budget)?;
    stage.peers = report.peers.clone();
    let mut overview = Overview::default();
    for index in 0..crate::reports::array(header, "categoryResults").len() {
        let mut rows = report.rows(index)?;
        while let Some(line) = rows.compact_row()? {
            let mut row: Value = serde_json::from_slice(line)?;
            if live {
                crate::reports::live_fields(&mut row);
            }
            overview.record(index, &row);
            stage.record(index, &row, &serde_json::value::to_raw_value(&row)?)?;
        }
    }
    stage.finish()?;
    write_document(header, overview, &mut stage, out, Some(report))
}

struct Stage {
    technical: Option<crate::reports::Deferred>,
    lease: crate::resource::Reservation,
    extras: Option<crate::reports::download::ArchivedExtras>,
    peers: Option<std::sync::Arc<crate::peers::Peers>>,
    db: Connection,
    brief_ids: HashMap<String, usize>,
    compressor: zstd::bulk::Compressor<'static>,
    decompressor: zstd::bulk::Decompressor<'static>,
    compressed: Vec<u8>,
    decoded: Vec<u8>,
}

impl Stage {
    fn new(budget: &crate::resource::MemoryBudget) -> Result<Self> {
        // An empty SQLite filename selects a private, file-backed database.
        let db = Connection::open("")?;
        db.execute_batch(
            "PRAGMA cache_size=-4096;
             PRAGMA temp_store=FILE;
             PRAGMA journal_mode=OFF;
             BEGIN;
             CREATE TABLE findings (
               ordinal INTEGER PRIMARY KEY,
               category INTEGER NOT NULL,
               rank INTEGER NOT NULL,
               brief INTEGER,
               decoded_bytes INTEGER NOT NULL,
               body BLOB NOT NULL
             );",
        )?;
        Ok(Self {
            technical: None,
            lease: budget.acquire("HTML row", 0)?,
            db,
            extras: None,
            peers: None,
            brief_ids: HashMap::new(),
            compressor: zstd::bulk::Compressor::new(1)?,
            decompressor: zstd::bulk::Decompressor::new()?,
            compressed: Vec::new(),
            decoded: Vec::new(),
        })
    }

    fn record(&mut self, category: usize, row: &Value, raw: &RawValue) -> Result<()> {
        let rank = row_rank(row);
        let brief = brief_candidate(row).then(|| {
            let rule = s(row, "ruleId");
            if let Some(&id) = self.brief_ids.get(rule) {
                id
            } else {
                let id = self.brief_ids.len();
                self.brief_ids.insert(rule.to_owned(), id);
                id
            }
        });
        let input = raw.get().as_bytes();
        self.lease.cover_json(input)?;
        self.compressed.clear();
        self.compressed
            .reserve(zstd::zstd_safe::compress_bound(input.len()));
        self.compressor
            .compress_to_buffer(input, &mut self.compressed)?;
        self.db
            .prepare_cached(
                "INSERT INTO findings (category, rank, brief, decoded_bytes, body)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![
                category,
                rank,
                brief,
                input.len(),
                &self.compressed
            ])?;
        Ok(())
    }

    fn finish(&self) -> Result<()> {
        self.db.execute_batch(
            "CREATE INDEX by_category ON findings(category, rank, ordinal);
             CREATE INDEX by_brief ON findings(brief, ordinal) WHERE brief IS NOT NULL;
             COMMIT;",
        )?;
        Ok(())
    }

    fn visit(
        mut rows: Rows<'_>,
        decoder: &mut zstd::bulk::Decompressor<'_>,
        decoded: &mut Vec<u8>,
        mut use_row: impl FnMut(&Value) -> Result<()>,
    ) -> Result<()> {
        while let Some(row) = rows.next()? {
            let size: usize = row.get(0)?;
            decoded.clear();
            decoded.reserve(size);
            decoder.decompress_to_buffer(row.get_ref(1)?.as_blob()?, decoded)?;
            ensure!(decoded.len() == size, "Staged HTML finding size changed");
            let value = crate::engine::parse_preserved_row(decoded)?;
            use_row(&value)?;
        }
        Ok(())
    }
}

impl Source for Stage {
    fn archived_extras(&self) -> Option<&crate::reports::download::ArchivedExtras> {
        self.extras.as_ref()
    }
    fn write_rows(&mut self, category: usize, focus: bool, out: &mut impl Write) -> Result<()> {
        let mut query = self.db.prepare_cached(
            "SELECT decoded_bytes, body FROM findings WHERE category=?1 ORDER BY rank, ordinal",
        )?;
        let rows = query.query([category])?;
        Self::visit(rows, &mut self.decompressor, &mut self.decoded, |row| {
            write_row(
                row,
                focus,
                out,
                self.peers.as_deref(),
                self.technical.as_mut(),
            )
        })
    }

    fn write_brief(&mut self, rule: &str, url: &str, out: &mut impl Write) -> Result<()> {
        let Some(&id) = self.brief_ids.get(rule) else {
            return Ok(());
        };
        let mut query = self.db.prepare_cached(
            "SELECT decoded_bytes, body FROM findings WHERE brief=?1 ORDER BY ordinal",
        )?;
        let rows = query.query([id])?;
        Self::visit(rows, &mut self.decompressor, &mut self.decoded, |row| {
            write_brief_row(row, url, out)
        })
    }
}

struct Scan<'a> {
    stage: &'a mut Stage,
    overview: Overview,
    counts: Vec<usize>,
    coverage: summary::RuleCoverage,
    summary: summary::ReportSummary,
    url: Option<String>,
    fallback: bool,
    stage_error: Option<anyhow::Error>,
}

#[derive(Clone, Copy)]
enum Part {
    Report,
    Categories,
    Category(usize),
    Findings(usize),
}

struct Input<'a, 'stage> {
    scan: &'a mut Scan<'stage>,
    part: Part,
}

impl<'de> DeserializeSeed<'de> for Input<'_, '_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, parser: D) -> Result<Value, D::Error> {
        match self.part {
            Part::Report | Part::Category(_) => parser.deserialize_map(self),
            Part::Categories | Part::Findings(_) => parser.deserialize_seq(self),
        }
    }
}

impl<'de> Visitor<'de> for Input<'_, '_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a standalone audit report")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut values: M) -> Result<Value, M::Error> {
        let mut fields = serde_json::Map::new();
        let mut keys = HashSet::new();
        let mut header = crate::resource::json::Record::default();
        while let Some(key) = values.next_key::<String>()? {
            header.key(&key)?;
            if !keys.insert(key.clone()) {
                self.scan.fallback = true;
                return Err(M::Error::custom("Repeated field in stored HTML report"));
            }
            match (self.part, key.as_str()) {
                (Part::Report, "result") => {
                    // Legacy imports may already contain the outer audit envelope.
                    self.scan.fallback = true;
                    return Err(M::Error::custom("Wrapped HTML report"));
                }
                (Part::Report, "url") => {
                    let url = values.next_value_seed(&mut header)?;
                    self.scan.url = url.as_str().map(str::to_owned);
                    fields.insert(key, url);
                }
                (Part::Report, "coverage") => {
                    fields.insert(
                        key,
                        values.next_value::<crate::reports::agent::Metadata>()?.0,
                    );
                }
                (Part::Report, "gate") => {
                    values.next_value::<serde::de::IgnoredAny>()?;
                }
                (Part::Report, "extras") => {
                    let (metadata, extras) =
                        crate::reports::download::ArchivedExtras::read(&mut values)?;
                    self.scan.stage.extras = Some(extras);
                    fields.insert(key, metadata);
                }
                (Part::Report, "categoryResults") => {
                    fields.insert(
                        key,
                        values.next_value_seed(Input {
                            scan: self.scan,
                            part: Part::Categories,
                        })?,
                    );
                }
                (Part::Category(index), "results") => {
                    values.next_value_seed(Input {
                        scan: self.scan,
                        part: Part::Findings(index),
                    })?;
                }
                _ => {
                    fields.insert(key, values.next_value_seed(&mut header)?);
                }
            }
        }
        Ok(Value::Object(fields))
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut values: S) -> Result<Value, S::Error> {
        if let Part::Findings(index) = self.part {
            let mut record = crate::resource::json::Record::default();
            while let Some(finding) = crate::reports::download::html_row(
                &mut values,
                self.scan
                    .stage
                    .technical
                    .as_mut()
                    .expect("archive evidence"),
                &mut record,
            )? {
                let raw = serde_json::value::to_raw_value(&finding).map_err(S::Error::custom)?;
                self.scan.counts[index] += 1;
                self.scan.coverage.record(&finding);
                self.scan
                    .summary
                    .record_optional_url(index, &finding, self.scan.url.as_deref());
                self.scan.overview.record(index, &finding);
                if let Err(error) = self.scan.stage.record(index, &finding, &raw) {
                    self.scan.stage_error = Some(error);
                    return Err(S::Error::custom("Could not stage an HTML report finding"));
                }
            }
            Ok(Value::Null)
        } else {
            let mut categories = Vec::new();
            loop {
                self.scan.counts.push(0);
                let Some(category) = values.next_element_seed(Input {
                    scan: self.scan,
                    part: Part::Category(categories.len()),
                })?
                else {
                    self.scan.counts.pop();
                    break;
                };
                categories.push(category);
            }
            Ok(json!(categories))
        }
    }
}

#[cfg(test)]
mod tests;
