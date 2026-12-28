//! One local workbook snapshot per consent, shared by audit and log exports.
use crate::explorer::evidence::search_console::{Session, client};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(crate) const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const MIB: u64 = 1 << 20;

#[derive(Debug)]
pub(crate) struct CellLimit;

impl std::fmt::Display for CellLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Google Sheets supports 10 million cells. Download Excel instead.")
    }
}

pub(crate) fn title(input: &Value) -> Result<&str> {
    let title = input["title"].as_str().unwrap_or("").trim();
    ensure!(
        (1..=120).contains(&title.chars().count()) && !title.contains(char::is_control),
        "Name the new spreadsheet (up to 120 characters)."
    );
    Ok(title)
}

// A single-use preview owns the exact local workbook shown for consent.
pub(crate) struct Preview {
    id: String,
    file: File,
    title: String,
    expires: Instant,
}

impl Preview {
    pub fn new(file: File, mut description: Value) -> Result<(Self, Value)> {
        let id = hex::encode(rand::random::<[u8; 16]>());
        description["id"] = json!(id);
        let title = title(&description)?.to_owned();
        Ok((
            Self {
                id,
                title,
                file,
                expires: Instant::now() + Duration::from_secs(300),
            },
            description,
        ))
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
            ensure!(!cancel.load(Ordering::Relaxed), "Export cancelled");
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
            pending: None,
        };
        assert!(validate_status(429, &mut session).is_err());
        assert!(matches!(session, Session::Connected { .. }));
        assert!(validate_status(401, &mut session).is_err());
        assert!(matches!(session, Session::Disconnected));
    }
}
