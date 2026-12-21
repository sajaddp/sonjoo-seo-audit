//! Dashboard-only exports. Snapshot the selected projection under the same
//! project lock as imports, then release the lock before encoding or sending.
use super::*;
mod workbook;
use std::io::{BufWriter, Write};

const MAX: u64 = 1024 * MIB;

pub(super) struct Rows {
    file: BufWriter<File>,
    columns: Vec<String>,
    count: u64,
    bytes: u64,
    pub(super) include_paths: bool,
    workbook: Option<workbook::Totals>,
}
impl Rows {
    pub(super) fn push(&mut self, mut row: Value) -> Result<()> {
        let fields = row.as_object().context("Expected a log result")?;
        ensure!(
            !fields.contains_key("detail")
                && !fields.contains_key("destinationDetail")
                && (self.include_paths || !fields.contains_key("address")),
            "Private results cannot be exported"
        );
        if let Some(totals) = &mut self.workbook {
            totals.project(&mut row);
        }
        for key in row.as_object().unwrap().keys() {
            if !self.columns.contains(key) {
                self.columns.push(key.clone());
            }
        }
        let bytes = serde_json::to_vec(&row)?;
        self.bytes += bytes.len() as u64 + 1;
        ensure!(
            self.bytes <= MAX,
            "Export snapshot exceeds 1 GiB. Narrow the filters."
        );
        self.file.write_all(&bytes)?;
        self.file.write_all(b"\n")?;
        self.count += 1;
        Ok(())
    }
}

pub(super) fn address(path: &str) -> &str {
    path.split(['?', '#']).next().unwrap_or_default()
}

pub(crate) struct Download {
    pub file: File,
    pub preview: Value,
}

fn cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => crate::explorer::safe_cell(s.as_str().into()).into_owned(),
        _ => value.to_string(),
    }
}

fn check(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "Export cancelled");
    Ok(())
}

pub(crate) fn prepare(
    input: Value,
    excel: bool,
    sheets: bool,
    cancel: &AtomicBool,
) -> Result<Download> {
    let title = if sheets {
        crate::sheets::title(&input)?
    } else {
        ""
    };
    let project = input["project"].as_str().context("Select a log project")?;
    let mut rows = Rows {
        file: BufWriter::new(tempfile::tempfile()?),
        columns: vec!["key".into(), "events".into()],
        count: 0,
        bytes: 0,
        include_paths: excel && input["includePaths"] == true,
        workbook: excel.then(|| workbook::Totals::new(sheets)),
    };
    let store = Project::acquire(&service::root(), project)?;
    let mut report = match input["view"].as_str() {
        Some("crawlers") => {
            let mut query: activity::Query = serde_json::from_value(input["query"].clone())
                .context("Invalid activity selection")?;
            query.after = None;
            store.crawlers_report(&query, cancel, Some(&mut rows))?
        }
        Some("coverage") => {
            let mut query: coverage::Query = serde_json::from_value(input["query"].clone())
                .context("Invalid coverage selection")?;
            query.after = None;
            store.coverage_report(&query, cancel, Some(&mut rows))?
        }
        _ => bail!("Choose activity or coverage"),
    };
    drop(store);
    ensure!(
        report.get("matchingGroups").unwrap_or(&report["matched"]) == rows.count,
        "Incomplete report selection"
    );
    ensure!(rows.count > 0, "No matching rows to export.");
    ensure!(
        !excel || rows.count <= 1_048_575,
        "Excel supports 1,048,575 data rows. Use CSV or narrow the filters."
    );
    let mut scope = report["scope"].take();
    // Never echo raw search text, project names, local config or file paths.
    scope.as_object_mut().unwrap().remove("definitions");
    if !report["searchField"].is_null() {
        scope["redactedSearchField"] = report["searchField"].clone();
    }
    if report["group"].is_null() {
        scope["dataset"] = report["dataset"]["name"].clone();
        scope["comparison"] = report["comparison"]["name"].clone();
    } else {
        scope["from"] = report["overview"]["from"].clone();
        scope["until"] = report["overview"]["until"].clone();
        scope["resultGroup"] = report["group"].clone();
    }
    scope["observedFirst"] = report["overview"]["first"].clone();
    scope["observedLast"] = report["overview"]["last"].clone();
    scope["verify"] = json!(input["query"]["verify"] == true);
    if scope["source"].is_null() {
        scope["source"] = json!("all");
    }
    let generated = crate::engine::now();
    rows.file.rewind()?;
    let mut file = tempfile::tempfile()?;
    let preview = if let Some(totals) = rows.workbook.take() {
        let mut description =
            totals.write(&mut file, rows, scope, &report["zone"], &generated, cancel)?;
        description["title"] = json!(title);
        description
    } else {
        let metadata = [
            generated,
            rows.count.to_string(),
            cell(&report["zone"]),
            scope.to_string(),
        ];
        let mut csv = csv::Writer::from_writer(&mut file);
        csv.write_record(rows.columns.iter().map(String::as_str).chain([
            "generatedUtc",
            "rowCount",
            "zone",
            "filters",
        ]))?;
        let mut total = 0;
        for line in BufReader::new(rows.file.into_inner()?).lines() {
            check(cancel)?;
            let item: Value = serde_json::from_str(&line?)?;
            let cells = rows
                .columns
                .iter()
                .map(|k| cell(&item[k]))
                .collect::<Vec<_>>();
            total += cells
                .iter()
                .chain(&metadata)
                .map(String::len)
                .sum::<usize>() as u64;
            ensure!(total <= MAX, "Export exceeds 1 GiB. Narrow the selection.");
            csv.write_record(cells.iter().chain(&metadata))?;
        }
        csv.flush()?;
        Value::Null
    };
    check(cancel)?;
    file.rewind()?;
    Ok(Download { file, preview })
}

#[test]
fn spreadsheet_formulas_are_escaped() {
    assert_eq!(cell(&json!(" =SUM(1,2)")), "' =SUM(1,2)");
}
