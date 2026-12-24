//! Audit-local lookup only. No fallback to a network fetch.
use super::*;

pub(crate) fn inventory(
    db: &Connection,
    id: &str,
    url: Option<&str>,
    offset: usize,
) -> Result<Value> {
    let snapshot = db.unchecked_transaction()?;
    let omitted: usize = snapshot.query_row(
        "SELECT omitted FROM capture_sets WHERE audit=?",
        [id],
        |r| r.get(0),
    )?;
    let mut query=snapshot.prepare(
        "SELECT seq,url,kind,state,observed,meta FROM capture_entries
         WHERE audit=?1 AND ((?2 IS NULL AND kind='http-html') OR
         (?2 IS NOT NULL AND (url=?2 OR (kind LIKE 'warc-%' AND json_extract(meta,'$.document')=?2))))
         ORDER BY CASE WHEN url=?2 THEN 0 ELSE 1 END, seq LIMIT 101 OFFSET ?3")?;
    let mut items = query
        .query_map(params![id, url, offset], |r| {
            let meta = r.get::<_, String>(5)?;
            let meta: Value = serde_json::from_str(&meta).unwrap_or_default();
            Ok(
                json!({"id":r.get::<_,usize>(0)?,"url":r.get::<_,String>(1)?,
            "kind":r.get::<_,String>(2)?,"state":r.get::<_,String>(3)?,
            "observed":r.get::<_,String>(4)?,"status":meta["status"],
            "documentUrl":meta["url"],"mediaType":meta["headers"]["content-type"]}),
            )
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = items.len() > 100;
    items.truncate(100);
    Ok(json!({"items":items,"more":more,"omitted":omitted}))
}

pub(crate) fn resource(db: &Connection, id: &str, item: u64) -> Result<(String, Vec<u8>)> {
    let (meta, hash, bytes): (String, String, Vec<u8>) = db.query_row(
        "SELECT meta,hash,body FROM capture_entries JOIN capture_bytes USING(audit,hash)
         WHERE audit=? AND seq=? AND kind LIKE 'warc-%' AND state='saved'",
        params![id, item],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    ensure!(
        hash == hex::encode(Sha256::digest(&bytes)),
        "Resource integrity check failed"
    );
    let meta: Value = serde_json::from_str(&meta)?;
    let mime = meta["headers"]["content-type"]
        .as_str()
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    // Never serve arbitrary stored MIME types (especially SVG, HTML or script).
    let kind = match mime.as_str() {
        "image/png" | "image/jpeg" | "image/webp" | "image/gif" => mime,
        _ => "text/plain; charset=utf-8".to_owned(),
    };
    Ok((kind, bytes))
}

#[test]
fn isolates_audits_and_neutralizes_active_content() -> Result<()> {
    let db = crate::resource::temporary_database()?;
    db.execute_batch(
        "CREATE TABLE audits(audit_id TEXT PRIMARY KEY);INSERT INTO audits VALUES('a'),('b');",
    )?;
    db.execute_batch(SCHEMA)?;
    let cap = Capture::new(1, true)?;
    let url = "https://example.test/";
    cap.record(url, "http-html", Some(b"page"), json!({}));
    cap.record(
        "https://example.test/icon",
        "warc-desktop",
        Some(b"<svg/>"),
        json!({"document":url,"headers":{"content-type":"image/svg+xml"}}),
    );
    cap.record(url, "mobile-png", None, json!({}));
    cap.persist(&db, "a")?;
    assert_eq!(
        inventory(&db, "a", None, 0)?["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        inventory(&db, "a", Some(url), 0)?["items"][1]["state"],
        "unavailable"
    );
    assert!(resource(&db, "b", 2).is_err());
    assert_eq!(resource(&db, "a", 2)?.0, "text/plain; charset=utf-8");
    Ok(())
}
