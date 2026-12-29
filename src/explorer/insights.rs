//! Disk-backed projections of one selection. Membership always refers to source URLs.
mod content;
mod editorial;
mod link_ideas;
mod semantic;
pub(crate) mod social;
use super::{InventoryQuery, Source, choice, recorded_status, safe_cell, text};
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::io::Write;

pub(crate) struct Filters<'a> {
    pub view: &'a str,
    terms: &'a str,
    review: Option<&'a str>,
    pub(crate) queries: Value,
    method: &'a str,
    space: Option<&'a str>,
    pub(crate) progress: &'a (dyn Fn(&'static str, usize) + Sync),
    pub(crate) cancelled: &'a (dyn Fn() -> bool + Sync),
    platform: Option<&'a str>,
    problem: Option<&'a str>,
    quality: Option<&'a str>,
    region: Option<&'a str>,
    link_scope: Option<&'a str>,
    link_type: Option<&'a str>,
    search: String,
    source: &'a str,
    n: usize,
    threshold: f64,
    topic: Option<usize>,
    reference: Option<&'a str>,
}
impl<'a> Filters<'a> {
    pub fn parse(view: &'a str, get: impl Fn(&str) -> Option<&'a str>) -> Result<Self> {
        let search = get("anchorSearch").unwrap_or("");
        ensure!(
            search.chars().count() <= 200,
            "Search up to 200 characters."
        );
        let threshold = get("threshold").unwrap_or("0.7").parse::<f64>()?;
        ensure!(
            (0.0..=1.0).contains(&threshold),
            "Use a cosine threshold from 0 to 1."
        );
        let terms = get("terms").unwrap_or("");
        ensure!(
            terms.chars().count() <= 512,
            "Use at most 512 characters for terminology."
        );
        Ok(Self {
            view,
            terms,
            review: get("reviewOptions"),
            queries: Value::Null,
            method: choice("embedding", get("embedding"), &["word", "sentence"])?.unwrap_or("word"),
            space: get("space"),
            progress: &|_, _| {},
            cancelled: &|| false,
            threshold,
            topic: get("topic").map(str::parse).transpose()?,
            platform: choice("platform", get("platform"), &["og", "twitter"])?,
            problem: choice(
                "problem",
                get("problem"),
                &[
                    "missing",
                    "duplicate",
                    "conflict",
                    "relative",
                    "invalid",
                    "fallback",
                    "unmeasured",
                ],
            )?,

            reference: get("reference").filter(|s| !s.is_empty()),
            source: choice(
                "textSource",
                get("textSource"),
                &["body", "title", "headings", "anchors"],
            )?
            .unwrap_or("body"),
            n: choice("n", get("n"), &["1", "2", "3", "4", "5"])?
                .unwrap_or("2")
                .parse()?,
            search: search.to_lowercase(),
            quality: choice(
                "quality",
                get("quality"),
                &["empty", "generic", "other", "unassessed"],
            )?,
            region: choice(
                "linkRegion",
                get("linkRegion"),
                &[
                    "Header",
                    "Navigation",
                    "Main content",
                    "Footer",
                    "Other",
                    "Unknown",
                ],
            )?,
            link_scope: choice("linkScope", get("linkScope"), &["internal", "external"])?,
            link_type: choice("linkType", get("linkType"), &["follow", "nofollow"])?,
        })
    }
}

pub(crate) struct Insights {
    db: Connection,
    budget: crate::resource::MemoryBudget,
    columns: &'static [&'static str],
    sql: &'static str,
    coverage: Value,
}

impl Insights {
    pub(crate) fn reach(
        source: &Source<'_>,
        selection: &InventoryQuery<'_>,
        group: &str,
        cancelled: &dyn Fn() -> bool,
        scan: impl FnOnce(&mut dyn FnMut(&str, bool) -> Result<()>) -> Result<bool>,
    ) -> Result<Self> {
        let db = crate::resource::scratch()?;
        db.execute_batch(
            "CREATE TABLE pages(url TEXT PRIMARY KEY, affected INTEGER, bucket TEXT) WITHOUT ROWID",
        )?;
        {
            let mut add = db.prepare(
                "INSERT INTO pages(url,affected) VALUES(?1,?2)
                ON CONFLICT(url) DO UPDATE SET affected=max(affected,excluded.affected)",
            )?;
            let exact = scan(&mut |url, affected| {
                ensure!(!cancelled(), "Analysis cancelled.");
                ensure!(!url.is_empty(), "Missing page URL.");
                add.execute(params![url, affected])?;
                Ok(())
            })?;
            ensure!(exact, "Page-level evidence is unavailable for this report.");
            let mut record = db.prepare("UPDATE pages SET bucket=?2 WHERE url=?1")?;
            source.visit("rows", |row| {
                ensure!(!cancelled(), "Analysis cancelled.");
                if selection.matches(row) {
                    let bucket = match text(row, "indexability") {
                        "indexable" => "indexable",
                        "noindex" | "canonical-elsewhere" | "redirect" | "non-html" => {
                            "non-indexable"
                        }
                        "http-status"
                            if recorded_status(&row["status"]).is_some_and(|s| s >= 300) =>
                        {
                            "non-indexable"
                        }
                        _ => "unknown",
                    };
                    record.execute([text(row, "url"), bucket])?;
                }
                Ok(())
            })?;
        }
        if selection.has_filters() {
            db.execute("DELETE FROM pages WHERE bucket IS NULL", [])?;
        }
        let measured: usize = db.query_row("SELECT COUNT(*) FROM pages", [], |r| r.get(0))?;
        db.execute("DELETE FROM pages WHERE NOT affected", [])?;
        let coverage=db.query_row("SELECT COUNT(*),COUNT(*) FILTER(WHERE bucket='indexable'),
            COUNT(*) FILTER(WHERE bucket='non-indexable'),COUNT(*) FILTER(WHERE bucket='unknown' OR bucket IS NULL) FROM pages",
            [],|r|Ok(json!({"measured":measured,"all":r.get::<_,usize>(0)?,
            "indexable":r.get::<_,usize>(1)?,"non-indexable":r.get::<_,usize>(2)?,"unknown":r.get::<_,usize>(3)?})))?;
        if group != "all" {
            db.execute(
                "DELETE FROM pages WHERE coalesce(bucket,'unknown')!=?1",
                [group],
            )?;
        }
        Ok(Self {
            db,
            budget: source.budget(),
            columns: &["Source URL", "Indexability", "In inventory"],
            sql: "SELECT json_array(url,coalesce(bucket,'unknown'),bucket IS NOT NULL) FROM pages ORDER BY url",
            coverage,
        })
    }

    pub fn build(
        source: Source<'_>,
        selection: &InventoryQuery<'_>,
        filters: &Filters<'_>,
        scan: impl FnOnce(&mut dyn FnMut(&Value) -> Result<()>) -> Result<bool>,
    ) -> Result<Self> {
        if filters.view == "link-ideas" {
            return link_ideas::analyze(&source, selection, filters);
        }
        if filters.view == "editorial" {
            return editorial::analyze(&source, selection, filters);
        }
        if filters.view == "social" {
            return social::analyze(&source, selection, filters);
        }
        if filters.view == "semantic" {
            if filters.method == "sentence" {
                return semantic::sentences(source, selection, filters);
            }
            let path = std::env::var_os("SONJOO_EMBEDDINGS").ok_or_else(|| {
                anyhow::anyhow!(
                    "Set SONJOO_EMBEDDINGS to a local index built with scripts/index_embeddings.py."
                )
            })?;
            let model =
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            model.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA cache_size=-1024; BEGIN;")?;
            return semantic::analyze(&source, selection, filters, &model);
        }
        if filters.view == "phrases" {
            return content::phrases(&source, selection, filters);
        }
        let db = crate::resource::scratch()?;
        db.execute_batch("CREATE TABLE members(url TEXT PRIMARY KEY) WITHOUT ROWID;")?;
        let mut population = 0usize;
        let mut members = 0usize;
        {
            let mut add = db.prepare("INSERT OR IGNORE INTO members VALUES(?1)")?;
            source.visit("rows", |row| {
                population += 1;
                if selection.matches(row) {
                    members += add.execute([text(row, "url")])?;
                }
                Ok(())
            })?;
        }
        let mut coverage = json!({"population":population,"members":members});
        let columns: &[&str];
        let sql;
        if filters.view == "redirects" {
            db.execute_batch("CREATE TABLE pairs(src TEXT,dst TEXT,state TEXT,info TEXT,PRIMARY KEY(src,dst)) WITHOUT ROWID")?;
            let mut add=db.prepare("INSERT OR IGNORE INTO pairs SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM members WHERE url=?1)")?;
            source.visit("links", |link| {
                let info = &link["destination"];
                let state = if info.is_object() {
                    "redirect"
                } else {
                    info.as_str().unwrap_or("unresolved")
                };
                add.execute(params![
                    text(link, "sourceUrl"),
                    link["linkedUrl"]
                        .as_str()
                        .unwrap_or(text(link, "targetUrl")),
                    state,
                    info.to_string()
                ])?;
                Ok(())
            })?;
            coverage["redirects"]=db.query_row("SELECT count(DISTINCT src) FILTER(WHERE state='redirect'),count(DISTINCT dst) FILTER(WHERE state='redirect'),count(*) FILTER(WHERE state IN('redirect','direct')),count(*) FILTER(WHERE state='excluded'),count(*) FILTER(WHERE state='unresolved') FROM pairs",[],|row|Ok(json!({
                "referrers":row.get::<_,usize>(0)?,"targets":row.get::<_,usize>(1)?,"checked":row.get::<_,usize>(2)?,"excluded":row.get::<_,usize>(3)?,"unresolved":row.get::<_,usize>(4)?
            })))?;
            columns = &[
                "Referring page",
                "Linked URL",
                "First HTTP",
                "Final URL",
                "Final HTTP",
                "Known hops",
            ];
            sql = "SELECT json_array(src,dst,json_extract(info,'$.initial'),json_extract(info,'$.final'),json_extract(info,'$.finalStatus'),CAST(json_extract(info,'$.hops') AS TEXT)||'') FROM pairs WHERE state='redirect' ORDER BY src,dst";
        } else if filters.view == "findings" {
            db.execute_batch("CREATE TABLE issues(url TEXT,rule TEXT,status TEXT,role TEXT)")?;
            let mut insert=db.prepare("INSERT INTO issues SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM members WHERE url=?1)")?;
            let exact = scan(&mut |row| {
                let status = crate::reports::status(row);
                if matches!(status, "fail" | "warn")
                    && row.get("samplePages").is_none()
                    && let Some(url) = row["details"]["pageUrl"].as_str()
                {
                    insert.execute(params![
                        url,
                        text(row, "ruleId"),
                        status,
                        match text(row, "scoringRole") {
                            "" if row["advisory"] == true => "advisory",
                            "" | "measured" => "scored",
                            role => role,
                        }
                    ])?;
                }
                Ok(())
            })?;
            if !exact {
                db.execute("DELETE FROM issues", [])?;
            }
            coverage["exact"] = json!(exact);
            columns = &["Rule", "Status", "Role", "Affected URLs"];
            sql="SELECT json_array(rule,status,role,count(DISTINCT url))
                 FROM issues GROUP BY rule,status,role ORDER BY count(DISTINCT url) DESC,rule,status,role";
        } else {
            db.execute_batch("CREATE TABLE links(anchor TEXT,quality TEXT,source TEXT,target TEXT,kind TEXT,rel TEXT,scope TEXT,origin TEXT,region TEXT)")?;
            let mut member = db.prepare("SELECT 1 FROM members WHERE url=?1")?;
            let mut insert = db.prepare("INSERT INTO links VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)")?;
            let mut recorded = 0usize;
            let mut matched = 0usize;
            source.visit("links", |link| {
                let from = text(link, "sourceUrl");
                if !member.exists([from])? {
                    return Ok(());
                }
                recorded += 1;
                let anchor = text(link, "anchor");
                let target = text(link, "targetUrl");
                let kind = text(link, "linkType");
                let quality = if anchor.trim().is_empty() {
                    "empty"
                } else {
                    link["quality"].as_str().unwrap_or("unassessed")
                };
                let scope = if link["external"] == true {
                    "external"
                } else {
                    "internal"
                };
                let region = link["region"].as_str().unwrap_or("Unknown");
                if filters.region.is_some_and(|r| r != region)
                    || filters.link_scope.is_some_and(|s| s != scope)
                    || filters.quality.is_some_and(|q| q != quality)
                    || filters.link_type.is_some_and(|k| k != kind)
                    || (!filters.search.is_empty()
                        && ![anchor, from, target]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&filters.search)))
                {
                    return Ok(());
                }
                matched += insert.execute(params![
                    anchor,
                    quality,
                    from,
                    target,
                    kind,
                    text(link, "rel"),
                    scope,
                    link["source"].as_str().unwrap_or("html"),
                    region
                ])?;
                Ok(())
            })?;
            coverage["recorded"] = json!(recorded);
            coverage["matched"] = json!(matched);
            coverage["externalRecorded"] =
                json!(source.header["coverage"]["anchorScope"] == "http-links");
            if filters.view == "anchors" {
                columns = &[
                    "Anchor",
                    "Assessment",
                    "Links",
                    "Source URLs",
                    "Destinations",
                    "Nofollow",
                ];
                sql="SELECT json_array(anchor,quality,count(*),count(DISTINCT source),count(DISTINCT target),sum(kind='nofollow'))
                    FROM links GROUP BY anchor,quality ORDER BY count(*) DESC,anchor,quality";
            } else {
                let mut groups = db.prepare("SELECT scope, region, count(*), count(DISTINCT target),
                    sum(origin='html'),sum(origin='javascript') FROM links GROUP BY scope,region ORDER BY scope DESC,region")?;
                let mut rows = groups.query([])?;
                let mut regions = Vec::new();
                while let Some(row) = rows.next()? {
                    regions.push(json!([
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, usize>(2)?,
                        row.get::<_, usize>(3)?,
                        row.get::<_, usize>(4)?,
                        row.get::<_, usize>(5)?
                    ]));
                }
                coverage["regions"] = json!(regions);
                columns = &[
                    "Anchor",
                    "Assessment",
                    "Source URL",
                    "Destination URL",
                    "Type",
                    "Rel",
                    "Scope",
                    "Discovery",
                    "Page region",
                ];
                sql = "SELECT json_array(anchor,quality,source,target,kind,rel,scope,origin,region) FROM links ORDER BY rowid";
            }
        }
        Ok(Self {
            db,
            budget: source.budget(),
            columns,
            sql,
            coverage,
        })
    }

    #[cfg(test)]
    pub fn page(&self, offset: usize, limit: usize) -> Result<Value> {
        self.page_until(offset, limit, &|| false)
    }

    pub fn page_until(
        &self,
        offset: usize,
        limit: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Value> {
        ensure!(!cancelled(), "Analysis cancelled.");
        let mut query = self.db.prepare(&format!(
            "SELECT *,count(*) OVER () FROM ({}) LIMIT ?1 OFFSET ?2",
            self.sql
        ))?;
        let mut cursor = query.query([limit, offset])?;
        let mut total = 0usize;
        let mut rows = Vec::<Value>::new();
        let mut retained = crate::resource::OwnedDocument::new(self.budget.clone());
        while let Some(row) = cursor.next()? {
            ensure!(!cancelled(), "Analysis cancelled.");
            let raw = row.get_ref(0)?.as_str()?;
            retained.write_all(raw.as_bytes())?;
            rows.push(serde_json::from_str(raw)?);
            total = row.get(1)?;
        }
        if rows.is_empty() && offset > 0 {
            total =
                self.db
                    .query_row(&format!("SELECT count(*) FROM ({})", self.sql), [], |r| {
                        r.get(0)
                    })?;
        }
        Ok(json!({"columns":self.columns,"rows":rows,"total":total,"coverage":self.coverage}))
    }

    #[cfg(test)]
    pub fn csv(&self, out: impl Write) -> Result<()> {
        self.csv_until(out, &|| false)
    }

    pub fn csv_until(&self, out: impl Write, cancelled: &dyn Fn() -> bool) -> Result<()> {
        ensure!(!cancelled(), "Export cancelled.");
        let mut writer = csv::Writer::from_writer(out);
        writer.write_record(self.columns)?;
        let mut query = self.db.prepare(self.sql)?;
        let mut cursor = query.query([])?;
        while let Some(row) = cursor.next()? {
            ensure!(!cancelled(), "Export cancelled.");
            let values: Vec<Value> = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
            writer.write_record(values.iter().map(|value| match value.as_str() {
                Some(s) => safe_cell(s.into()).into_owned(),
                None => value.to_string(),
            }))?;
        }
        writer.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reach_counts_distinct_sources_and_exports_one_group() -> Result<()> {
        let data = json!({"rows":[{"url":"https://s.test/a","indexability":"indexable"},
            {"url":"https://s.test/b","indexability":"noindex"},
            {"url":"https://s.test/c","indexability":"not-fetched"}]});
        let source = Source::borrowed(&data).unwrap();
        let select = |filter, group| {
            let query = InventoryQuery::parse(|k| if k == "indexability" { filter } else { None })?;
            Insights::reach(&source, &query, group, &|| false, |visit| {
                for url in ["a", "b", "a", "c", "d", "e"] {
                    visit(&format!("https://s.test/{url}"), url != "d")?;
                }
                Ok(true)
            })
        };
        let report = select(None, "non-indexable")?;
        let page = report.page(0, 10)?;
        assert_eq!(
            page["coverage"],
            json!({"measured":5,"all":4,"indexable":1,"non-indexable":1,"unknown":2})
        );
        assert_eq!(
            page["rows"],
            json!([["https://s.test/b", "non-indexable", 1]])
        );
        let mut csv = Vec::new();
        report.csv(&mut csv)?;
        assert_eq!(
            String::from_utf8(csv)?.lines().last(),
            Some("https://s.test/b,non-indexable,1")
        );
        assert_eq!(
            select(Some("noindex"), "all")?.page(0, 1)?["coverage"]["measured"],
            1
        );
        assert!(
            Insights::reach(
                &source,
                &InventoryQuery::parse(|_| None)?,
                "all",
                &|| false,
                |_| Ok(false)
            )
            .is_err()
        );
        Ok(())
    }

    fn fixture() -> Value {
        json!({"rows":[{"url":"https://s.test/a","status":200,"customExtraction":[{"name":"Color","values":["Red","Blue"]}]},
            {"url":"https://s.test/b","status":404}],
            "links":[
                {"sourceUrl":"https://s.test/a","targetUrl":"https://s.test/b","anchor":"Click here","quality":"generic","linkType":"nofollow"},
                {"sourceUrl":"https://s.test/a","targetUrl":"https://other.test/","anchor":"Click here","quality":"generic","external":true,"linkType":"follow"},
                {"sourceUrl":"https://s.test/a","targetUrl":"https://other.test/","anchor":"","linkType":"follow"},
                {"sourceUrl":"https://s.test/a","targetUrl":"https://other.test/","anchor":"=1+1","linkType":"follow"},
                {"sourceUrl":"https://s.test/b","targetUrl":"https://s.test/a","anchor":"Back","linkType":"follow"}]})
    }
    #[test]
    fn segments_overlap_and_filter_occurrences_before_grouping_or_export() -> Result<()> {
        let data = fixture();
        let query = InventoryQuery::parse(|key| match key {
            "extractionName" => Some("Color"),
            "extractionValue" => Some("Blue"),
            "urlRegex" => Some(r"/[ab]$"),
            _ => None,
        })?;
        let path = InventoryQuery::parse(|key| (key == "path").then_some("/a"))?;
        assert_eq!(query.select(&data), path.select(&data));
        assert_eq!(query.select(&data).len(), 1);
        assert!(InventoryQuery::parse(|key| (key == "urlRegex").then_some("(")).is_err());
        assert!(InventoryQuery::parse(|key| (key == "extractionName").then_some("Color")).is_err());
        let build = |view, quality| {
            Insights::build(
                Source::borrowed(&data).unwrap(),
                &query,
                &Filters::parse(view, |key| if key == "quality" { quality } else { None })?,
                |_| unreachable!(),
            )
        };
        let totals = build("anchors", None)?;
        let first = totals.page(0, 1)?;
        assert_eq!(first["total"], 3);
        assert_eq!(
            first["rows"],
            json!([["Click here", "generic", 2, 1, 2, 1]])
        );
        assert_eq!(first["coverage"]["members"], 1);
        assert_eq!(first["coverage"]["population"], 2);
        assert_eq!(first["coverage"]["recorded"], 4);
        assert_eq!(totals.page(3, 1)?["total"], 3);
        assert_eq!(build("links", Some("empty"))?.page(0, 25)?["total"], 1);
        let unknown = build("links", None)?.page(0, 25)?;
        assert!(
            unknown["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row[8] == "Unknown")
        );
        let mut csv = Vec::new();
        build("links", None)?.csv(&mut csv)?;
        let csv = String::from_utf8(csv)?;
        assert!(csv.contains("'=1+1") && !csv.contains("Back"));
        Ok(())
    }

    #[test]
    fn findings_count_distinct_members_and_never_treat_samples_as_exact() -> Result<()> {
        let data = fixture();
        let query = InventoryQuery::parse(|key| (key == "status").then_some("200"))?;
        for exact in [true, false] {
            let report=Insights::build(Source::borrowed(&data).unwrap(),&query,&Filters::parse("findings",|_|None)?,|visit|{
                for page in ["a","a","b"]{
                    visit(&json!({"ruleId":"title","weight":1,"status":"fail","details":{"pageUrl":format!("https://s.test/{page}")}}))?;
                }
                for (role,weight) in [("diagnostic",0),("measured",2)] {
                    visit(&json!({"ruleId":"description","scoringRole":role,"weight":weight,"status":"warn","details":{"pageUrl":"https://s.test/a"}}))?;
                }
                visit(&json!({"ruleId":"sample","weight":1,"status":"warn","samplePages":[],"details":{"pageUrl":"https://s.test/a"}}))?;
                Ok(exact)
            })?.page(0,25)?;
            assert_eq!(report["coverage"]["exact"], exact);
            assert_eq!(report["total"], 3 * usize::from(exact));
            if exact {
                assert_eq!(
                    report["rows"],
                    json!([
                        ["description", "warn", "diagnostic", 1],
                        ["description", "warn", "scored", 1],
                        ["title", "fail", "scored", 1]
                    ])
                );
            }
        }
        Ok(())
    }
}

#[test]
fn redirect_pairs_include_late_targets_and_multiple_referrers() -> Result<()> {
    let mut links: Vec<_> = (0..20)
        .map(|i| json!({"sourceUrl":"a","targetUrl":i.to_string(),"destination":"direct"}))
        .collect();
    for src in ["a", "b", "a"] {
        links.push(json!({"sourceUrl":src,"targetUrl":"old","destination":{"initial":301,"final":"new","finalStatus":200,"hops":[{"status":301},{"status":200}]}}));
    }
    links.push(json!({"sourceUrl":"a","targetUrl":"external","destination":"excluded"}));
    links.push(json!({"sourceUrl":"a","targetUrl":"unknown"}));
    let data = json!({"rows":[{"url":"a"},{"url":"b"}],"links":links});
    let source = Source::borrowed(&data).unwrap();
    let result = Insights::build(
        source,
        &InventoryQuery::parse(|_| None)?,
        &Filters::parse("redirects", |_| None)?,
        |_| Ok(false),
    )?;
    let page = result.page(0, 10)?;
    assert_eq!(
        page["coverage"]["redirects"],
        json!({"referrers":2,"targets":1,"checked":22,"excluded":1,"unresolved":1})
    );
    assert_eq!(page["total"], 2);
    assert_eq!(page["rows"][0][2], 301);
    let mut csv = Vec::new();
    result.csv(&mut csv)?;
    assert!(String::from_utf8(csv)?.contains("a,old,301,new,200"));
    Ok(())
}
