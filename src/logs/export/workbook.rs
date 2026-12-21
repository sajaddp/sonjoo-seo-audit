//! One workbook for local Excel downloads and Drive conversion.
use super::*;
use crate::reports::professional::xlsx::{Cell, Table};
use rust_xlsxwriter::Workbook;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Totals {
    sheets: bool,
    requests: u64,
    statuses: BTreeMap<String, u64>,
    coverage: BTreeMap<String, u64>,
}

impl Totals {
    pub fn new(sheets: bool) -> Self {
        Self {
            sheets,
            ..Self::default()
        }
    }

    pub fn project(&mut self, row: &mut Value) {
        self.requests += row["events"].as_u64().unwrap_or_default();
        if let Some(state) = row["state"].as_str() {
            *self.coverage.entry(state.to_owned()).or_default() += 1;
        }
        let fields = row.as_object_mut().unwrap();
        for name in ["outcomes", "identities", "addressSources"] {
            if let Some(Value::Object(counts)) = fields.get_mut(name) {
                if name == "outcomes" {
                    for (status, count) in counts.iter() {
                        *self.statuses.entry(status.clone()).or_default() +=
                            count.as_u64().unwrap_or_default();
                    }
                }
                fields[name] = json!(
                    counts
                        .iter()
                        .map(|(key, n)| format!("{key} ({n})"))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }
        for name in ["bytes", "durationUs"] {
            if let Some(Value::Object(stats)) = fields.remove(name) {
                for (key, value) in stats {
                    if !value.is_null() {
                        fields.insert(format!("{name}.{key}"), value);
                    }
                }
            }
        }
        for name in ["primary", "comparison"] {
            if let Some(Value::Object(evidence)) = fields.remove(name) {
                fields.insert(format!("{name}.row"), evidence["row"].clone());
                if let Some(audit) = evidence.get("audit").and_then(Value::as_object) {
                    for (key, value) in audit {
                        fields.insert(format!("{name}.{key}"), value.clone());
                    }
                }
            }
        }
    }

    pub fn write(
        self,
        file: &mut File,
        mut rows: Rows,
        scope: Value,
        zone: &Value,
        generated: &str,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        let group = scope["resultGroup"].as_str().unwrap_or("coverage");
        let name = match group {
            "url" | "variant" | "coverage" => "URLs",
            "event" => "Requests",
            _ => "Activity",
        };
        let paths = rows.columns.iter().any(|k| k == "address");
        let mut summary = vec![
            ("Matching rows".into(), json!(rows.count)),
            ("Requests".into(), json!(self.requests)),
        ];
        for (code, count) in self.statuses {
            summary.push((format!("HTTP {code}"), json!(count)));
        }
        for (state, count) in self.coverage {
            summary.push((format!("Coverage · {state}"), json!(count)));
        }
        let mut settings = vec![
            ("Generated (UTC)".into(), json!(generated)),
            ("Time zone".into(), zone.clone()),
            (
                "Page addresses".into(),
                json!(if paths {
                    "Host and path only"
                } else {
                    "Hidden"
                }),
            ),
        ];
        for (key, value) in scope.as_object().unwrap() {
            if value.is_null()
                || value.as_array().is_some_and(Vec::is_empty)
                || (key == "resultGroup" && value == &scope["group"])
            {
                continue;
            }
            let value = match value {
                Value::String(group) if matches!(key.as_str(), "group" | "resultGroup") => {
                    json!(group_title(group))
                }
                Value::String(sort) if key == "sort" => json!(match sort.as_str() {
                    "most" => "Most requests first",
                    "least" => "Fewest requests first",
                    "bytes" => "Largest average response first",
                    "duration" => "Longest average duration first",
                    _ => "Group key",
                }),
                Value::Array(items) => json!(items.iter().map(cell).collect::<Vec<_>>().join(", ")),
                _ => value.clone(),
            };
            settings.push((label(key), value));
        }
        let priority = [
            "address",
            "key",
            "events",
            "latestStatus",
            "status",
            "state",
            "previous",
            "last",
            "outcomes",
            "totalBytes",
            "durationUs.average",
            "first",
            "clientErrors",
            "serverErrors",
        ];
        rows.columns
            .retain(|key| !(zone == "UTC" && key.starts_with("local")));
        rows.columns.sort_by_key(|key| {
            if paths && key == "key" {
                return priority.len() + 1;
            }
            priority
                .iter()
                .position(|k| k == key)
                .unwrap_or(priority.len())
        });
        let headers: Vec<_> = rows
            .columns
            .iter()
            .map(|key| {
                if key == "key" {
                    group_title(group).to_owned()
                } else {
                    label(key)
                }
            })
            .collect();
        let cells = (rows.count + 1) * headers.len() as u64
            + 2 * (summary.len() + settings.len() + 2) as u64;
        ensure!(
            !self.sheets || cells <= 10_000_000,
            "Google Sheets supports 10 million cells. Narrow the selection."
        );
        let mut book = Workbook::new();
        pairs(&mut book, "Summary", "Metric", &summary)?;
        let mut table = Table::new(
            &mut book,
            name,
            headers.iter().map(|h| {
                let width = match h.as_str() {
                    "Host and path" => 52,
                    h if h.contains("ID") || h.contains("UTC") || h.contains("local") => 38,
                    _ => (h.len() as u16 + 4).clamp(18, 60),
                };
                (h.as_str(), width)
            }),
            1,
        )?;
        if headers.len() > 8 {
            table.collapse_details(8)?;
        }
        let mut sample = Vec::new();
        let mut total = 0;
        for line in BufReader::new(rows.file.into_inner()?).lines() {
            check(cancel)?;
            let mut item: Value = serde_json::from_str(&line?)?;
            if matches!(group, "status" | "source")
                && let Some(n) = item["key"].as_str().and_then(|v| v.parse::<u64>().ok())
            {
                item["key"] = json!(n);
            }
            let cells = rows
                .columns
                .iter()
                .map(|k| typed(&item[k]))
                .collect::<Result<Vec<_>>>()?;
            total += cells
                .iter()
                .map(|v| match v {
                    Cell::Text(text) => text.len() as u64,
                    Cell::Blank => 0,
                    _ => 8,
                })
                .sum::<u64>();
            ensure!(total <= MAX, "Export exceeds 1 GiB. Narrow the selection.");
            table.write(cells)?;
            if self.sheets && sample.len() < 3 {
                sample.push(
                    rows.columns
                        .iter()
                        .map(|k| cell(&item[k]))
                        .collect::<Vec<_>>(),
                );
            }
        }
        table.filter()?;
        pairs(&mut book, "Report settings", "Setting", &settings)?;
        check(cancel)?;
        book.save_to_writer(file)?;
        Ok(
            json!({"columns":headers,"sample":sample,"rows":rows.count,"generated":generated,"sheet":name,"includePaths":paths,"summary":summary,"settings":settings}),
        )
    }
}

fn pairs(book: &mut Workbook, name: &str, heading: &str, values: &[(String, Value)]) -> Result<()> {
    let mut table = Table::new(book, name, [(heading, 36), ("Value", 65)], 0)?;
    for (key, value) in values {
        table.write([key.as_str().into(), typed(value)?])?;
    }
    Ok(())
}

fn typed(value: &Value) -> Result<Cell<'_>> {
    if let Value::String(s) = value {
        let text = crate::explorer::safe_cell(s.as_str().into());
        ensure!(
            text.encode_utf16().count() <= 32767,
            "Cell exceeds the Excel limit of 32,767 characters. Use CSV."
        );
        return Ok(Cell::Text(text));
    }
    Ok(value.into())
}

fn group_title(group: &str) -> &'static str {
    match group {
        "url" | "variant" | "coverage" => "URL ID",
        "event" => "Request ID",
        "ai" => "AI source, day and URL ID",
        "agent" => "Agent ID",
        "device" => "Googlebot device",
        "country" => "Estimated country",
        "ip" => "IP address ID",
        "directory" => "Directory ID",
        "day" => "Day",
        "hour" => "Hour",
        "source" => "Source number",
        "status" => "HTTP status",
        _ => "Crawler",
    }
}

fn label(key: &str) -> String {
    match key {
        "address" => "Host and path",
        "events" => "Requests",
        "previous" => "Previous requests",
        "latestStatus" => "Latest HTTP status",
        "status" => "HTTP status",
        "first" => "First request (UTC)",
        "last" => "Last request (UTC)",
        "latestStatusAt" => "Latest status time (UTC)",
        "localFirst" => "First request (local)",
        "localLast" => "Last request (local)",
        "outcomes" => "HTTP status (requests)",
        "identities" => "Crawler identity (requests)",
        "addressSources" => "IP source (requests)",
        "bytes.atOrAbove" => "Responses ≥ 1 MiB",
        "durationUs.atOrAbove" => "Requests ≥ 1 second",
        "url" => "Path ID",
        "distinctUrls" => "Distinct URLs",
        "durationUs.average" => "Mean duration (µs)",
        "durationUs.min" => "Min duration (µs)",
        "durationUs.max" => "Max duration (µs)",
        "durationUs.samples" => "Timed requests",
        "bytes.min" => "Min response bytes",
        "bytes.max" => "Max response bytes",
        "bytes.average" => "Mean response bytes",
        "bytes.samples" => "Responses with size",
        "group" => "Group by",
        "resultGroup" => "Row type",
        "redactedSearchField" => "Search field (text hidden)",
        "observedFirst" => "First observed (UTC)",
        "observedLast" => "Last observed (UTC)",
        "urls" => "Selected path IDs",
        "inconsistent" => "Multiple HTTP statuses",
        "state" => "Coverage",
        "bot" => "Crawler",
        "from" => "Start (inclusive)",
        "until" => "End (exclusive)",
        "verify" => "Online verification",
        _ => {
            let mut title = String::new();
            for c in key.chars() {
                if c == '.' {
                    title.push(' ');
                } else if title.is_empty() {
                    title.extend(c.to_uppercase());
                } else if c.is_ascii_uppercase() {
                    title.push(' ');
                    title.push(c.to_ascii_lowercase());
                } else {
                    title.push(c);
                }
            }
            return title;
        }
    }
    .into()
}
