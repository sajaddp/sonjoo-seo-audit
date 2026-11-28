use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};
use tempfile::NamedTempFile;

use crate::{config::GateFindings, reports::summary::ReportSummary};

/// Audit metadata and per-category results kept in private temporary files.
pub struct SpooledAudit {
    pub header: Value,
    pub report_summary: Value,
    categories: Vec<SpooledCategory>,
    gate: GateFindings,
}

struct SpooledCategory {
    file: Option<NamedTempFile>,
    count: usize,
}

impl SpooledAudit {
    pub fn rows(&self, category_index: usize) -> Result<SpooledRows> {
        let category = self
            .categories
            .get(category_index)
            .ok_or_else(|| anyhow!("Audit category index is out of range"))?;
        let reader = category
            .file
            .as_ref()
            .map(|file| {
                file.reopen()
                    .map(|file| BufReader::with_capacity(64 * 1024, file))
            })
            .transpose()
            .context("Could not reopen temporary audit results")?;
        Ok(SpooledRows {
            reader,
            line: Vec::new(),
            remaining: category.count,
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
        self.gate
            .finish(&self.header, config, fail_under, min_coverage)
    }
}

/// A forward reader over one category, in audit order.
pub struct SpooledRows {
    reader: Option<BufReader<File>>,
    line: Vec<u8>,
    remaining: usize,
}

impl SpooledRows {
    pub(crate) fn raw_row(&mut self) -> Result<Option<&[u8]>> {
        self.read_row().map(|row| row.map(|line| &*line))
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
        match reader.read_until(b'\n', &mut self.line) {
            Ok(_) => {
                if self.line.last() == Some(&b'\n') {
                    self.remaining -= 1;
                    self.line.pop();
                    return Ok(Some(&mut self.line));
                }
                self.remaining = 0;
                Err(anyhow!("Incomplete row in temporary audit results"))
            }
            Err(error) => {
                self.remaining = 0;
                Err(error).context("Could not read temporary audit results")
            }
        }
    }
}

impl Iterator for SpooledRows {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Self::Item> {
        self.read_row().transpose().map(|line| parse_row(line?))
    }
}

fn parse_row(line: &mut [u8]) -> Result<Value> {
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
    file: Option<BufWriter<NamedTempFile>>,
    count: usize,
}

pub(super) struct DiskRows {
    indices: HashMap<&'static str, usize>,
    writers: Vec<CategoryWriter>,
    summary: ReportSummary,
    gate: GateFindings,
}

impl DiskRows {
    pub(super) fn new(config: &Value) -> Self {
        Self {
            indices: HashMap::new(),
            writers: Vec::new(),
            summary: ReportSummary::default(),
            gate: GateFindings::new(config),
        }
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
                let file = tempfile::Builder::new()
                    .prefix("sonjoo-audit-")
                    .tempfile()
                    .context("Could not create temporary audit results")?;
                slot.insert(BufWriter::with_capacity(64 * 1024, file))
            }
        };
        crate::config::apply_rule_override(&mut row, overrides);
        self.summary.record(index, &row, url);
        self.gate.record(&row);
        serde_json::to_writer(&mut *file, &row)
            .context("Could not write temporary audit results")?;
        file.write_all(b"\n")
            .context("Could not write temporary audit results")?;
        category.count += 1;
        Ok(())
    }

    pub(super) fn finish(self, header: Value) -> Result<SpooledAudit> {
        let categories = self
            .writers
            .into_iter()
            .map(|category| {
                let file = match category.file {
                    Some(mut file) => {
                        file.flush()
                            .context("Could not flush temporary audit results")?;
                        Some(file.into_parts().0)
                    }
                    None => None,
                };
                Ok(SpooledCategory {
                    file,
                    count: category.count,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let report_summary = self
            .summary
            .finish(&header, |index| categories[index].count);
        Ok(SpooledAudit {
            header,
            report_summary,
            categories,
            gate: self.gate,
        })
    }
}
