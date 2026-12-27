//! Supplemental data belongs to one saved inventory, outside its immutable audit report.
pub(crate) mod search_console;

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
    #[serde(default)]
    source: String,
    #[serde(default)]
    date: String,
    format: Format,
    input: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Csv,
    List,
    #[serde(rename = "search-console")]
    SearchConsole,
}

enum Scope<'a> {
    Local,
    PagesCsv,
    Property(&'a str),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Batch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queries: Option<search_console::Queries>,
    fields: Vec<String>,
    rows: Vec<Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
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
    Missing(Page),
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

impl Page {
    fn from_record(record: &serde_json::Value) -> Self {
        Self {
            url: text(record, "url").into(),
            status: super::recorded_status(&record["status"]),
            indexability: text(record, "indexability").into(),
        }
    }
}

impl Import {
    pub(crate) fn parse(&self) -> Result<Batch> {
        if matches!(self.format, Format::SearchConsole) {
            return search_console::pages_csv(&self.input);
        }
        ensure!(
            self.input.len() <= 1024 * 1024 && !self.input.contains('\0'),
            "Use at most 1 MiB of text without NUL characters."
        );
        let source = self.source.trim();
        ensure!(
            !source.starts_with("Search Console · ") && !source.starts_with("URL Inspection · "),
            "Choose a different source name. This name is reserved for Google data."
        );
        ensure!(
            !source.is_empty() && source.len() <= 120 && !source.contains(char::is_control),
            "Enter a source of up to 120 bytes."
        );
        ensure!(
            self.date.len() == 10 && self.date.parse::<jiff::civil::Date>().is_ok(),
            "Use a valid observation date (YYYY-MM-DD)."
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
        Ok(Batch {
            queries: None,
            fields,
            rows,
            note: None,
        })
    }

    pub(crate) fn save(&self, store: &Store, id: &str, batch: Batch) -> Result<Option<i64>> {
        if matches!(self.format, Format::SearchConsole) {
            return batch.save(
                store,
                id,
                search_console::CSV_SOURCE,
                &crate::engine::now()[..10],
                Scope::PagesCsv,
            );
        }
        batch.save(store, id, self.source.trim(), &self.date, Scope::Local)
    }
}

impl Batch {
    fn save(
        mut self,
        store: &Store,
        id: &str,
        source: &str,
        date: &str,
        scope: Scope<'_>,
    ) -> Result<Option<i64>> {
        let Some(inventory) = store.inventory_source(id, false)? else {
            return Ok(None);
        };
        self.join(&inventory, scope)?;
        drop(inventory);
        self.insert(&store.connection()?, id, source, date)
            .map(Some)
    }

    fn insert(&self, db: &rusqlite::Connection, id: &str, source: &str, date: &str) -> Result<i64> {
        db.execute(
            "INSERT INTO url_evidence_imports(audit_id,source,observed,imported,data) VALUES(?,?,?,?,?)",
            params![
                id,
                source,
                date,
                crate::engine::now(),
                serde_json::to_string(self)?
            ],
        )?;
        Ok(db.last_insert_rowid())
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
    fn join(&mut self, inventory: &Source<'_>, scope: Scope<'_>) -> Result<()> {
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
        if valid.is_empty() && matches!(scope, Scope::Local) {
            return Ok(());
        }
        let mut eligible = 0;
        let mut sample = Vec::new();
        inventory.visit("rows", |record| {
            let raw = text(record, "url");
            let Ok(url) = input_url(raw) else {
                return Ok(());
            };
            if !matches!(scope, Scope::Local) {
                if let Scope::Property(property) = scope
                    && !search_console::contains(property, &url)
                {
                    return Ok(());
                }
                // Only an exact inventory URL can supply a landing page title.
                if let Some(title) = self.queries.as_mut().and_then(|q| q.titles.get_mut(&url))
                    && let Some(value) = record["title"].as_str().filter(|s| !s.trim().is_empty())
                {
                    *title = Some(value.chars().take(512).collect());
                }
                eligible += 1;
                // At most one inventory page can match each returned observation.
                if sample.len() < valid.len() + search_console::MISSING_SAMPLE {
                    sample.push(Page::from_record(record));
                }
            }
            let add = |slot: &mut Candidate| {
                *slot = match slot {
                    Candidate::Missing => Candidate::Unique(Page::from_record(record)),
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
        if !matches!(scope, Scope::Local) {
            ensure!(
                eligible > 0 || matches!(scope, Scope::PagesCsv),
                "The selected property covers no URLs in this audit."
            );
            let matched: HashSet<_> = self
                .rows
                .iter()
                .filter_map(|r| match &r.outcome {
                    Outcome::Matched(page) => Some(page.url.as_str()),
                    _ => None,
                })
                .collect();
            let missing = eligible - matched.len();
            sample.retain(|p| !matched.contains(p.url.as_str()));
            sample.truncate(search_console::MISSING_SAMPLE);
            let mut note = String::from(if matches!(scope, Scope::PagesCsv) {
                "Pages.csv does not include the reporting period or property."
            } else {
                "Coverage may be incomplete. Google may omit pages."
            });
            if matches!(scope, Scope::Property(_)) && self.rows.len() == search_console::LIMIT {
                note.push_str(" Import stopped at 10,000 rows. Results may be truncated.");
            }
            let duplicates = self
                .rows
                .iter()
                .filter(|r| matches!(r.outcome, Outcome::Duplicate))
                .count();
            let unmatched = self
                .rows
                .iter()
                .filter(|r| matches!(r.outcome, Outcome::Unmatched))
                .count();
            note.push_str(&format!(
                " Imported {} row{} · {} matched · {unmatched} unmatched · {duplicates} duplicate{}.",
                self.rows.len(),
                if self.rows.len() == 1 { "" } else { "s" },
                matched.len(),
                if duplicates == 1 { "" } else { "s" }
            ));
            if missing > 0 {
                note.push_str(&format!(
                    " Missing pages: {missing} ({} shown). A missing page has no confirmed match, so its metrics are unknown.",
                    sample.len()
                ));
            }
            if unmatched > 0 || duplicates > 0 {
                note.push_str(" Only the first match for each audit URL counts toward totals.");
            }
            self.note = Some(note);
            self.rows.extend(sample.into_iter().map(|page| Observation {
                row: 0,
                input: String::new(),
                values: Vec::new(),
                outcome: Outcome::Missing(page),
            }));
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
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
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
        let mut current = load(id)?;
        let previous = against.map(load).transpose()?;
        view.note = current.note.take();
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
                Outcome::Missing(page) => push(
                    "missing",
                    Some(page),
                    None,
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
