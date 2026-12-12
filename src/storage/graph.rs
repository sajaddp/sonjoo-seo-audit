//! Transactional projections of a staged crawl index. The archive remains complete.
use super::*;
use crate::explorer::staged::Staged;
pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS native_covered_pages(
    audit_id TEXT NOT NULL REFERENCES native_audits(audit_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL, url TEXT NOT NULL, PRIMARY KEY(audit_id,ordinal)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS native_crawl_index(
    audit_id TEXT PRIMARY KEY REFERENCES native_audits(audit_id) ON DELETE CASCADE,
    pages INTEGER NOT NULL, links INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS native_crawl_rows(
    audit_id TEXT NOT NULL REFERENCES native_crawl_index(audit_id) ON DELETE CASCADE,
    url TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(audit_id,url)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS native_crawl_edges(
    audit_id TEXT NOT NULL REFERENCES native_crawl_index(audit_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL, source TEXT NOT NULL, target TEXT NOT NULL, data TEXT NOT NULL,
    PRIMARY KEY(audit_id,ordinal)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS native_incoming ON native_crawl_edges(audit_id,target);
CREATE INDEX IF NOT EXISTS native_outgoing ON native_crawl_edges(audit_id,source);";

pub(super) fn write(db: &Connection, id: &str, index: &Staged) -> Result<()> {
    db.execute("INSERT INTO native_crawl_index VALUES(?1,0,0)", [id])?;
    let mut pages = 0usize;
    let mut links = 0usize;
    let mut insert = db.prepare("INSERT INTO native_crawl_rows VALUES(?1,?2,?3)")?;
    index.visit("rows", |url, data| {
        pages += insert.execute(params![id, url, data])?;
        Ok(())
    })?;
    let mut insert = db.prepare(
        "INSERT INTO native_crawl_edges VALUES(?1,?2,?3,json_extract(?4,'$.targetUrl'),?4)",
    )?;
    index.visit("links", |source, data| {
        links += insert.execute(params![id, links, source, data])?;
        Ok(())
    })?;
    let mut insert = db.prepare("INSERT INTO native_crawl_url_evidence VALUES(?1,?2,?3)")?;
    index.visit("details", |url, data| {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(data.as_bytes())?;
        insert.execute(params![id, url, encoder.finish()?])?;
        Ok(())
    })?;
    db.execute(
        "UPDATE native_crawl_index SET pages=?2,links=?3 WHERE audit_id=?1",
        params![id, pages, links],
    )?;
    Ok(())
}

pub(super) fn counts(db: &Connection, id: &str) -> Result<Option<(usize, usize)>> {
    Ok(db
        .query_row(
            "SELECT pages,links FROM native_crawl_index WHERE audit_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

// Only the existing callers requesting a complete JSON collection use this adapter.
pub(super) fn fill(db: &Connection, id: &str, index: &mut Value, with_links: bool) -> Result<()> {
    let Some((pages, links)) = counts(db, id)? else {
        return Ok(());
    };
    for (name, expected, sql) in [
        (
            "rows",
            pages,
            "SELECT data FROM native_crawl_rows WHERE audit_id=?1 ORDER BY url",
        ),
        (
            "links",
            links,
            "SELECT data FROM native_crawl_edges WHERE audit_id=?1 ORDER BY ordinal",
        ),
    ] {
        if name == "links" && !with_links {
            continue;
        }
        let mut query = db.prepare(sql)?;
        let mut rows = query.query([id])?;
        let mut values = Vec::new();
        while let Some(row) = rows.next()? {
            values.push(serde_json::from_str(row.get_ref(0)?.as_str()?)?);
        }
        ensure!(
            values.len() == expected,
            "Incomplete saved crawl index section {name}"
        );
        index[name] = Value::Array(values);
    }
    Ok(())
}

pub(super) fn detail(db: &Connection, id: &str, request: Request<'_>) -> Result<Inventory> {
    let measured=db.query_row("SELECT coalesce(json_extract(result,'$.extras.crawlIndex.coverage.measured')>0,0) FROM native_audits WHERE audit_id=?1",[id],|r|r.get(0))?;
    let mut inventory = Inventory {
        available: true,
        graph: true,
        graph_measured: measured,
        ..Default::default()
    };
    let Some(data) = db
        .query_row(
            "SELECT data FROM native_crawl_rows WHERE audit_id=?1 AND url=?2",
            params![id, request.url],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(inventory);
    };
    inventory.record_url(&serde_json::from_str(&data)?, request);
    if request.section == Section::Overview {
        if let Some(bytes) = db
            .query_row(
                "SELECT evidence FROM native_crawl_url_evidence WHERE audit_id=?1 AND url=?2",
                params![id, request.url],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?
        {
            inventory.evidence =
                serde_json::from_reader(BufReader::new(GzDecoder::new(bytes.as_slice())))?;
        }
    }
    crate::explorer::staged::read_links(db, id, request, &mut inventory)?;
    Ok(inventory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{context::Context, engine::AuditOptions, explorer};
    #[test]
    fn graph_projection_matches_staged_rows_and_rolls_back_on_edge_error() -> Result<()> {
        let root = "https://example.test/";
        let next = "https://example.test/next";
        let pages = [
            Context::from_html(
                root,
                "<a href='/next'>first</a><a href='/next' rel='nofollow'>second</a>",
            ),
            Context::from_html(next, "<a href='/'>home</a>"),
        ];
        let records = [
            json!({"url":root,"statusCode":200}),
            json!({"url":next,"statusCode":200}),
        ];
        let index = crate::crawl_inventory::Inventory::import(&records, &json!({}))?;
        index.register_pages(&pages[..], true)?;
        let staged = explorer::capture_from_source(
            &AuditOptions {
                url: root.into(),
                crawl: true,
                ..Default::default()
            },
            &pages[..],
            &[] as &[Context],
            &index,
            &json!({"measured":2}),
            str::to_owned,
            None,
        )?;
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(AUDIT_SCHEMA)?;
        db.execute_batch(SCHEMA)?;
        db.execute("INSERT INTO native_audits(audit_id,domain,source,result)VALUES('test','example.test','cli',?1)",[serde_json::to_string(&json!({"extras":{"crawlIndex":staged.header}}))?])?;
        db.execute_batch("CREATE TRIGGER fail_edge BEFORE INSERT ON native_crawl_edges BEGIN SELECT raise(ABORT,'disk full'); END;")?;
        {
            let transaction = db.transaction()?;
            assert!(write(&transaction, "test", &staged).is_err());
        }
        assert_eq!(counts(&db, "test")?, None);
        db.execute_batch("DROP TRIGGER fail_edge;")?;
        write(&db, "test", &staged)?;
        assert_eq!(counts(&db, "test")?, Some((2, 3)));
        let expected = serde_json::to_value(&staged)?;
        let mut index = staged.header.clone();
        fill(&db, "test", &mut index, true)?;
        assert_eq!(index["rows"], expected["rows"]);
        assert_eq!(index["links"], expected["links"]);
        for section in [Section::Overview, Section::Outlinks, Section::Inlinks] {
            for offset in [0, 1, 2] {
                let request = Request {
                    url: root,
                    section,
                    offset,
                    limit: 1,
                };
                let view = |v: Inventory| v.response(Findings::default(), section);
                let direct = view(Inventory::from_value(&expected, request));
                assert_eq!(direct, view(staged.url_detail(request)?));
                assert_eq!(direct, view(detail(&db, "test", request)?));
            }
        }
        db.execute("DELETE FROM native_crawl_edges WHERE ordinal=0", [])?;
        assert!(fill(&db, "test", &mut index, true).is_err());
        Ok(())
    }
}
