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
    // A render can be retained even if the HTTP body was omitted. Rank
    // before pagination so one URL cannot occupy multiple history rows.
    let mut query = snapshot.prepare(if url.is_none() {
        "WITH candidates AS (
           SELECT seq, row_number() OVER (PARTITION BY url ORDER BY
             state='saved' DESC, CASE kind WHEN 'http-html' THEN 0
             WHEN 'desktop-dom' THEN 1 WHEN 'mobile-dom' THEN 2 ELSE 3 END, seq) AS priority
           FROM capture_entries WHERE audit=?1 AND kind IN
             ('http-html','desktop-dom','mobile-dom','desktop-png','mobile-png'))
         SELECT seq,url,kind,state,observed,meta FROM capture_entries
         WHERE audit=?1 AND seq IN (SELECT seq FROM candidates WHERE priority=1)
         ORDER BY seq LIMIT 101 OFFSET ?3"
    } else {
        // The stored key can be the pre-redirect address. Prefer an exact
        // saved page, otherwise follow a single retained final-URL alias.
        "WITH chosen AS (
           SELECT url FROM capture_entries WHERE audit=?1 AND state='saved'
           AND kind IN ('http-html','desktop-dom','mobile-dom','desktop-png','mobile-png')
           AND (url=?2 OR json_extract(meta,'$.url')=?2)
           ORDER BY kind LIKE '%-png', url=?2 DESC, seq LIMIT 1
         ), addresses AS (SELECT ?2 AS url UNION SELECT url FROM chosen)
         SELECT seq,url,kind,state,observed,meta FROM capture_entries
         WHERE audit=?1 AND (url IN addresses OR
           (kind LIKE 'warc-%' AND json_extract(meta,'$.document') IN addresses))
         ORDER BY CASE WHEN kind NOT LIKE 'warc-%' THEN 0 WHEN url=?2 THEN 1 ELSE 2 END, seq
         LIMIT 101 OFFSET ?3"
    })?;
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
    let dom_only = "https://example.test/rendered";
    let shot_only = "https://example.test/screenshot";
    cap.record(dom_only, "desktop-png", Some(b"png"), json!({}));
    cap.record(dom_only, "desktop-dom", Some(b"rendered"), json!({}));
    cap.record(shot_only, "mobile-png", Some(b"png"), json!({}));
    cap.persist(&db, "a")?;
    let list = inventory(&db, "a", None, 1)?;
    assert_eq!(list["items"][0]["kind"], "desktop-dom");
    assert_eq!(list["items"][1]["url"], shot_only);
    assert_eq!(
        inventory(&db, "a", None, 0)?["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        inventory(&db, "a", Some(url), 0)?["items"][1]["state"],
        "unavailable"
    );
    assert!(resource(&db, "b", 2).is_err());
    assert_eq!(resource(&db, "a", 2)?.0, "text/plain; charset=utf-8");
    Ok(())
}

#[test]
fn redirected_pages_keep_their_resources_and_prefer_exact_captures() -> Result<()> {
    let db = crate::resource::temporary_database()?;
    db.execute_batch(
        "CREATE TABLE audits(audit_id TEXT PRIMARY KEY);INSERT INTO audits VALUES('a'),('b');",
    )?;
    db.execute_batch(SCHEMA)?;
    let old = "https://example.test/old";
    let target = "https://example.test/new";
    for (audit, exact) in [("a", false), ("b", true)] {
        let cap = Capture::new(1, true)?;
        cap.record(old, "http-html", Some(b"alias"), json!({"url":target}));
        cap.record(
            "https://example.test/icon",
            "warc-mobile",
            Some(b"image"),
            json!({"document":old}),
        );
        if exact {
            cap.record(target, "desktop-dom", Some(b"exact"), json!({"url":target}));
        }
        cap.persist(&db, audit)?;
        let result = inventory(&db, audit, Some(target), 0)?;
        let rows = result["items"].as_array().unwrap();
        assert_eq!(rows[0]["url"], if exact { target } else { old });
        assert_eq!(rows[0]["documentUrl"], target);
        assert_eq!(rows.len(), if exact { 1 } else { 2 });
    }
    Ok(())
}
