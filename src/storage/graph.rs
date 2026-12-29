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
CREATE TABLE IF NOT EXISTS native_inventory(
    audit_id TEXT NOT NULL REFERENCES native_crawl_index(audit_id) ON DELETE CASCADE,
    url TEXT NOT NULL, status, finalUrl, finalStatus, canonical, indexability, sources, depth,
    inlinkCount, orphanCandidate, measurement, title, metaDescription, h1, h1Count, wordCount,
    contentType, responseTimeMs, redirectCount, robotsDirectives, canonicalState, internalOutlinkCount,
    externalOutlinkCount, rendered, lcpMs, cls, inpMs, error, linkCoverage, customExtraction,
    path, titleState, descriptionState, h1State, foldedUrl, PRIMARY KEY(audit_id,url)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS native_inventory_title ON native_inventory(audit_id,title,url);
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

pub(super) fn inventory_stats(db: &Connection, id: &str) -> Result<Option<String>> {
    let Some((pages, _)) = counts(db, id)? else {
        return Ok(None);
    };
    db.execute("DELETE FROM native_inventory WHERE audit_id=?1", [id])?;
    let mut insert = crate::explorer::inventory_insert(db)?;
    let mut sources = std::collections::BTreeSet::new();
    let mut measured = 0usize;
    let mut count = 0usize;
    let mut lease = crate::resource::MemoryBudget::reader().acquire("inventory reader", 0)?;
    let mut query = db.prepare("SELECT data FROM native_crawl_rows WHERE audit_id=?1")?;
    let mut cursor = query.query([id])?;
    while let Some(row) = cursor.next()? {
        let data = row.get_ref(0)?.as_str()?;
        lease.cover_json(data.as_bytes())?;
        let row: Value = serde_json::from_str(data)?;
        crate::explorer::index_inventory_row(&mut insert, id, &row)?;
        count += 1;
        measured += usize::from(crate::explorer::measurement(&row) == "measured");
        for source in row["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !sources.contains(source) {
                sources.insert(source.to_owned());
            }
        }
    }
    ensure!(count == pages, "Incomplete saved crawl index section rows");
    Ok(Some(
        json!({"measured":measured,"sources":sources}).to_string(),
    ))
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
        inventory.evidence = url_evidence(db, id, request.url)?.unwrap_or_default();
    }
    crate::explorer::staged::read_links(db, id, request, &mut inventory)?;
    Ok(inventory)
}

pub(super) fn url_evidence(db: &Connection, id: &str, url: &str) -> Result<Option<Value>> {
    let mut stmt =
        db.prepare("SELECT evidence FROM native_crawl_url_evidence WHERE audit_id=?1 AND url=?2")?;
    let mut rows = stmt.query((id, url))?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let data = row.get_ref(0)?.as_blob()?;
    let value = crate::resource::OwnedDocument::default().decode(&mut GzDecoder::new(data))?;
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{context::Context, engine::AuditOptions, explorer};

    fn saved_inventory(rows: &[Value]) -> Result<explorer::Source<'static>> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(AUDIT_SCHEMA)?;
        db.execute_batch(archive::SCHEMA)?;
        db.execute_batch(SCHEMA)?;
        db.execute("INSERT INTO native_audits(audit_id,domain,source,result) VALUES('test','example.test','cli','{}')", [])?;
        db.execute(
            "INSERT INTO native_crawl_index VALUES('test',?1,0)",
            [rows.len()],
        )?;
        for row in rows {
            db.execute(
                "INSERT INTO native_crawl_rows VALUES('test',?1,?2)",
                params![row["url"].as_str(), row.to_string()],
            )?;
        }
        archive::write(&db, "test", std::io::Cursor::new([1u8]), 1)?;
        archive::save_dashboard(&db, "test", &json!({}), |out| Ok(out.write_all(b"{}")?))?;
        Ok(explorer::Source {
            header: json!({}),
            run: Value::Null,
            rows: explorer::SourceRows::Indexed {
                db,
                id: "test".into(),
                counts: (rows.len(), 0),
            },
        })
    }

    fn check_windows(
        source: &explorer::Source<'_>,
        filters: &[(&str, &str)],
        size: usize,
    ) -> Result<()> {
        let query = explorer::InventoryQuery::parse(|name| {
            filters.iter().find(|(k, _)| *k == name).map(|p| p.1)
        })?;
        for offset in [0, size, size * 2] {
            let scan = query.listing(
                offset,
                size,
                &mut Default::default(),
                Value::clone,
                |visit| {
                    source.visit("rows", visit)?;
                    Ok(Some(source.header.clone()))
                },
            )?;
            let window =
                query.window(source, offset, size, &mut Default::default(), Value::clone)?;
            assert_eq!(window, scan, "{filters:?} at {offset}");
        }
        Ok(())
    }

    #[test]
    fn indexed_order_matches_scan_for_all_columns_and_ties() -> Result<()> {
        let source = saved_inventory(&[
            json!({"url":"https://example.test/a","title":"ÉCHO","wordCount":10,"sources":["link"],"status":200}),
            json!({"url":"https://example.test/b","title":"écho","wordCount":2,"sources":["entry"],"rendered":true}),
            json!({"url":"https://example.test/c","title":"  ","wordCount":10,"rendered":false}),
            json!({"url":"https://example.test/d","title":"فارسی","responseTimeMs":1.5}),
            json!({"url":"https://example.test/e","error":"timeout"}),
        ])?;
        for field in explorer::columns(true).chain(["customExtraction"]) {
            for order in ["asc", "desc"] {
                check_windows(&source, &[("sort", field), ("order", order)], 2)?;
            }
        }
        Ok(())
    }

    #[test]
    fn indexed_filters_keep_scope_counts_and_sorted_pages() -> Result<()> {
        let source = saved_inventory(&[
            json!({"url":"https://example.test/a/x","status":200.0,"title":"Z","depth":1,"inlinkCount":2,"contentType":"text/HTML","canonical":"https://example.test/É","canonicalState":"self","metaDescription":" ","indexability":"indexable","sources":["entry"]}),
            json!({"url":"https://example.test/a/y","status":404,"title":" ","h1":"Y","depth":2,"orphanCandidate":true}),
            json!({"url":"https://example.test/a/z","title":"A","indexability":"robots-blocked"}),
            json!({"url":"https://example.test/b?q=/a/","title":"B","status":200,"sources":["link"]}),
        ])?;
        for (key, value) in [
            ("path", "/a/"),
            ("path", "%' OR 1=1 --"),
            ("status", "200"),
            ("status", "0200"),
            ("measurement", "unmeasured"),
            ("measurement", "robots-blocked"),
            ("indexability", "indexable"),
            ("orphans", "true"),
            ("maxDepth", "1"),
            ("minInlinks", "2"),
            ("contentType", "HTML"),
            ("canonical", "é"),
            ("canonicalState", "self"),
            ("titleState", "missing"),
            ("titleState", "unmeasured"),
            ("h1State", "present"),
            ("descriptionState", "missing"),
            ("source", "link"),
            ("urlRegex", "/a/[xy]$"),
        ] {
            check_windows(&source, &[(key, value)], 1)?;
            check_windows(
                &source,
                &[(key, value), ("sort", "title"), ("order", "desc")],
                2,
            )?;
        }
        check_windows(
            &source,
            &[("path", "/a/"), ("status", "200"), ("maxDepth", "1")],
            1,
        )
    }

    #[test]
    fn indexed_search_preserves_unicode_literal_substrings_and_field_boundaries() -> Result<()> {
        let source = saved_inventory(&[
            json!({"url":"https://example.test/Docs/A","title":"ÉCHO فارسی","h1":"مراجعة","status":200}),
            json!({"url":"https://example.test/Docs/B","title":"İSTANBUL","metaDescription":"رقم 50%_","status":200}),
            json!({"url":"https://example.test/Docs/C","canonical":"https://example.test/СТРАНИЦА","finalUrl":"https://example.test/网页"}),
            json!({"url":"https://example.test/other","title":"echo","h1":"فارسی"}),
        ])?;
        for term in [
            "DOCS/a",
            "écho",
            "  فارسی ",
            "مراجعة",
            "i\u{307}stanbul",
            "50%_",
            "страница",
            "网页",
            "echoفارسی",
            "' OR 1=1 --",
        ] {
            check_windows(&source, &[("q", term)], 1)?;
            check_windows(
                &source,
                &[
                    ("q", term),
                    ("path", "/Docs/"),
                    ("sort", "title"),
                    ("order", "desc"),
                ],
                1,
            )?;
        }
        Ok(())
    }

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
        db.execute_batch(archive::SCHEMA)?;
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
        archive::write(&db, "test", std::io::Cursor::new([1u8]), 1)?;
        archive::save_dashboard(&db, "test", &json!({}), |out| Ok(out.write_all(b"{}")?))?;
        let expected = serde_json::to_value(&staged)?;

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
        let source = explorer::Source {
            header: staged.header.clone(),
            run: Value::Null,
            rows: explorer::SourceRows::Indexed {
                db,
                id: "test".into(),
                counts: (2, 3),
            },
        };
        check_windows(&source, &[], 1)?;
        for status in ["200", "404"] {
            check_windows(&source, &[("status", status)], 1)?;
        }
        for name in ["rows", "links"] {
            let mut actual = Vec::new();
            source.visit(name, |row| {
                actual.push(row.clone());
                Ok(())
            })?;
            assert_eq!(Value::Array(actual), expected[name]);
        }
        if let explorer::SourceRows::Indexed { db, .. } = &source.rows {
            db.execute("DELETE FROM native_crawl_edges WHERE ordinal=0", [])?;
        }
        assert!(source.visit("links", |_| Ok(())).is_err());
        Ok(())
    }
}
