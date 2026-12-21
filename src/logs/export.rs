//! Dashboard-only exports. Snapshot the redacted projection under the same
//! project lock as imports, then release the lock before encoding or sending.
use super::*;
use rust_xlsxwriter::Workbook;
use std::io::{BufWriter, Write};

pub(crate) const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const MAX: u64 = 1024 * MIB;

pub(super) struct Rows {
    file: BufWriter<File>,
    columns: Vec<String>,
    count: u64,
    bytes: u64,
}
impl Rows {
    pub(super) fn push(&mut self, row: &Value) -> Result<()> {
        let fields = row.as_object().context("Expected a log result")?;
        ensure!(
            !fields.contains_key("detail") && !fields.contains_key("destinationDetail"),
            "Private results cannot be exported"
        );
        for key in fields.keys() {
            if !self.columns.contains(key) {
                self.columns.push(key.clone());
            }
        }
        let bytes = serde_json::to_vec(row)?;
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
    let title = input["title"].as_str().unwrap_or("").trim();
    ensure!(
        !sheets
            || ((1..=120).contains(&title.chars().count()) && !title.contains(char::is_control)),
        "Name the new spreadsheet (up to 120 characters)."
    );
    let project = input["project"].as_str().context("Select a log project")?;
    let mut rows = Rows {
        file: BufWriter::new(tempfile::tempfile()?),
        columns: vec!["key".into(), "events".into()],
        count: 0,
        bytes: 0,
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
    let metadata = [
        generated.clone(),
        rows.count.to_string(),
        cell(&report["zone"]),
        scope.to_string(),
    ];
    let mut columns = rows.columns.clone();
    columns.extend(["generatedUtc", "rowCount", "zone", "filters"].map(String::from));
    ensure!(
        !sheets || (rows.count + 1) * columns.len() as u64 <= 10_000_000,
        "Google Sheets supports 10 million cells. Narrow the selection."
    );
    let mut file = tempfile::tempfile()?;
    let mut workbook = Workbook::new();
    let mut csv = csv::Writer::from_writer(&mut file);
    let mut sheet = if excel {
        Some(workbook.add_worksheet_with_constant_memory()?)
    } else {
        None
    };
    let mut preview = Vec::new();
    let mut write = |index: u32, cells: &[String]| -> Result<()> {
        check(cancel)?;
        if let Some(ws) = &mut sheet {
            for (i, text) in cells.iter().enumerate() {
                ensure!(
                    text.encode_utf16().count() <= 32767,
                    "Cell exceeds the Excel limit of 32,767 characters. Use CSV."
                );
                if index > 0
                    && matches!(
                        columns[i].as_str(),
                        "events"
                            | "previous"
                            | "rowCount"
                            | "status"
                            | "distinctPaths"
                            | "distinctUrls"
                            | "totalBytes"
                            | "line"
                            | "source"
                    )
                    && let Ok(n) = text.parse::<u64>()
                    && n < 1_000_000_000_000_000
                {
                    ws.write_number(index, i as u16, n as f64)?;
                } else {
                    ws.write_string(index, i as u16, text)?;
                }
            }
        } else {
            csv.write_record(cells)?;
        }
        Ok(())
    };
    write(0, &columns)?;
    rows.file.rewind()?;
    let mut total = 0;
    for (i, line) in BufReader::new(rows.file.into_inner()?).lines().enumerate() {
        let item: Value = serde_json::from_str(&line?)?;
        let mut cells = rows
            .columns
            .iter()
            .map(|k| cell(&item[k]))
            .collect::<Vec<_>>();
        cells.extend_from_slice(&metadata);
        total += cells.iter().map(String::len).sum::<usize>() as u64;
        ensure!(total <= MAX, "Export exceeds 1 GiB. Narrow the selection.");
        write(i as u32 + 1, &cells)?;
        if sheets && i < 3 {
            preview.push(cells);
        }
    }
    csv.flush()?;
    drop(csv);
    if excel {
        workbook.save_to_writer(&mut file)?;
    }
    check(cancel)?;
    file.rewind()?;
    Ok(Download {
        file,
        preview: json!({"title":title,"columns":columns,"sample":preview,"rows":rows.count,"generated":generated}),
    })
}

use crate::explorer::evidence::search_console::{Session, client};

// A single-use preview owns the exact local workbook shown for consent.
pub(crate) struct Preview {
    id: String,
    file: File,
    title: String,
    expires: Instant,
}

impl Preview {
    pub fn new(mut download: Download) -> (Self, Value) {
        let id = hex::encode(rand::random::<[u8; 16]>());
        download.preview["id"] = json!(id);
        let title = download.preview["title"].as_str().unwrap().to_owned();
        (
            Self {
                id,
                title,
                file: download.file,
                expires: Instant::now() + Duration::from_secs(300),
            },
            download.preview,
        )
    }

    pub fn expired(&self, id: &Value) -> bool {
        id == &self.id && self.expires <= Instant::now()
    }
    pub fn matches(&self, input: &Value) -> bool {
        input["id"] == self.id && input["confirm"] == true && self.expires > Instant::now()
    }

    pub fn upload(mut self, session: &mut Session, cancel: &AtomicBool) -> Result<Value> {
        let Session::Connected { token, .. } = session else {
            bail!("Connect Google Sheets and preview the report again.")
        };
        let token = token.clone();
        let http = client()?;
        let size = self.file.metadata()?.len();
        let body = json!({"name":self.title,"mimeType":"application/vnd.google-apps.spreadsheet"});
        let start = http
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&fields=id")
            .bearer_auth(&token)
            .header("Content-Type", "application/json")
            .header("X-Upload-Content-Type", XLSX)
            .header("X-Upload-Content-Length", size)
            .body(body.to_string())
            .send()
            .ok()
            .context("Could not start Google Drive upload.")?;
        validate_status(start.status().as_u16(), session)?;
        let location = start
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| url::Url::parse(v).ok())
            .filter(|url| {
                url.origin().ascii_serialization() == "https://www.googleapis.com"
                    && url.path() == "/upload/drive/v3/files"
            })
            .context("Google did not provide a valid upload destination.")?;
        // A lost response can mean a successful write. Query this same
        // upload session before sending more data, never recreate the file.
        let mut offset = 0;
        let mut retries = 0;
        let mut probe = false;
        let mut buf = vec![0; MIB as usize];
        loop {
            check(cancel)?;
            let n = (size - offset).min(MIB) as usize;
            let end = offset + n as u64;
            let request = http.put(location.clone()).bearer_auth(&token);
            let request = if probe {
                request
                    .header("Content-Length", 0)
                    .header("Content-Range", format!("bytes */{size}"))
            } else {
                self.file.seek(std::io::SeekFrom::Start(offset))?;
                self.file.read_exact(&mut buf[..n])?;
                request
                    .header("Content-Type", XLSX)
                    .header(
                        "Content-Range",
                        format!("bytes {offset}-{}/{size}", end - 1),
                    )
                    .body(buf[..n].to_vec())
            };
            let response = request.send().ok();
            let status = response.as_ref().map_or(0, |r| r.status().as_u16());
            if matches!(status, 0 | 429 | 500..=599) && retries < 2 {
                retries += 1;
                probe = true;
                std::thread::sleep(Duration::from_secs(retries));
                continue;
            }
            if status == 308 {
                let range = response
                    .as_ref()
                    .and_then(|r| r.headers().get("range"))
                    .map(|v| v.to_str())
                    .transpose()?;
                let uploaded = resume_offset(range, size)?;
                ensure!(
                    uploaded <= end && (uploaded > offset || probe && uploaded == offset),
                    "Google did not confirm the uploaded range."
                );
                if uploaded > offset {
                    retries = 0;
                }
                probe = false;
                offset = uploaded;
                continue;
            }
            validate_status(status, session)?;
            ensure!(end == size, "Google did not confirm the full report.");
            let data: Value =
                serde_json::from_reader(response.unwrap().take(16384)).unwrap_or_default();
            let id = data["id"]
                .as_str()
                .filter(|v| {
                    !v.is_empty()
                        && v.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                })
                .context("Check Google Drive before retrying. No spreadsheet ID was returned.")?;
            return Ok(json!({"url":format!("https://docs.google.com/spreadsheets/d/{id}")}));
        }
    }
}

fn validate_status(status: u16, session: &mut Session) -> Result<()> {
    match status {
        200 | 201 => Ok(()),
        401 => {
            *session = Session::Disconnected;
            bail!("Access expired or was revoked. Reconnect Google Sheets.")
        }
        403 | 429 => bail!("Check Drive API access and quota. Wait before previewing again."),
        _ => bail!("Upload not confirmed. Check Google Drive before retrying."),
    }
}

fn resume_offset(range: Option<&str>, size: u64) -> Result<u64> {
    let Some(range) = range else { return Ok(0) };
    range
        .strip_prefix("bytes=0-")
        .and_then(|v| v.parse::<u64>().ok())
        .and_then(|v| v.checked_add(1))
        .filter(|v| *v < size)
        .context("Invalid Drive upload range.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_resume_from_confirmed_ranges_and_forget_revoked_access() {
        assert_eq!(resume_offset(None, 100).unwrap(), 0);
        assert_eq!(resume_offset(Some("bytes=0-23"), 100).unwrap(), 24);
        for bad in ["bytes=1-9", "bytes=0-100", "bytes=0-18446744073709551615"] {
            assert!(resume_offset(Some(bad), 100).is_err());
        }
        let mut session = Session::Connected {
            token: "test".into(),
            expires: Instant::now() + Duration::from_secs(60),
            properties: vec![],
        };
        assert!(validate_status(429, &mut session).is_err());
        assert!(matches!(session, Session::Connected { .. }));
        assert!(validate_status(401, &mut session).is_err());
        assert!(matches!(session, Session::Disconnected));
        assert_eq!(cell(&json!(" =SUM(1,2)")), "' =SUM(1,2)");
    }
}
