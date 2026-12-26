use crate::engine::SpooledAudit;
use anyhow::Result;
use serde::ser::{Error, SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, value::RawValue};
use std::io::Write;

pub fn write_spooled_audit(report: &SpooledAudit, writer: impl Write) -> Result<()> {
    let _lease = report.budget.acquire("JSON export", 1024 * 1024)?;
    serde_json::to_writer_pretty(
        writer,
        &AuditJson {
            report,
            summary: true,
            pretty: true,
        },
    )?;
    Ok(())
}

/// Stream the public JSON report without reformatting compact findings before gzip.
pub fn write_spooled_audit_compact(report: &SpooledAudit, writer: impl Write) -> Result<()> {
    write_compact(report, writer, true)
}

pub(crate) fn write_spooled_audit_raw(report: &SpooledAudit, writer: impl Write) -> Result<()> {
    write_compact(report, writer, false)
}

fn write_compact(report: &SpooledAudit, writer: impl Write, summary: bool) -> Result<()> {
    let _lease = report.budget.acquire("JSON export", 1024 * 1024)?;
    serde_json::to_writer(
        writer,
        &AuditJson {
            report,
            summary,
            pretty: false,
        },
    )?;
    Ok(())
}

struct AuditJson<'a> {
    report: &'a SpooledAudit,
    summary: bool,
    pretty: bool,
}

impl Serialize for AuditJson<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let header = self
            .report
            .header
            .as_object()
            .ok_or_else(|| S::Error::custom("expected an audit object"))?;
        let append_summary = self.summary && !header.contains_key("reportSummary");
        let mut object =
            serializer.serialize_map(Some(header.len() + usize::from(append_summary)))?;
        for (key, value) in header {
            match key.as_str() {
                "gate" if self.report.staged_gate => object
                    .serialize_entry(key, &self.report.lists.section(value, "failedCiRules"))?,
                "extras" if value.is_object() => {
                    object.serialize_entry(key, &Extras(self.report, value))?
                }
                "coverage" if self.report.covered.is_some() => {
                    object.serialize_entry(key, &Coverage(self.report, value))?
                }
                "categoryResults" => {
                    object.serialize_entry(key, &Categories(self.report, value, self.pretty))?
                }
                "reportSummary" if self.summary => object.serialize_entry(
                    key,
                    &crate::peers::evidence::Summary(
                        &self.report.report_summary,
                        self.report.peers.as_deref(),
                    ),
                )?,
                _ => object.serialize_entry(key, value)?,
            }
        }
        if append_summary {
            object.serialize_entry(
                "reportSummary",
                &crate::peers::evidence::Summary(
                    &self.report.report_summary,
                    self.report.peers.as_deref(),
                ),
            )?;
        }
        object.end()
    }
}

struct Coverage<'a>(&'a SpooledAudit, &'a Value);
impl Serialize for Coverage<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let fields = self
            .1
            .as_object()
            .ok_or_else(|| S::Error::custom("Invalid coverage"))?;
        let mut map = serializer.serialize_map(Some(fields.len()))?;
        for (key, value) in fields {
            if key == "pages" {
                map.serialize_entry(key, &self.0.covered)?;
            } else {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}

pub(super) struct Extras<'a>(pub(super) &'a SpooledAudit, pub(super) &'a Value);
impl Serialize for Extras<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let extras = self
            .1
            .as_object()
            .ok_or_else(|| S::Error::custom("Invalid report extras"))?;
        let mut map = serializer.serialize_map(Some(extras.len()))?;
        for (key, item) in extras {
            if key == "custom" && item.is_object() {
                map.serialize_entry(key, &self.0.lists.section(item, "extractions"))?;
            } else if key == "crawlIndex" && self.0.inventory.is_some() {
                map.serialize_entry(key, &self.0.inventory)?;
            } else if key == "linkScores" && self.0.scores.is_some() {
                map.serialize_entry(key, &self.0.scores)?;
            } else {
                map.serialize_entry(key, item)?;
            }
        }
        map.end()
    }
}

struct Categories<'a>(&'a SpooledAudit, &'a Value, bool);

impl Serialize for Categories<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let categories = self
            .1
            .as_array()
            .ok_or_else(|| S::Error::custom("expected audit categories"))?;
        let mut seq = serializer.serialize_seq(Some(categories.len()))?;
        for (index, value) in categories.iter().enumerate() {
            let category = value
                .as_object()
                .ok_or_else(|| S::Error::custom("expected an audit category"))?;
            seq.serialize_element(&Category {
                report: self.0,
                index,
                category,
                pretty: self.2,
            })?;
        }
        seq.end()
    }
}

struct Category<'a> {
    report: &'a SpooledAudit,
    index: usize,
    category: &'a Map<String, Value>,
    pretty: bool,
}

impl Serialize for Category<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut object = serializer.serialize_map(Some(self.category.len()))?;
        for (key, value) in self.category {
            if key == "results" {
                object.serialize_entry(key, &Rows(self.report, self.index, self.pretty))?;
            } else {
                object.serialize_entry(key, value)?;
            }
        }
        object.end()
    }
}

struct Rows<'a>(&'a SpooledAudit, usize, bool);

impl Serialize for Rows<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.0.row_count(self.1)))?;
        let mut rows = self.0.rows(self.1).map_err(S::Error::custom)?;
        while let Some(line) = rows.compact_row().map_err(S::Error::custom)? {
            if crate::engine::spooled::indexed(line) {
                let peers = self
                    .0
                    .peers
                    .as_deref()
                    .ok_or_else(|| S::Error::custom("Missing finding index"))?;
                let row = serde_json::from_slice(line).map_err(S::Error::custom)?;
                seq.serialize_element(&crate::peers::Finding(
                    &row,
                    crate::peers::Lists::Live(peers),
                ))?;
            } else if self.2 {
                let row: Value = serde_json::from_slice(line).map_err(S::Error::custom)?;
                seq.serialize_element(&row)?;
            } else {
                let row: &RawValue = serde_json::from_slice(line).map_err(S::Error::custom)?;
                seq.serialize_element(row)?;
            }
        }
        seq.end()
    }
}
