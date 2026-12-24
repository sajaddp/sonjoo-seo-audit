//! WARC 1.1 export of decoded HTTP observations, one SQLite row at a time.
use super::*;
use anyhow::Context;
use std::io::Write;

fn record_id() -> String {
    let mut id = rand::random::<[u8; 16]>();
    id[6] = (id[6] & 15) | 0x40;
    id[8] = (id[8] & 63) | 0x80;
    let s = hex::encode(id);
    format!(
        "<urn:uuid:{}-{}-{}-{}-{}>",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    )
}

fn record(
    out: &mut impl Write,
    kind: &str,
    date: &str,
    mime: &str,
    fields: &str,
    prefix: &str,
    body: &[u8],
) -> Result<()> {
    let digest = Sha256::new()
        .chain_update(prefix.as_bytes())
        .chain_update(body)
        .finalize();
    write!(
        out,
        "WARC/1.1\r\nWARC-Type: {kind}\r\nWARC-Record-ID: {}\r\nWARC-Date: {date}\r\n{fields}Content-Type: {mime}\r\nWARC-Block-Digest: sha256:{}\r\nContent-Length: {}\r\n\r\n{prefix}",
        record_id(),
        hex::encode(digest),
        prefix.len() + body.len()
    )?;
    out.write_all(body)?;
    out.write_all(b"\r\n\r\n")?;
    Ok(())
}

pub(crate) fn export(db: &Connection, id: &str, mut out: impl Write) -> Result<()> {
    visit(db, id, |bytes, _| Ok(out.write_all(bytes)?))
}

pub(super) struct Response<'a> {
    pub url: &'a url::Url,
    pub date: &'a str,
    pub status: u16,
    pub mime: &'a str,
    pub hash: &'a str,
    pub page: bool,
}

pub(super) fn visit(
    db: &Connection,
    id: &str,
    mut emit: impl FnMut(&[u8], Option<Response<'_>>) -> Result<()>,
) -> Result<()> {
    let mut out = Vec::new();

    let snapshot = db.unchecked_transaction()?;
    let omitted: usize = snapshot
        .query_row(
            "SELECT omitted FROM capture_sets WHERE audit=? AND warc=1",
            [id],
            |r| r.get(0),
        )
        .context("No WARC capture retained")?;
    let info = format!(
        "software: Sonjoo {}\r\nformat: WARC File Format 1.1\r\ndescription: Decoded HTTP bodies with selected headers. DOM snapshots excluded. {omitted} capture events omitted.\r\n\r\n",
        env!("CARGO_PKG_VERSION")
    );
    record(
        &mut out,
        "warcinfo",
        &jiff::Timestamp::now().to_string(),
        "application/warc-fields",
        "WARC-Filename: crawl.warc\r\n",
        "",
        info.as_bytes(),
    )?;
    emit(&out, None)?;
    out.clear();
    let mut query=snapshot.prepare("SELECT url,kind,state,observed,meta,hash,body FROM capture_entries LEFT JOIN capture_bytes USING(audit,hash)
        WHERE audit=? AND kind LIKE 'warc-%' ORDER BY seq")?;
    let mut rows = query.query([id])?;
    while let Some(row) = rows.next()? {
        let url = crate::context::validate_url(row.get_ref(0)?.as_str()?)?;
        let source = row.get_ref(1)?.as_str()?;
        let state = row.get_ref(2)?.as_str()?;
        let date = row
            .get_ref(3)?
            .as_str()?
            .parse::<jiff::Timestamp>()?
            .to_string();
        let meta: Value = serde_json::from_str(row.get_ref(4)?.as_str()?)?;
        ensure!(
            matches!(
                source,
                "warc-http" | "warc-redirect" | "warc-desktop" | "warc-mobile"
            ),
            "Unknown capture source"
        );
        let mut fields = format!("WARC-Target-URI: {url}\r\nWARC-Sonjoo-Source: {source}\r\n");
        if let Some(page) = meta["document"].as_str() {
            fields.push_str(&format!(
                "WARC-Sonjoo-Document: {}\r\n",
                crate::context::validate_url(page)?
            ));
        }
        if state != "saved" {
            record(
                &mut out,
                "metadata",
                &date,
                "application/json",
                &fields,
                "",
                json!({"state":state}).to_string().as_bytes(),
            )?;
            emit(&out, None)?;
            out.clear();
            continue;
        }
        let bytes = row.get_ref(6)?.as_blob()?;
        let hash = row.get_ref(5)?.as_str()?;
        ensure!(
            hash == hex::encode(Sha256::digest(bytes)),
            "Captured body digest mismatch"
        );
        let status = reqwest::StatusCode::from_u16(
            meta["status"]
                .as_u64()
                .context("Missing status")?
                .try_into()?,
        )?;
        let mut http = format!(
            "HTTP/1.1 {} {}\r\n",
            status.as_u16(),
            status.canonical_reason().unwrap_or("")
        );
        for (name, value) in meta["headers"].as_object().context("Missing headers")? {
            let value = value.as_str().context("Invalid header")?;
            ensure!(
                name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !value.chars().any(char::is_control),
                "Invalid HTTP field"
            );
            http.push_str(&format!("{name}: {value}\r\n"));
        }
        if source == "warc-redirect" {
            fields.push_str("WARC-Truncated: unspecified\r\n");
        } else if !matches!(status.as_u16(), 100..=199 | 204 | 304) {
            http.push_str(&format!("Content-Length: {}\r\n", bytes.len()));
        }
        http.push_str("\r\n");
        fields.push_str(&format!("WARC-Payload-Digest: sha256:{hash}\r\n"));
        record(
            &mut out,
            "response",
            &date,
            "application/http; msgtype=response",
            &fields,
            &http,
            bytes,
        )?;
        let mime = meta["headers"]["content-type"]
            .as_str()
            .unwrap_or("application/octet-stream")
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        emit(
            &out,
            Some(Response {
                url: &url,
                date: &date,
                status: status.as_u16(),
                mime,
                hash,
                page: source == "warc-http",
            }),
        )?;
        out.clear();
    }
    Ok(())
}
