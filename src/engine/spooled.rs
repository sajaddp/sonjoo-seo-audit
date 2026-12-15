use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    sync::{Arc, Mutex},
};
#[cfg(test)]
use tempfile::NamedTempFile;

use crate::{config::GateFindings, reports::summary::ReportSummary};

pub(super) const BLOCK_BYTES: usize = 256 * 1024;

/// Private spool format. Each frame has little-endian compressed and decoded
/// lengths followed by one checksummed Zstandard frame.
#[derive(Default)]
pub(super) struct FrameEncoder {
    codec: Option<zstd::bulk::Compressor<'static>>,
    compressed: Vec<u8>,
}

impl FrameEncoder {
    pub(super) fn write_record(
        &mut self,
        output: &mut impl Write,
        pending: &mut Vec<u8>,
        write: impl FnOnce(&mut dyn Write) -> Result<()>,
    ) -> Result<usize> {
        let mut writer = FrameWriter {
            output,
            pending,
            encoder: self,
            written: 0,
        };
        write(&mut writer)?;
        writer.flush()?;
        Ok(writer.written)
    }

    fn append(&mut self, output: &mut impl Write, block: &[u8]) -> io::Result<()> {
        if block.is_empty() {
            return Ok(());
        }
        let codec = match &mut self.codec {
            Some(codec) => codec,
            codec => {
                let mut new = zstd::bulk::Compressor::new(1)?;
                new.set_parameter(zstd::zstd_safe::CParameter::ChecksumFlag(true))?;
                self.compressed
                    .reserve_exact(zstd::zstd_safe::compress_bound(BLOCK_BYTES));
                codec.insert(new)
            }
        };
        self.compressed.clear();
        let compressed = codec.compress_to_buffer(block, &mut self.compressed)?;
        let mut header = [0; 8];
        header[..4].copy_from_slice(&(compressed as u32).to_le_bytes());
        header[4..].copy_from_slice(&(block.len() as u32).to_le_bytes());
        output.write_all(&header)?;
        output.write_all(&self.compressed)
    }
}

struct FrameWriter<'a, W> {
    output: &'a mut W,
    pending: &'a mut Vec<u8>,
    encoder: &'a mut FrameEncoder,
    written: usize,
}

impl<W: Write> Write for FrameWriter<'_, W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let count = data.len().min(BLOCK_BYTES - self.pending.len());
        self.pending.extend_from_slice(&data[..count]);
        if self.pending.len() == BLOCK_BYTES {
            self.flush()?;
        }
        self.written += count;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.encoder.append(self.output, self.pending)?;
        self.pending.clear();
        Ok(())
    }
}

pub(super) struct FrameReader<R> {
    input: R,
    codec: zstd::stream::raw::Decoder<'static>,
    compressed: Vec<u8>,
    decoded: Vec<u8>,
    offset: usize,
}

impl<R: Read> FrameReader<R> {
    pub(super) fn new(input: R) -> io::Result<Self> {
        let mut codec = zstd::stream::raw::Decoder::new()?;
        codec.set_parameter(zstd::zstd_safe::DParameter::WindowLogMax(18))?;
        Ok(Self {
            input,
            codec,
            compressed: Vec::new(),
            decoded: Vec::new(),
            offset: 0,
        })
    }

    pub(super) fn into_inner(self) -> R {
        self.input
    }

    fn next_block(&mut self) -> io::Result<()> {
        self.decoded.clear();
        self.offset = 0;
        let mut header = [0; 8];
        if self.input.read(&mut header[..1])? == 0 {
            return Ok(());
        }
        self.input.read_exact(&mut header[1..])?;
        let compressed = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        let decoded = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        if !(1..=BLOCK_BYTES).contains(&decoded)
            || !(1..=zstd::zstd_safe::compress_bound(decoded)).contains(&compressed)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid temporary audit block length",
            ));
        }
        self.compressed.resize(compressed, 0);
        self.input.read_exact(&mut self.compressed)?;
        self.decoded.resize(decoded, 0);
        use zstd::stream::raw::{InBuffer, Operation, OutBuffer};

        // Use the streaming API here because only it enforces WindowLogMax.
        // Each call consumes one complete, length-checked independent frame.
        let mut input = InBuffer::around(&self.compressed);
        let mut output = OutBuffer::around(self.decoded.as_mut_slice());
        let remaining = self.codec.run(&mut input, &mut output)?;
        if remaining != 0 || input.pos() != compressed || output.pos() != decoded {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Temporary audit block length mismatch",
            ));
        }
        Ok(())
    }
}

impl<R: Read> BufRead for FrameReader<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.offset == self.decoded.len() {
            self.next_block()?;
        }
        Ok(&self.decoded[self.offset..])
    }

    fn consume(&mut self, count: usize) {
        self.offset = self.decoded.len().min(self.offset.saturating_add(count));
    }
}

impl<R: Read> Read for FrameReader<R> {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        if target.is_empty() {
            return Ok(0);
        }
        let data = self.fill_buf()?;
        let count = data.len().min(target.len());
        target[..count].copy_from_slice(&data[..count]);
        self.consume(count);
        Ok(count)
    }
}

/// One JSON string per line. This preserves duplicates, order and embedded newlines.
pub(crate) struct Covered {
    file: Arc<Mutex<File>>,
    count: usize,
}
impl Covered {
    pub(super) fn write(
        fill: impl FnOnce(&mut dyn FnMut(&str) -> Result<()>) -> Result<()>,
    ) -> Result<Self> {
        let mut out = BufWriter::new(tempfile::tempfile()?);
        let mut count = 0usize;
        fill(&mut |url| {
            serde_json::to_writer(&mut out, url)?;
            out.write_all(b"\n")?;
            count = count.checked_add(1).context("Coverage count overflow")?;
            Ok(())
        })?;
        Ok(Self {
            file: Arc::new(Mutex::new(out.into_inner().map_err(|e| e.into_error())?)),
            count,
        })
    }
    pub(crate) fn visit(&self, mut visit: impl FnMut(&str) -> Result<()>) -> Result<()> {
        let mut rows = BufReader::new(SpoolFileReader {
            file: Arc::clone(&self.file),
            position: 0,
        });
        let mut line = String::new();
        for _ in 0..self.count {
            line.clear();
            rows.read_line(&mut line)?;
            visit(&serde_json::from_str::<String>(&line)?)?;
        }
        anyhow::ensure!(rows.fill_buf()?.is_empty(), "Unexpected coverage record");
        Ok(())
    }
}
impl serde::Serialize for Covered {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{Error as _, SerializeSeq};
        let mut seq = serializer.serialize_seq(Some(self.count))?;
        self.visit(|url| {
            seq.serialize_element(url)
                .map_err(|e| anyhow!(e.to_string()))
        })
        .map_err(S::Error::custom)?;
        seq.end()
    }
}

/// Audit metadata and per-category results kept in private temporary files.
pub struct SpooledAudit {
    pub(super) checkpoint: Option<Mutex<Option<crate::crawl_store::CrawlJournal>>>,
    pub(crate) lists: Box<super::sections::Lists>,
    pub(crate) staged_gate: bool,
    pub(crate) peers: Option<Arc<crate::peers::Peers>>,
    pub(crate) budget: crate::resource::MemoryBudget,
    pub(crate) covered: Option<Box<Covered>>,
    pub(crate) inventory: Option<Box<crate::explorer::staged::Staged>>,
    pub(crate) scores: Option<Box<crate::site::LinkScores>>,
    /// Metadata only. Use the streaming report writer for findings, crawl
    /// inventory, covered URLs, gate lists, custom extractions and Link Score values.
    pub header: Value,
    pub report_summary: Value,
    categories: Vec<SpooledCategory>,
    _metadata: Box<crate::resource::OwnedDocument>,
    gate: GateFindings,
}

struct SpooledCategory {
    file: Option<Arc<Mutex<File>>>,
    count: usize,
    largest_row: usize,
}

impl SpooledAudit {
    pub(crate) fn checkpoint_token(&self) -> Result<Option<[u8; 16]>> {
        let Some(work) = &self.checkpoint else {
            return Ok(None);
        };
        let job = work
            .lock()
            .map_err(|_| anyhow!("Audit checkpoint lock failed"))?;
        Ok(Some(
            job.as_ref().context("Audit already published")?.token()?,
        ))
    }

    pub(crate) fn published(&self) -> Result<()> {
        if let Some(work) = &self.checkpoint {
            if let Some(job) = work
                .lock()
                .map_err(|_| anyhow!("Audit checkpoint lock failed"))?
                .take()
            {
                job.discard_work()
                    .context("Report saved but audit checkpoint cleanup failed")?;
            }
        }
        Ok(())
    }

    pub fn visit_covered_pages(&self, mut visit: impl FnMut(&str) -> Result<()>) -> Result<()> {
        if let Some(urls) = &self.covered {
            return urls.visit(visit);
        }
        for url in self.header["coverage"]["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            visit(url)?;
        }
        Ok(())
    }

    pub fn into_value(mut self) -> Result<Value> {
        let mut admission = crate::resource::OwnedDocument::new(self.budget.clone());
        crate::reports::write_spooled_audit_raw(&self, &mut admission)?;
        // Moving the header avoids a copy of the crawl inventory for consuming callers.
        let header = std::mem::take(&mut self.header);
        self.materialize(header)
    }

    #[cfg(test)]
    pub(crate) fn to_value(&self) -> Result<Value> {
        let mut admission = crate::resource::OwnedDocument::new(self.budget.clone());
        crate::reports::write_spooled_audit_raw(self, &mut admission)?;
        self.materialize(self.header.clone())
    }

    fn materialize(&self, mut header: Value) -> Result<Value> {
        for index in 0..self.categories.len() {
            let rows = self.rows(index)?.collect::<Result<Vec<_>>>()?;
            header["categoryResults"][index]["results"] = Value::Array(rows);
        }
        if let Some(urls) = &self.covered {
            header["coverage"]["pages"] = serde_json::to_value(urls)?;
        }
        if let Some(index) = &self.inventory {
            header["extras"]["crawlIndex"] = serde_json::to_value(index)?;
        }
        if let Some(scores) = &self.scores {
            if header["extras"].get("linkScores").is_some() {
                header["extras"]["linkScores"] = serde_json::to_value(scores)?;
            }
        }
        if self.staged_gate {
            header["gate"] =
                serde_json::to_value(self.lists.section(&header["gate"], "failedCiRules"))?;
        }
        if header["extras"]["custom"].is_object() {
            header["extras"]["custom"] = serde_json::to_value(
                self.lists
                    .section(&header["extras"]["custom"], "extractions"),
            )?;
        }
        Ok(header)
    }

    /// Materialize only the selected row of a paginated response. The lease
    /// in the caller accumulates every page retained in this response.
    pub(crate) fn admit_row(
        &self,
        row: &mut Value,
        admission: &mut crate::resource::OwnedDocument,
    ) -> Result<()> {
        if let Some(peers) = &self.peers {
            if crate::peers::has_list(&row["details"]) {
                let finding = crate::peers::Finding(row, crate::peers::Lists::Live(peers));
                serde_json::to_writer(admission, &finding)?;
                *row = serde_json::to_value(&finding)?;
                return Ok(());
            }
        }
        serde_json::to_writer(admission, row)?;
        Ok(())
    }

    pub fn rows(&self, category_index: usize) -> Result<SpooledRows> {
        let category = self
            .categories
            .get(category_index)
            .ok_or_else(|| anyhow!("Audit category index is out of range"))?;
        let size = category
            .largest_row
            .checked_mul(6)
            .and_then(|v| v.checked_add(3 * BLOCK_BYTES))
            .context("resource-exhausted: finding size overflow")?;
        let lease = self.budget.acquire("finding reader", size)?;
        let reader = category
            .file
            .as_ref()
            .map(|file| {
                let reader = SpoolFileReader {
                    file: Arc::clone(file),
                    position: 0,
                };
                FrameReader::new(BufReader::with_capacity(64 * 1024, reader))
            })
            .transpose()
            .context("Could not reopen temporary audit results")?;
        Ok(SpooledRows {
            reader,
            line: Vec::new(),
            peers: self.peers.clone(),
            budget: self.budget.clone(),
            expanded: Vec::new(),
            growth: None,
            structural: 0,
            remaining: category.count,
            _lease: lease,
            largest_row: category.largest_row,
        })
    }

    pub fn row_count(&self, category_index: usize) -> usize {
        self.categories.get(category_index).map_or(0, |c| c.count)
    }

    pub fn gate(
        &self,
        config: &Value,
        fail_under: Option<f64>,
        min_coverage: Option<f64>,
    ) -> Value {
        let gate = self.gate_metadata(config, fail_under, min_coverage);
        serde_json::to_value(self.lists.section(&gate, "failedCiRules"))
            .unwrap_or_else(|e| serde_json::json!({"exitCode":1,"reason":e.to_string()}))
    }
    fn gate_metadata(
        &self,
        config: &Value,
        fail_under: Option<f64>,
        min_coverage: Option<f64>,
    ) -> Value {
        self.gate
            .finish(&self.header, config, fail_under, min_coverage, |rule| {
                serde_json::json!(self.lists.count(&format!("gate:{rule}")))
            })
    }
    /// Keep failing URLs on disk until serialization.
    pub fn apply_gate(
        &mut self,
        config: &Value,
        fail_under: Option<f64>,
        min_coverage: Option<f64>,
    ) {
        self.header["gate"] = self.gate_metadata(config, fail_under, min_coverage);
        self.staged_gate = true;
    }
}

// Readers maintain their own position while the OS owns temporary-file cleanup.
#[doc(hidden)]
pub struct SpoolFileReader {
    file: Arc<Mutex<File>>,
    position: u64,
}

impl Read for SpoolFileReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other("Temporary audit results are unavailable"))?;
        file.seek(SeekFrom::Start(self.position))?;
        let read = file.read(buffer)?;
        self.position += read as u64;
        Ok(read)
    }
}

/// A forward reader over one category, in audit order.
pub struct SpooledRows<R = SpoolFileReader> {
    peers: Option<Arc<crate::peers::Peers>>,
    budget: crate::resource::MemoryBudget,
    expanded: Vec<u8>,
    growth: Option<crate::resource::Reservation>,
    structural: usize,
    reader: Option<FrameReader<BufReader<R>>>,
    line: Vec<u8>,
    remaining: usize,
    largest_row: usize,
    _lease: crate::resource::Reservation,
}

impl<R: Read> SpooledRows<R> {
    pub(crate) fn compact_row(&mut self) -> Result<Option<&[u8]>> {
        self.read_row().map(|row| row.map(|line| &*line))
    }

    pub(crate) fn next_compact(&mut self) -> Result<Option<Value>> {
        self.read_row()?.map(parse_row).transpose()
    }
    pub(crate) fn next_text(&mut self) -> Result<Option<Value>> {
        let Some(mut row) = self.next_compact()? else {
            return Ok(None);
        };
        if indexed(&self.line) {
            self.peers
                .as_deref()
                .context("Missing finding index")?
                // Even an array of empty strings covers the existing 100-unit text preview.
                .preview_details(&mut row, 101)?;
        }
        Ok(Some(row))
    }

    pub(crate) fn raw_row(&mut self) -> Result<Option<&[u8]>> {
        if self.read_row()?.is_none() {
            return Ok(None);
        }
        if !indexed(&self.line) {
            return Ok(Some(&self.line));
        }
        let peers = self.peers.as_deref().context("Missing finding index")?;
        let row: Value = serde_json::from_slice(&self.line)?;
        let finding = crate::peers::Finding(&row, crate::peers::Lists::Live(peers));
        // Owned row consumers need an explicit admission before expansion.
        // JSON export itself serializes straight from the index in one pass.
        let mut counter = Counter::default();
        serde_json::to_writer(&mut counter, &finding)?;
        self.expanded = Vec::new();
        self.growth = None;
        self.growth = Some(self.budget.acquire("URL evidence", counter.cost.bytes)?);
        self.expanded.try_reserve_exact(counter.len)?;
        serde_json::to_writer(&mut self.expanded, &finding)?;
        Ok(Some(&self.expanded))
    }

    fn read_row(&mut self) -> Result<Option<&mut [u8]>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        let reader = self
            .reader
            .as_mut()
            .context("Temporary audit results are missing")?;
        self.line.clear();
        let result = reader
            .by_ref()
            .take(self.largest_row as u64)
            .read_until(b'\n', &mut self.line)
            .and_then(|_| {
                if self.line.last() != Some(&b'\n') {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Incomplete row in temporary audit results",
                    ));
                }
                if self.remaining == 1 && !reader.fill_buf()?.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Unexpected data in temporary audit results",
                    ));
                }
                Ok(())
            });
        if let Err(error) = result {
            self.remaining = 0;
            return Err(error).context("Could not read temporary audit results");
        }
        self.remaining -= 1;
        self.line.pop();
        let structural = crate::resource::JsonCost::estimate(&self.line)?
            .saturating_sub(self.largest_row.saturating_mul(6));
        if structural > self.structural {
            self._lease
                .grow("finding structure", structural - self.structural)?;
            self.structural = structural;
        }
        Ok(Some(&mut self.line))
    }
}

pub(crate) fn indexed(line: &[u8]) -> bool {
    std::str::from_utf8(line).is_ok_and(|text| text.contains(r#""_sonjooList":"#))
}
#[derive(Default)]
struct Counter {
    len: usize,
    cost: crate::resource::JsonCost,
}
impl Write for Counter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.cost.add(data)?;
        self.len = self
            .len
            .checked_add(data.len())
            .ok_or_else(|| io::Error::other("URL evidence too large"))?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<R: Read> Iterator for SpooledRows<R> {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.raw_row() {
            Ok(Some(_)) => Some(if indexed(&self.line) {
                parse_row(&mut self.expanded)
            } else {
                parse_row(&mut self.line)
            }),
            Ok(None) => None,
            Err(err) => Some(Err(err)),
        }
    }
}

pub(crate) fn parse_row(line: &mut [u8]) -> Result<Value> {
    // Rows come from serde_json's own serializer. Decode their decimal tokens with
    // Rust's round-trip float parser, keeping the regular serde_json parser for
    // external input and previously saved audits.
    let mut floats = Vec::new();
    let mut pos = 0;
    while pos < line.len() {
        match line[pos] {
            b'"' => {
                pos += 1;
                while pos < line.len() {
                    match line[pos] {
                        b'\\' => pos += 2,
                        b'"' => {
                            pos += 1;
                            break;
                        }
                        _ => pos += 1,
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = pos;
                pos += 1;
                while pos < line.len()
                    && matches!(line[pos], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    pos += 1;
                }
                let token = &mut line[start..pos];
                if token.iter().any(|byte| matches!(byte, b'.' | b'e' | b'E')) {
                    let float = std::str::from_utf8(token)?.parse::<f64>()?;
                    floats.push(float);
                    // Keep positions stable so the rest of the row can be parsed in place.
                    token.fill(b' ');
                    token
                        .get_mut(..3)
                        .context("Invalid audit row float token")?
                        .copy_from_slice(b"0.0");
                }
            }
            _ => pos += 1,
        }
    }
    let mut parser = serde_json::Deserializer::from_slice(line);
    parser.disable_recursion_limit();
    let mut row = Value::deserialize(&mut parser)?;
    parser.end()?;
    if !floats.is_empty() {
        let mut floats = floats.into_iter();
        restore_floats(&mut row, &mut floats)?;
        anyhow::ensure!(floats.next().is_none(), "Unexpected audit row float");
    }
    Ok(row)
}

fn restore_floats(row: &mut Value, floats: &mut impl Iterator<Item = f64>) -> Result<()> {
    match row {
        Value::Number(number) if number.is_f64() => {
            let value = floats.next().context("Missing audit row float")?;
            *number = serde_json::Number::from_f64(value).context("Invalid audit row float")?;
        }
        Value::Array(values) => {
            for value in values {
                restore_floats(value, floats)?;
            }
        }
        Value::Object(values) => {
            for value in values.values_mut() {
                restore_floats(value, floats)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[derive(Default)]
struct CategoryWriter {
    file: Option<BufWriter<File>>,
    pending: Vec<u8>,
    count: usize,
    largest_row: usize,
}

pub(super) struct DiskRows {
    pub(super) lists: super::sections::Lists,
    pub(super) peers: Option<Arc<crate::peers::Peers>>,
    pub(super) budget: crate::resource::MemoryBudget,
    pub(super) covered: Option<Box<Covered>>,
    pub(super) inventory: Option<Box<crate::explorer::staged::Staged>>,
    pub(super) scores: Option<crate::site::LinkScores>,
    indices: HashMap<&'static str, usize>,
    writers: Vec<CategoryWriter>,
    encoder: FrameEncoder,
    summary: ReportSummary,
    gate: GateFindings,
    _buffers: crate::resource::Reservation,
}

impl DiskRows {
    #[cfg(test)]
    pub(super) fn new(config: &Value) -> Result<Self> {
        let budget =
            crate::resource::MemoryBudget::new(false, crate::config::crawl_memory_budget(config)?)?;
        Self::with_budget(config, budget)
    }
    pub(super) fn with_budget(
        config: &Value,
        budget: crate::resource::MemoryBudget,
    ) -> Result<Self> {
        // One compressor and one pending frame plus file buffer per category.
        let buffers = budget.acquire(
            "finding spool",
            2 * BLOCK_BYTES + super::category_definitions().len() * (BLOCK_BYTES + 64 * 1024),
        )?;
        Ok(Self {
            budget,
            lists: Default::default(),
            _buffers: buffers,
            peers: None,
            covered: None,
            scores: None,
            inventory: None,
            indices: HashMap::new(),
            writers: Vec::new(),
            encoder: FrameEncoder::default(),
            summary: ReportSummary::default(),
            gate: GateFindings::new(config),
        })
    }

    pub(super) fn register(&mut self, id: &'static str) {
        self.indices.insert(id, self.writers.len());
        self.writers.push(CategoryWriter::default());
    }

    pub(super) fn record(
        &mut self,
        category_id: &str,
        mut row: Value,
        overrides: &Value,
        url: &str,
    ) -> Result<()> {
        let index = *self
            .indices
            .get(category_id)
            .ok_or_else(|| anyhow!("Audit category {category_id} is missing"))?;
        let category = &mut self.writers[index];
        let file = match &mut category.file {
            Some(file) => file,
            slot => {
                let file =
                    tempfile::tempfile().context("Could not create temporary audit results")?;
                category.pending.reserve_exact(BLOCK_BYTES);
                slot.insert(BufWriter::with_capacity(64 * 1024, file))
            }
        };
        crate::config::apply_rule_override(&mut row, overrides);
        self.summary.record(index, &row, url);
        self.summary.check()?;
        if let Some((id, url)) = self.gate.record(&row) {
            self.lists
                .append(&format!("gate:{id}"), &serde_json::json!(url), true)?;
        }
        let mut writer = FrameWriter {
            output: file,
            pending: &mut category.pending,
            encoder: &mut self.encoder,
            written: 0,
        };
        serde_json::to_writer(&mut writer, &row)
            .context("Could not write temporary audit results")?;
        writer
            .write_all(b"\n")
            .context("Could not write temporary audit results")?;
        category.largest_row = category.largest_row.max(writer.written);
        category.count += 1;
        Ok(())
    }

    pub(super) fn finish(self, header: Value) -> Result<SpooledAudit> {
        let mut encoder = self.encoder;
        let categories = self
            .writers
            .into_iter()
            .map(|category| {
                let file = match category.file {
                    Some(mut file) => {
                        encoder
                            .append(&mut file, &category.pending)
                            .context("Could not finish temporary audit results")?;
                        file.flush()
                            .context("Could not flush temporary audit results")?;
                        Some(Arc::new(Mutex::new(file.into_parts().0)))
                    }
                    None => None,
                };
                Ok(SpooledCategory {
                    file,
                    count: category.count,
                    largest_row: category.largest_row,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let report_summary = self
            .summary
            .try_finish(&header, |index| categories[index].count)?;
        let mut metadata = crate::resource::OwnedDocument::new(self.budget.clone());
        serde_json::to_writer(&mut metadata, &(&header, &report_summary))?;
        Ok(SpooledAudit {
            checkpoint: None,
            _metadata: Box::new(metadata),
            lists: Box::new(self.lists),
            staged_gate: false,
            peers: self.peers,
            budget: self.budget,
            covered: self.covered,
            scores: self.scores.map(Box::new),
            inventory: self.inventory,
            header,
            report_summary,
            categories,
            gate: self.gate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn encode_blocks(raw: &[u8]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut pending = Vec::with_capacity(BLOCK_BYTES);
        let mut encoder = FrameEncoder::default();
        let mut writer = FrameWriter {
            output: &mut output,
            pending: &mut pending,
            encoder: &mut encoder,
            written: 0,
        };
        writer.write_all(raw).unwrap();
        writer.flush().unwrap();
        assert_eq!(writer.written, raw.len());
        output
    }

    #[test]
    fn covered_page_readers_are_independent_and_detect_truncation() -> Result<()> {
        let urls = [
            "https://example.test/الف",
            "https://example.test/الف",
            "https://example.test/🦀",
        ];
        let covered = Covered::write(|emit| {
            for url in urls {
                emit(url)?;
            }
            Ok(())
        })?;
        covered.visit(|_| {
            assert_eq!(serde_json::to_value(&covered)?, serde_json::json!(urls));
            Ok(())
        })?;
        covered.file.lock().unwrap().set_len(1)?;
        assert!(covered.visit(|_| Ok(())).is_err());
        Ok(())
    }

    #[test]
    fn temporary_blocks_are_independently_decodable() {
        let source: Vec<_> = (0..BLOCK_BYTES * 2 + 19)
            .map(|index| (index % 229) as u8)
            .collect();
        let encoded = encode_blocks(&source);
        let first = u32::from_le_bytes(encoded[..4].try_into().unwrap()) as usize;
        let mut decoder = FrameReader::new(Cursor::new(&encoded[8 + first..])).unwrap();
        let mut restored = Vec::new();
        decoder.read_to_end(&mut restored).unwrap();
        assert_eq!(restored, source[BLOCK_BYTES..]);
    }

    #[test]
    fn rejects_bogus_lengths_truncation_and_checksum_errors() {
        let source = b"temporary row\n";
        let encoded = encode_blocks(source);
        let length = u32::from_le_bytes(encoded[..4].try_into().unwrap()) as usize;

        let mut invalid_length = encoded.clone();
        invalid_length[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut decoder = FrameReader::new(Cursor::new(invalid_length)).unwrap();
        let error = decoder.read_to_end(&mut Vec::new()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(decoder.compressed.is_empty());

        for truncated in [&encoded[..3], &encoded[..8 + length - 1]] {
            let mut decoder = FrameReader::new(Cursor::new(truncated)).unwrap();
            let error = decoder.read_to_end(&mut Vec::new()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        }

        let mut corrupt = encoded;
        *corrupt.last_mut().unwrap() ^= 1;
        let mut decoder = FrameReader::new(Cursor::new(corrupt)).unwrap();
        assert!(decoder.read_to_end(&mut Vec::new()).is_err());
    }

    #[test]
    fn rejects_a_frame_with_an_oversized_window() {
        let source = b"temporary row\n";
        let mut encoded = encode_blocks(source);
        // For this small one-shot frame the descriptor uses single-segment
        // mode and one content-size byte. Switch that byte to a 1 MiB window.
        assert_ne!(encoded[12] & 0x20, 0);
        encoded[12] &= !0x20;
        encoded[13] = 0x50;
        assert_eq!(
            zstd::bulk::decompress(&encoded[8..], source.len()).unwrap(),
            source
        );
        let mut decoder = FrameReader::new(Cursor::new(encoded)).unwrap();
        assert!(decoder.read_to_end(&mut Vec::new()).is_err());
    }

    #[test]
    fn reads_rows_across_blocks_and_limits_the_row_buffer() {
        let mut source = vec![b'x'; BLOCK_BYTES + 31];
        source.extend_from_slice(b"\nsecond\n");
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(&encode_blocks(&source)).unwrap();
        let open_rows = |largest_row| SpooledRows {
            reader: Some(FrameReader::new(BufReader::new(file.reopen().unwrap())).unwrap()),
            line: Vec::new(),
            peers: None,
            budget: crate::resource::MemoryBudget::new(false, crate::resource::AUTOMATIC).unwrap(),
            expanded: Vec::new(),
            growth: None,
            structural: 0,
            remaining: 2,
            _lease: crate::resource::MemoryBudget::new(false, crate::resource::AUTOMATIC)
                .unwrap()
                .acquire("reader", BLOCK_BYTES)
                .unwrap(),
            largest_row,
        };
        let mut rows = open_rows(BLOCK_BYTES + 32);
        assert_eq!(rows.raw_row().unwrap(), Some(&source[..BLOCK_BYTES + 31]));
        assert_eq!(rows.raw_row().unwrap(), Some(b"second".as_slice()));
        assert!(rows.raw_row().unwrap().is_none());

        let mut limited = open_rows(64);
        assert!(limited.raw_row().is_err());
        assert_eq!(limited.line.len(), 64);
        assert!(limited.raw_row().unwrap().is_none());
    }

    #[test]
    fn temporary_category_readers_have_independent_positions_and_lifetimes() {
        let config = Value::Null;
        let mut spool = DiskRows::new(&config).unwrap();
        spool.register("core");
        let mut state = 0x8272_9c08_b837_a411_u64;
        let mut message = || {
            const ALPHABET: &[u8] =
                b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
            (0..BLOCK_BYTES)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    char::from(ALPHABET[(state & 63) as usize])
                })
                .collect::<String>()
        };
        let rows = [
            serde_json::json!({"ruleId":"core-title-present", "status":"pass", "message":message()}),
            serde_json::json!({"ruleId":"core-h1-present", "status":"pass", "message":message()}),
        ];
        for row in &rows {
            spool
                .record("core", row.clone(), &config, "https://example.test/")
                .unwrap();
        }
        let audit = spool
            .finish(serde_json::json!({"categoryResults":[{"categoryId":"core"}]}))
            .unwrap();
        let compressed_size = audit.categories[0]
            .file
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .metadata()
            .unwrap()
            .len();
        assert!(compressed_size > 128 * 1024);
        let mut first = audit.rows(0).unwrap();
        let mut second = audit.rows(0).unwrap();
        drop(audit);
        for row in rows {
            assert_eq!(first.next().unwrap().unwrap(), row);
            assert_eq!(second.next().unwrap().unwrap(), row);
        }
        assert!(first.next().is_none());
        assert!(second.next().is_none());
    }
}
