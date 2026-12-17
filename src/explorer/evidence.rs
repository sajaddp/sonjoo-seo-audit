//! Supplemental data belongs to one saved inventory, outside its immutable audit report.
use super::{Source, input_url, safe_cell, text, url_rows};
use crate::{
    storage::Store,
    url_filter::{UrlFilter, UrlFilterOptions},
};
use anyhow::{Result, ensure};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Import {
    source: String,
    date: String,
    format: Format,
    input: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Csv,
    List,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Batch {
    fields: Vec<String>,
    rows: Vec<Observation>,
}

#[derive(Serialize, Deserialize)]
struct Observation {
    row: usize,
    input: String,
    values: Vec<String>,
    outcome: Outcome,
}

#[derive(Serialize, Deserialize)]
enum Outcome {
    Matched(Page),
    Invalid,
    Ambiguous,
    Unmatched,
    Duplicate,
}

#[derive(Clone, Serialize, Deserialize)]
struct Page {
    url: String,
    status: Option<u16>,
    indexability: String,
}

impl Import {
    pub(crate) fn for_logs(source: &str, date: &str, csv: bool, input: String) -> Result<Batch> {
        Self {
            source: source.into(),
            date: date.into(),
            format: if csv { Format::Csv } else { Format::List },
            input,
        }
        .parse()
    }

    pub(crate) fn parse(&self) -> Result<Batch> {
        let source = self.source.trim();
        ensure!(
            !source.is_empty() && source.len() <= 120 && !source.contains(char::is_control),
            "Enter a source of up to 120 bytes."
        );
        ensure!(
            self.date.len() == 10 && self.date.parse::<jiff::civil::Date>().is_ok(),
            "Use a valid observation date (YYYY-MM-DD)."
        );
        ensure!(
            self.input.len() <= 1024 * 1024 && !self.input.contains('\0'),
            "Use at most 1 MiB of text without NUL characters."
        );
        let csv = matches!(self.format, Format::Csv);
        let entries = url_rows(&self.input, csv)?;
        ensure!(!entries.records.is_empty(), "Enter at least one URL row.");
        ensure!(
            !csv || entries.header.is_some(),
            "CSV requires a URL column."
        );
        let mut names = HashSet::new();
        let mut fields = Vec::new();
        if let Some(header) = entries.header {
            ensure!(header.len() <= 33, "Use at most 32 evidence columns.");
            for (index, name) in header.iter().enumerate() {
                let name = name.trim();
                ensure!(
                    !name.is_empty()
                        && name.len() <= 120
                        && !name.contains(char::is_control)
                        && names.insert(name.to_lowercase()),
                    "Use unique, nonempty column names of up to 120 bytes."
                );
                if index != entries.column {
                    fields.push(name.to_owned());
                }
            }
        }
        let rows = entries
            .records
            .into_iter()
            .map(|(row, record)| {
                let input = record
                    .get(entries.column)
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches('\u{feff}');
                let valid = record.len() == fields.len() + 1;
                Observation {
                    row,
                    input: input.to_owned(),
                    values: if valid {
                        record
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| *i != entries.column)
                            .map(|(_, v)| v.to_owned())
                            .collect()
                    } else {
                        Vec::new()
                    },
                    outcome: if valid {
                        Outcome::Unmatched
                    } else {
                        Outcome::Invalid
                    },
                }
            })
            .collect();
        Ok(Batch { fields, rows })
    }

    pub(crate) fn save(&self, store: &Store, id: &str, mut batch: Batch) -> Result<Option<i64>> {
        let Some(inventory) = store.inventory_source(id, false)? else {
            return Ok(None);
        };
        batch.join(&inventory)?;
        drop(inventory);
        let db = store.connection()?;
        db.execute(
            "INSERT INTO url_evidence_imports(audit_id,source,observed,imported,data) VALUES(?,?,?,?,?)",
            params![
                id,
                self.source.trim(),
                self.date,
                crate::engine::now(),
                serde_json::to_string(&batch)?
            ],
        )?;
        Ok(Some(db.last_insert_rowid()))
    }
}

// Limit the lookup to the requested identities even for a multi-million-page crawl.
#[derive(Default)]
enum Candidate {
    #[default]
    Missing,
    Unique(Page),
    Ambiguous,
}

impl Batch {
    pub(crate) fn visit_input(
        self,
        mut visit: impl FnMut(usize, &str, Option<BTreeMap<&str, &str>>) -> Result<()>,
    ) -> Result<()> {
        for row in &self.rows {
            let fields = (!matches!(row.outcome, Outcome::Invalid)).then(|| {
                self.fields
                    .iter()
                    .map(String::as_str)
                    .zip(row.values.iter().map(String::as_str))
                    .collect()
            });
            visit(row.row, &row.input, fields)?;
        }
        Ok(())
    }

    fn join(&mut self, inventory: &Source<'_>) -> Result<()> {
        let filters: Option<UrlFilterOptions> =
            serde_json::from_value(inventory.run["crawlFilters"].clone())?;
        let normalized = |url: &str| {
            filters
                .as_ref()
                .map(|f| UrlFilter::normalize_with_options(url, f))
        };
        let mut exact = HashMap::<String, Candidate>::new();
        let mut folded = HashMap::<String, Candidate>::new();
        let mut valid = Vec::new();
        for row in &mut self.rows {
            let Ok(url) = input_url(&row.input) else {
                row.input = crate::storage::scrub_url(&row.input);
                row.values.clear();
                row.outcome = Outcome::Invalid;
                continue;
            };
            if matches!(row.outcome, Outcome::Invalid) {
                continue;
            }
            if let Some(key) = normalized(&url) {
                folded.entry(key).or_default();
            }
            exact.entry(url.clone()).or_default();
            valid.push((row, url));
        }
        if valid.is_empty() {
            return Ok(());
        }
        inventory.visit("rows", |record| {
            let raw = text(record, "url");
            let Ok(url) = input_url(raw) else {
                return Ok(());
            };
            let add = |slot: &mut Candidate| {
                *slot = match slot {
                    Candidate::Missing => Candidate::Unique(Page {
                        url: raw.into(),
                        status: super::recorded_status(&record["status"]),
                        indexability: text(record, "indexability").into(),
                    }),
                    _ => Candidate::Ambiguous,
                };
            };
            if let Some(slot) = exact.get_mut(&url) {
                add(slot)
            }
            if let Some(key) = normalized(&url)
                && let Some(slot) = folded.get_mut(&key)
            {
                add(slot)
            }
            Ok(())
        })?;
        let mut seen = HashSet::new();
        for (row, url) in valid {
            let candidate = match &exact[&url] {
                Candidate::Missing => normalized(&url)
                    .and_then(|key| folded.get(&key))
                    .unwrap_or(&Candidate::Missing),
                other => other,
            };
            row.outcome = match candidate {
                Candidate::Unique(page) if seen.insert(page.url.clone()) => {
                    Outcome::Matched(page.clone())
                }
                Candidate::Unique(_) => Outcome::Duplicate,
                Candidate::Ambiguous => Outcome::Ambiguous,
                Candidate::Missing if seen.insert(url) => Outcome::Unmatched,
                Candidate::Missing => Outcome::Duplicate,
            };
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Provenance {
    id: i64,
    source: String,
    date: String,
    imported: String,
}

#[derive(Default, Serialize)]
pub(crate) struct View {
    imports: Vec<Provenance>,
    batch: Option<i64>,
    against: Option<i64>,
    columns: Vec<String>,
    counts: BTreeMap<&'static str, usize>,
    rows: Vec<Vec<String>>,
}

impl View {
    pub(crate) fn load(
        store: &Store,
        audit: &str,
        batch: Option<i64>,
        against: Option<i64>,
        outcome: &str,
        search: &str,
    ) -> Result<Option<Self>> {
        let mut db = store.connection()?;
        let tx = db.transaction()?;
        if !tx
            .prepare("SELECT 1 FROM native_audits WHERE audit_id=?")?
            .exists([audit])?
        {
            return Ok(None);
        }
        let mut list = tx.prepare(
            "SELECT id,source,observed,imported FROM url_evidence_imports
             WHERE audit_id=? ORDER BY id DESC",
        )?;
        let imports = list
            .query_map([audit], |r| {
                Ok(Provenance {
                    id: r.get(0)?,
                    source: r.get(1)?,
                    date: r.get(2)?,
                    imported: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let batch = batch.or_else(|| imports.first().map(|p| p.id));
        if [batch, against]
            .into_iter()
            .flatten()
            .any(|id| !imports.iter().any(|p| p.id == id))
        {
            return Ok(None);
        }
        let mut view = View {
            imports,
            batch,
            against,
            ..Self::default()
        };
        let Some(id) = batch else {
            return Ok(Some(view));
        };
        let load = |id: i64| -> Result<Batch> {
            let raw: String = tx.query_row(
                "SELECT data FROM url_evidence_imports WHERE audit_id=? AND id=?",
                params![audit, id],
                |row| row.get(0),
            )?;
            Ok(serde_json::from_str(&raw)?)
        };
        let current = load(id)?;
        let previous = against.map(load).transpose()?;
        view.compare(&current, previous.as_ref(), outcome, search);
        Ok(Some(view))
    }

    fn compare(&mut self, current: &Batch, previous: Option<&Batch>, outcome: &str, search: &str) {
        self.columns = ["Result", "Inventory URL", "HTTP", "Indexability"]
            .map(String::from)
            .into();
        for (prefix, batch) in [("", Some(current)), ("Previous ", previous)] {
            if let Some(batch) = batch {
                self.columns
                    .extend([format!("{prefix}Row"), format!("{prefix}Input URL")]);
                self.columns.extend(
                    batch
                        .fields
                        .iter()
                        .map(|name| format!("{prefix}Value: {name}")),
                );
            }
        }
        let search = search.to_lowercase();
        let mut push = |label: &'static str,
                        page: Option<&Page>,
                        row: Option<&Observation>,
                        before: Option<&Observation>| {
            *self.counts.entry(label).or_default() += 1;
            if !outcome.is_empty() && label != outcome {
                return;
            }
            let mut cells = vec![
                label.to_string(),
                page.map_or_else(String::new, |p| p.url.clone()),
                page.and_then(|p| p.status)
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                page.map_or_else(String::new, |p| p.indexability.clone()),
            ];
            for (record, batch) in [(row, Some(current)), (before, previous)] {
                if let Some(batch) = batch {
                    let end = cells.len() + 2 + batch.fields.len();
                    if let Some(record) = record {
                        cells.push(record.row.to_string());
                        cells.push(record.input.clone());
                        cells.extend_from_slice(&record.values);
                    }
                    cells.resize(end, String::new());
                }
            }
            if search.is_empty() || cells.iter().any(|v| v.to_lowercase().contains(&search)) {
                self.rows.push(cells);
            }
        };
        // Only confirmed matches may join across imports. Absence is never zero.
        let mut remaining = BTreeMap::new();
        if let Some(previous) = previous {
            for row in &previous.rows {
                if let Outcome::Matched(page) = &row.outcome {
                    remaining.insert(&page.url, (page, row));
                }
            }
        }
        for row in &current.rows {
            match &row.outcome {
                Outcome::Matched(page) => push(
                    "matched",
                    Some(page),
                    Some(row),
                    remaining.remove(&page.url).map(|(_, r)| r),
                ),
                Outcome::Duplicate => push("duplicate", None, Some(row), None),
                Outcome::Ambiguous => push("ambiguous", None, Some(row), None),
                Outcome::Unmatched => push("unmatched", None, Some(row), None),
                Outcome::Invalid => push("invalid", None, Some(row), None),
            }
        }
        for (page, row) in remaining.into_values() {
            push("previous-only", Some(page), None, Some(row));
        }
    }

    pub(crate) fn csv(&self) -> Result<Vec<u8>> {
        let mut writer = csv::Writer::from_writer(Vec::new());
        let mut fields = Vec::new();
        let mut values = Vec::new();
        for (prefix, id) in [("", self.batch), ("Previous ", self.against)] {
            if let Some(p) = self.imports.iter().find(|p| Some(p.id) == id) {
                fields.extend(["Source", "Date", "Imported"].map(|v| format!("{prefix}{v}")));
                values.extend([&p.source, &p.date, &p.imported]);
            }
        }
        writer.write_record(fields.iter().chain(&self.columns))?;
        for row in &self.rows {
            writer.write_record(
                values
                    .iter()
                    .copied()
                    .chain(row)
                    .map(|v| safe_cell(v.as_str().into()).into_owned()),
            )?;
        }
        Ok(writer.into_inner()?)
    }
}
