//! Crawl inventory shared by saved reports, the dashboard and CSV exports.
use crate::{
    context::{Context, ContextAccess},
    engine::AuditOptions,
};
use anyhow::{Result, bail};
use serde_json::{Map, Value, json};
use std::borrow::Cow;
#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::{BTreeSet, HashMap};
use unicode_segmentation::UnicodeSegmentation;

pub(crate) mod architecture;
mod detail;
mod duplicates;
pub(crate) mod evidence;
pub(crate) mod history;
pub(crate) mod insights;
mod render;
pub(crate) mod staged;
mod topics;

/// Keep the saved SQLite snapshot open across both sections. Staged and
/// historical data expose the same ordered visitor without an owned graph.
pub(crate) struct Source<'a> {
    pub(crate) header: Value,
    pub(crate) run: Value,
    pub(crate) rows: SourceRows<'a>,
}

pub(crate) enum SourceRows<'a> {
    Indexed {
        db: rusqlite::Connection,
        id: String,
        counts: (usize, usize),
    },
    Archived(rusqlite::Connection),
    Staged(&'a staged::Staged, &'a crate::resource::MemoryBudget),
    Borrowed(&'a Value),
}

impl<'a> Source<'a> {
    pub(crate) fn borrowed(index: &'a Value) -> Option<Self> {
        index["rows"].is_array().then(|| Self {
            header:json!({"scope":index["scope"],"coverage":index["coverage"],"invalidRows":index["invalidRows"]}),
            run:Value::Null, rows:SourceRows::Borrowed(index),
        })
    }
    pub(crate) fn archived(
        input: impl std::io::Read,
        links: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Source<'static>>> {
        struct Checked<'a, R>(R, &'a dyn Fn() -> bool);
        impl<R: std::io::Read> std::io::Read for Checked<'_, R> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if (self.1)() {
                    return Err(std::io::Error::other("Inventory read cancelled."));
                }
                self.0.read(buf)
            }
        }
        history::archived(Checked(input, cancelled), links)
    }
    pub(crate) fn budget(&self) -> crate::resource::MemoryBudget {
        match &self.rows {
            SourceRows::Staged(_, budget) => (*budget).clone(),
            _ => crate::resource::MemoryBudget::reader(),
        }
    }
    /// Both volatile and saved indexes expose the same indexed views.
    /// Historical arrays preserve occurrence order through the ordered visitor.
    pub(crate) fn related(
        &self,
        field: &str,
        url: &str,
        mut visit: impl FnMut(&Value) -> Result<()>,
    ) -> Result<()> {
        let sql = match field {
            "url" => "SELECT data FROM native_crawl_rows WHERE audit_id=?1 AND url=?2",
            "sourceUrl" => {
                "SELECT data FROM native_crawl_edges WHERE audit_id=?1 AND source=?2 ORDER BY ordinal"
            }
            "targetUrl" => {
                "SELECT data FROM native_crawl_edges WHERE audit_id=?1 AND target=?2 ORDER BY ordinal"
            }
            _ => bail!("Invalid inventory identity"),
        };
        let guard;
        let (db, id) = match &self.rows {
            SourceRows::Indexed { db, id, .. } => (db, id.as_str()),
            SourceRows::Staged(index, _) => {
                guard = index.lock()?;
                (&*guard, "")
            }
            _ => {
                return self.visit(if field == "url" { "rows" } else { "links" }, |row| {
                    if row[field] == url {
                        visit(row)?;
                    }
                    Ok(())
                });
            }
        };
        let mut lease = self.budget().acquire("inventory relationship", 0)?;
        let mut query = db.prepare(sql)?;
        let mut cursor = query.query([id, url])?;
        while let Some(row) = cursor.next()? {
            let raw = row.get_ref(0)?.as_str()?;
            lease.cover_json(raw.as_bytes())?;
            let value: Value = serde_json::from_str(raw)?;
            anyhow::ensure!(value[field] == url, "Inconsistent crawl index identity");
            visit(&value)?;
        }
        Ok(())
    }
    pub(crate) fn visit(
        &self,
        name: &str,
        mut visit: impl FnMut(&Value) -> Result<()>,
    ) -> Result<()> {
        let pages = match name {
            "rows" => true,
            "links" => false,
            _ => bail!("Unknown inventory section"),
        };
        let budget = self.budget();
        let mut lease = budget.acquire("inventory reader", 0)?;
        let mut decode = |raw: &str| {
            lease.cover_json(raw.as_bytes())?;
            visit(&serde_json::from_str(raw)?)
        };
        let (db, sql, id, expected) = match &self.rows {
            SourceRows::Borrowed(index) => return rows(&index[name]).iter().try_for_each(visit),
            SourceRows::Staged(index, _) => return index.visit(name, |_, raw| decode(raw)),
            SourceRows::Archived(db) => (
                db,
                if pages {
                    "SELECT data FROM pages ORDER BY rowid"
                } else {
                    "SELECT data FROM links ORDER BY rowid"
                },
                None,
                None,
            ),
            SourceRows::Indexed { db, id, counts } => (
                db,
                if pages {
                    "SELECT data FROM native_crawl_rows WHERE audit_id=?1 ORDER BY url"
                } else {
                    "SELECT data FROM native_crawl_edges WHERE audit_id=?1 ORDER BY ordinal"
                },
                Some(id),
                Some(if pages { counts.0 } else { counts.1 }),
            ),
        };
        let mut stmt = db.prepare(sql)?;
        let mut cursor = stmt.query(rusqlite::params_from_iter(id))?;
        let mut count = 0usize;
        while let Some(row) = cursor.next()? {
            decode(row.get_ref(0)?.as_str()?)?;
            count += 1;
        }
        anyhow::ensure!(
            expected.is_none_or(|n| n == count),
            "Incomplete saved crawl index section {name}"
        );
        Ok(())
    }
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

struct UrlRows {
    header: Option<csv::StringRecord>,
    column: usize,
    records: Vec<(usize, csv::StringRecord)>,
}

fn url_rows(input: &str, csv: bool) -> Result<UrlRows> {
    let mut rows = UrlRows {
        header: None,
        column: 0,
        records: Vec::new(),
    };
    let mut push = |line, record| -> Result<()> {
        anyhow::ensure!(rows.records.len() < 1000, "Enter at most 1,000 URL rows.");
        rows.records.push((line, record));
        Ok(())
    };
    if csv {
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(input.as_bytes());
        for (index, record) in reader.records().enumerate() {
            let record = record?;
            if index == 0
                && let Some(column) = record
                    .iter()
                    .position(|name| name.trim().eq_ignore_ascii_case("url"))
            {
                rows.column = column;
                rows.header = Some(record);
                continue;
            }
            push(index + 1, record)?;
        }
    } else {
        for (index, line) in input
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
        {
            push(index + 1, csv::StringRecord::from(vec![line]))?;
        }
    }
    Ok(rows)
}

fn input_url(raw: &str) -> Result<String> {
    let mut url = crate::context::validate_url(raw)?;
    url.set_fragment(None);
    Ok(url.into())
}

pub(crate) fn parse_seeds(input: &str, csv: bool) -> Result<(Vec<String>, Vec<Value>)> {
    let entries = url_rows(input, csv)?;
    let mut seen = BTreeSet::new();
    let mut valid = Vec::new();
    let mut invalid = Vec::new();
    for (line, record) in entries.records {
        let raw = record.get(entries.column).unwrap_or("");
        let raw = raw.trim().trim_start_matches('\u{feff}');
        match input_url(raw) {
            Ok(url) => {
                if seen.insert(url.clone()) {
                    valid.push(url);
                }
            }
            Err(error) => invalid.push(json!({"row":line,"value":crate::storage::scrub_url(raw),"reason":error.to_string()})),
        }
    }
    Ok((valid, invalid))
}

use crate::crawl_inventory::{DEPTH, FIRST, Inventory, MEASUREMENT, OBSERVATION, SOURCES};
#[cfg(test)]
pub(crate) fn capture(
    opts: &AuditOptions,
    pages: &[Context],
    excluded_pages: &[Context],
    records: &[Value],
    snapshot: &Value,
    coverage: &Value,
) -> Value {
    let normalize = |url: &str| {
        pages
            .first()
            .map_or_else(|| url.to_owned(), |page| page.normalize_site_url(url))
    };
    let index = Inventory::import(records, snapshot).unwrap();
    index.register_pages(pages, true).unwrap();
    index.register_pages(excluded_pages, false).unwrap();
    serde_json::to_value(
        capture_from_source(
            opts,
            pages,
            excluded_pages,
            &index,
            coverage,
            normalize,
            None,
        )
        .unwrap(),
    )
    .unwrap()
}

fn destination(
    records: &Inventory,
    target: &str,
    external: bool,
    external_enabled: bool,
) -> Result<Value> {
    if external && !external_enabled
        || !external
            && matches!(
                records.get(MEASUREMENT, target)?.as_str(),
                Some("filtered" | "redirect-policy-blocked")
            )
    {
        return Ok(json!("excluded"));
    }
    let mut response = records.get(
        if external {
            "externalProbe"
        } else {
            "httpResponse"
        },
        target,
    )?;
    if !external && response.is_null() {
        response = records
            .record(target)?
            .filter(|r| r["redirectChain"].is_array())
            .unwrap_or(records.get("probe", target)?);
    }
    if response["cached"] == true {
        return Ok(json!("unresolved"));
    }
    let hops = rows(&response["redirectChain"]);
    let status = |hop: &Value| {
        hop["statusCode"]
            .as_u64()
            .or_else(|| hop["status"].as_u64())
            .filter(|s| *s > 0)
    };
    let Some(first) = status(hops.first().unwrap_or(&response)) else {
        return Ok(json!("unresolved"));
    };
    if !matches!(first, 301 | 302 | 303 | 307 | 308) {
        return Ok(json!("direct"));
    }
    let last = hops
        .last()
        .filter(|h| status(h).is_some_and(|s| !(300..400).contains(&s)));
    Ok(
        json!({"initial":first,"hops":hops.iter().map(|h|json!({"url":h["url"],"status":status(h)})).collect::<Vec<_>>(),
        "final":last.and_then(|h|h["url"].as_str()),"finalStatus":last.and_then(status)}),
    )
}

pub(crate) fn capture_from_source(
    opts: &AuditOptions,
    pages: &(impl ContextAccess + ?Sized),
    excluded_pages: &(impl ContextAccess + ?Sized),
    records: &Inventory,
    coverage: &Value,
    normalize: impl Fn(&str) -> String,
    mut extractions: Option<(&mut crate::custom::CustomRunner, Value)>,
) -> Result<staged::Staged> {
    use staged::{get, set};
    let db = staged::open()?;
    let mut last_inventory = crate::sitemap::LastInventory::default();
    let discover_sitemaps = coverage["discovery"]["sitemap"]["enabled"] == true;
    let discover_javascript = coverage["discovery"]["javascript"]["enabled"] == true;
    let (graph, complete_links) =
        if !opts.sitemap_only && opts.seed_urls.is_empty() && !pages.is_empty() {
            pages.with_context(0, |page| {
                let complete = coverage["failed"] == 0
                    && coverage["notFetched"] == 0
                    && coverage["rateLimited"] == 0
                    && page
                        .peer_at(0)
                        .is_some_and(|p| p["linkedGraphIncomplete"] == false);
                (crate::rules::group3::InboundGraph::shared(page), complete)
            })?
        } else {
            (None, false)
        };
    let external_enabled = records.get("externalEnabled", "")? == true;
    for index in 0..pages.len() {
        let source = pages.url(index)?;
        pages.with_context(index, |page| -> Result<()> {
            let source_key = normalize(&source);
            let final_key = normalize(page.document_url().as_str());
            if !discover_sitemaps {
                last_inventory.visit_changes(page, |url| staged::candidate(&db, &normalize(url), "sitemap"))?;
            }
            let english = crate::context::english_document(&page.document);
            let add_link = |raw: String, anchor: &str, nofollow: bool, rendered: bool, external: bool, rel: &str, region: &str| -> Result<()> {
                let exact=crate::external::target(&raw).unwrap_or(raw);
                let target=if external {exact.clone()}else{normalize(&exact)};
                if !external && target != source_key && target != final_key {
                    db.prepare_cached("INSERT OR IGNORE INTO parents VALUES(?1,?2)")?.execute([&target,&final_key])?;
                }
                let quality = if anchor.trim().is_empty() {
                    "empty"
                } else if crate::rules::group3::anchor_generic(anchor, english) {
                    "generic"
                } else if english {
                    "other"
                } else {
                    "unassessed"
                };
                let mut edge = json!({"sourceUrl":source,"targetUrl":target,"anchor":anchor,"linkType":if nofollow{"nofollow"}else{"follow"},
                    "region":region,"quality":quality,"external":external});
                edge["destination"]=destination(records,&exact,external,external_enabled)?;
                if exact!=target {edge["linkedUrl"]=json!(exact);}
                if !rel.is_empty() {
                    edge["rel"] = json!(rel.chars().take(128).collect::<String>());
                }
                if rendered {
                    edge["source"] = json!("javascript");
                }
                db.prepare_cached("INSERT INTO edges VALUES(?1,?2,?3)")?.execute(rusqlite::params![source,target,serde_json::to_string(&edge)?])?;
                Ok(())
            };
            let document = page.document_url();
            // Match equal HTML occurrences one for one, including repeated destinations.
            let rendered = page.rendered_html.is_some() && !page.private_response();
            if rendered { db.execute("DELETE FROM placements", [])?; }
            let observe = |target: url::Url, element: scraper::ElementRef<'_>, javascript: bool| -> Result<()> {
                if crate::context::validate_url(target.as_str()).is_err() { return Ok(()); }
                let external = target.host_str() != document.host_str();
                let rel = element.attr("rel").unwrap_or_default();
                let label = crate::context::anchor_text(element);
                let anchor = label.chars().take(200).collect::<String>();
                let nofollow = crate::context::has_link_rel(element, "nofollow");
                let region = link_region(element);
                if rendered {
                    let tokens = rel.split_ascii_whitespace().map(str::to_ascii_lowercase).collect::<BTreeSet<_>>();
                    let signature = serde_json::to_string(&(target.as_str(), &anchor, tokens, region))?;
                    if !javascript {
                        db.prepare_cached("INSERT INTO placements VALUES(?1,1) ON CONFLICT(signature) DO UPDATE SET n=n+1")?.execute([signature])?;
                    } else if db.prepare_cached("UPDATE placements SET n=n-1 WHERE signature=?1 AND n>0")?.execute([signature])? != 0 {
                        return Ok(());
                    }
                }
                add_link(target.into(), &anchor, nofollow, javascript, external, rel, region)
            };
            for (target, element) in crate::context::discovery_links(&page.document, page.original_document_base()) {
                observe(target, element, false)?;
            }
            let captured = rendered && page.visit_rendered_links(|url, element| observe(url, element, true))?;
            if discover_javascript && !captured {
                for link in page.crawl_rendered_links.iter().flatten() {
                    add_link(link.href.clone(), &link.text, link.is_no_follow, true, false, "", "Unknown")?;
                }
            }
            if let Some(peers)=&page.peers{peers.check()?;}
            if let Some(bodies)=&page.crawl_bodies{bodies.check()?;}
            Ok(())
        })??;
    }
    for url in &opts.seed_urls {
        staged::candidate(&db, &normalize(url), "import")?;
    }
    let entry = normalize(&opts.url);
    let mut robots_by_body = HashMap::new();
    let mut mismatches = detail::Mismatches::default();
    let mut cohort_id = 0usize;
    let mut comparable = 0usize;
    records.visit_records(|record| {
        let record=&record;
        let url = text(record, "url");
        if url.is_empty() { return Ok(()); }
        let stored=records.get(OBSERVATION,url)?;
        let stored=(!stored.is_null()).then_some(&stored);
        let discovery=records.get(SOURCES,url)?;
        let mut capture_record = |captured: Option<(&Context, bool)>| -> Result<()> {
            let page = captured.map(|(page, _)| page);
            let final_url = page.map(Context::document_url);
            let canonical = page
                .and_then(crate::rules::group1::observed_canonical)
                .filter(|url| crate::context::validate_url(url.as_str()).is_ok())
                .map(String::from);
            let final_status = record["statusCode"].as_u64().filter(|code| *code > 0);
            let status = page
                .and_then(|p| p.redirect_chain.first())
                .and_then(|hop| {
                    hop["status"]
                        .as_u64()
                        .or_else(|| hop["statusCode"].as_u64())
                })
                .or(final_status);
            let robots_directives = page.map(crate::engine::google_directives);
            let rendered_block=records.get("renderedBlock",url)?==true;
            let noindex = rendered_block || robots_directives.as_deref().is_some_and(|directives| {
                directives
                    .iter()
                    .any(|directive| matches!(directive.as_str(), "noindex" | "none"))
            });
            let disallowed = record["blocked"] == true
                || page.is_some_and(|page| {
                    page.robots_txt.as_deref().is_some_and(|body| {
                        if !robots_by_body.contains_key(body) {
                            robots_by_body.clear();
                            robots_by_body.insert(
                                body.to_owned(),
                                crate::crawler::RobotsMatcher::new(body, "Googlebot"),
                            );
                        }
                        !robots_by_body[body].is_allowed(page.url.as_str())
                    })
                });
            let reason = if disallowed {
                "robots-blocked"
            } else if final_status.is_none() {
                "not-fetched"
            } else if status != final_status
                || final_url
                    .as_ref()
                    .is_some_and(|dest| normalize(dest.as_str()) != normalize(url))
            {
                "redirect"
            } else {
                page_indexability(
                    final_status,
                    page,
                    noindex,
                    canonical.as_deref(),
                    url,
                    &normalize,
                )
            };
            let mut preferred = None;
            let observations =
                captured
                    .filter(|_| final_status.is_some())
                    .map(|(page, has_links)| {
                        let mut fields=page_observations(
                            &db,
                            page,
                            stored,
                            canonical.as_deref(),
                            robots_directives.as_deref().unwrap_or_default(),
                            discover_javascript,
                            has_links,
                        )?;
                        let html = fields.contains_key("title");
                        if html || crate::rules::group1::header_canonicals(page).next().is_some() {
                            let (evidence,target) = canonical_declarations(page,html);
                            preferred = target;
                            fields.insert("canonicalEvidence".into(),evidence);
                        }
                        if coverage["textAnalysis"]==true && has_links && fields.contains_key("title") && !page.private_response(){
                            fields.insert("analysisText".into(), analysis_text(page));
                        }
                        Ok::<_,anyhow::Error>(fields)
                    }).transpose()?;
            if let Some(final_url) = final_url.as_ref().map(|url|normalize(url.as_str())).filter(|dest|dest!=url)
                && records.get(MEASUREMENT,&final_url)?=="measured" {
                let indexability = page_indexability(
                    final_status,
                    page,
                    noindex,
                    canonical.as_deref(),
                    &final_url,
                    &normalize,
                );
                let mut alias = json!({
                    "url":final_url,"status":final_status,"finalStatus":final_status,
                    "finalUrl":final_url,"canonical":canonical,"indexability":indexability,
                    "depth":records.get(DEPTH,&final_url)?
                });
                if let Some(observations) = &observations {
                    // This final document was observed through the redirect.
                    let alias = alias.as_object_mut().expect("inventory rows are objects");
                    alias.extend(
                        observations
                            .iter()
                            .filter(|(key, _)| {
                                !matches!(
                                    key.as_str(),
                                    "analysisText" | "responseTimeMs"
                                        | "redirectCount"
                                        | "lcpMs"
                                        | "cls"
                                        | "inpMs"
                                        | "syntheticInpMs"
                                        | "internalOutlinkCount"
                                        | "externalOutlinkCount"
                                )
                            })
                            .map(|(key, value)| (key.clone(), value.clone())),
                    );
                }
                set(&db,"alias",&final_url,&json!([alias,url]))?;
                }
            let html = observations
                .as_ref()
                .is_some_and(|fields| fields.contains_key("title"));
            if let Some(evidence) =
                detail::capture(page, record, stored, html)
            {
                mismatches.observe(url,&evidence);
                staged::detail(&db,url,&evidence)?;
            }
            let mut sources: BTreeSet<_> = rows(&record["discoverySources"])
                .iter()
                .filter_map(Value::as_str)
                .collect();
            sources.extend(
                rows(&discovery)
                    .iter()
                    .filter_map(Value::as_str),
            );
            let candidates=get(&db,"candidate",&normalize(url))?.unwrap_or_default();
            sources.extend(rows(&candidates).iter().filter_map(Value::as_str));
            if sources.is_empty() && normalize(url) == entry {
                sources.insert("entry");
            }
            let mut row = json!({
                "url":url, "status":status, "finalStatus":final_status,
                "finalUrl":final_url.as_ref().map(|u|u.as_str()).or_else(|| record["finalUrl"].as_str()),
                "canonical":canonical, "indexability":reason, "sources":sources, "depth":record["depth"],
                "error":record["error"]
            });
            if html && reason=="indexable" && status==Some(200) && page.is_some_and(|p| p.redirect_chain.len()<=1)
                && !opts.staging {
                let mut evidence=json!({});
                if let Some(page)=page {
                    if let Some(time)=page.header("last-modified").and_then(|v|jiff::fmt::rfc2822::parse(v).ok())
                        .map(|date|date.timestamp()).filter(|date| *date<=jiff::Timestamp::now()){
                        evidence["lastmod"]=json!(time.to_string());
                    }
                    if !page.images.is_empty(){
                        let images=records.get("images",url)?;
                        evidence["imagesIncomplete"]=json!(images.as_array().is_none_or(|v|v.len()!=page.images.len()));
                        evidence["images"]=images;
                    }
                }
                row["sitemapEvidence"]=evidence;
            }
            if let Some(observations) = observations {
                row.as_object_mut()
                    .expect("inventory rows are objects")
                    .extend(observations);
            } else if let Some(chain) = record["redirectChain"].as_array() {
                row["redirectCount"] = json!(chain.len().saturating_sub(1));
            }
            if reason != "redirect" && reason != "robots-blocked" && row["socialMeta"].is_object() {
                if let Some(key) = records.get("comparison",url)?.as_str() {
                    let mut summary = get(&db,"duplicates",key)?.unwrap_or_default();
                    comparable += 1;
                    duplicates::observe(&mut summary, &row["canonicalEvidence"], preferred.as_deref());
                    if summary["members"] == 2 {
                        cohort_id += 1;
                        summary["group"] = json!(format!("Group {cohort_id}"));
                    }
                    set(&db,"duplicates",key,&summary)?;
                    row["_comparisonKey"] = json!(key);
                }
                if let Some(peer) = records.get("similar",url)?.as_str() {
                    row["comparison"] = json!({"state":"Near candidate","similar":peer});
                }
            }
            set(&db,"base",url,&row)?;
            Ok(())
        };
        match records.captured(url)? {
            Some((index, true)) => {
                pages.with_context(index, |page| capture_record(Some((page, true))))?
            }
            Some((index, false)) => {
                excluded_pages.with_context(index, |page| capture_record(Some((page, false))))?
            }
            None => capture_record(None),
        }
    })?;
    staged::for_items(&db, "candidate", |url, sources| {
        if get(&db, "base", url)?.is_none() {
            set(
                &db,
                "base",
                url,
                &json!({"url":url,"indexability":"not-fetched","sources":sources}),
            )?;
        }
        Ok(())
    })?;
    {
        let matcher = if let Some((index, true)) = records.captured(&entry)? {
            pages.with_context(index, |page| {
                page.robots_txt
                    .as_deref()
                    .map(|body| crate::crawler::RobotsMatcher::for_product(body, "Googlebot"))
            })?
        } else {
            None
        };
        records.visit(SOURCES, |url,sources| {
            let sources=&sources;
            let base=get(&db,"base",url)?;
            if base.is_none() && rows(sources).iter().all(|source| source=="redirect") {
                return Ok(());
            }
            let mut row=if let Some(row)=base {row}
            else if let Some(mut alias)=get(&db,"alias",url)? {
                let source=alias[1].as_str().ok_or_else(||anyhow::anyhow!("Invalid document alias"))?;
                if db.prepare_cached("SELECT 1 FROM details WHERE url=?1")?.exists([source])?{
                    staged::detail(&db,url,&json!({"documentSourceUrl":source}))?;
                }
                alias[0].take()
            }else{
                let blocked=matcher.as_ref().is_some_and(|robots| !robots.is_allowed(url));
                json!({"url":url,"indexability":if blocked{"robots-blocked"}else{"not-fetched"},"depth":records.get(DEPTH,url)?})
            };
            let known: BTreeSet<_> = rows(&row["sources"])
                .iter()
                .chain(rows(sources))
                .filter_map(Value::as_str)
                .collect();
            row["sources"] = json!(known);
            let discovery = records.get(FIRST,url)?;
            if discovery.is_object() {
                row["firstDiscovery"] = discovery;
            }
            if let Some(state) = records.get(MEASUREMENT,url)?.as_str() {
                row["measurement"] = json!(state);
                if row["status"].is_null() && state == "robots-blocked" {
                    row["indexability"] = json!("robots-blocked");
                }
            }
            set(&db,"base",url,&row)
        })?;
    }
    if let Some((custom, _)) = &mut extractions {
        let mut stmt=db.prepare("SELECT url,json_extract(data,'$.documentSourceUrl') FROM details WHERE json_type(data,'$.documentSourceUrl')='text' ORDER BY rowid")?;
        let mut aliases = stmt.query([])?;
        while let Some(alias) = aliases.next()? {
            let url = alias.get_ref(0)?.as_str()?;
            if records.get("extraction", url)?.is_null() {
                let fields = records.get("extraction", alias.get_ref(1)?.as_str()?)?;
                if !fields.is_null() {
                    set(&db, "copy", url, &custom.copy_extractions(&fields))?;
                }
            }
        }
    }
    let mut membership = json!({"missing":0,"redirected":0,"nonIndexable":0,"indexable":0,"unknown":0,
        "linkReachability":"not-assessed"});
    // Count the same final inventory rows and buckets used by the Pages filters.
    let mut by_status = json!({});
    let mut by_indexability = json!({});
    staged::for_items(&db, "base", |key, mut row| {
        let url = normalize(text(&row, "url"));
        let parents: usize = db
            .prepare_cached("SELECT count(*) FROM parents WHERE target=?1")?
            .query_row([&url], |r| r.get(0))?;
        if let Some(key) = row.as_object_mut().and_then(|r| r.remove("_comparisonKey")) {
            let summary = get(&db, "duplicates", key.as_str().unwrap_or_default())?
                .ok_or_else(|| anyhow::anyhow!("Missing comparison cohort"))?;
            if summary["members"].as_u64().unwrap_or_default() > 1 {
                row["comparison"] = json!({"state":"Exact duplicate","group":summary["group"],
                    "members":summary["members"],"canonical":duplicates::classify(&summary)});
            } else if row["comparison"].is_null() && comparable > 1 {
                row["comparison"] = json!({"state":"Unique"});
            }
        }
        row["inlinkCount"] = json!(parents);
        if let Some(sources) = row
            .get_mut("canonicalEvidence")
            .and_then(|e| e["sources"].as_array_mut())
        {
            for source in sources {
                if source["queryRedacted"] == false
                    && let Some(target) = source["destination"].as_str()
                    && let Some(observed) = get(&db, "base", &normalize(target))?
                {
                    source["status"] = observed["status"].clone();
                    source["indexability"] = observed["indexability"].clone();
                }
            }
        }
        if graph.is_some() {
            let followed:usize=db.prepare_cached("SELECT count(*) FROM edges WHERE target=?1 AND source<>?1 AND json_extract(data,'$.linkType')='follow' AND json_extract(data,'$.external')=0")?.query_row([&url],|r|r.get(0))?;
            if followed > 0 || complete_links {
                row["followedOccurrences"] = json!(followed);
            }
        }
        let link_distance = graph.as_ref().and_then(|graph| graph.distance_for(&url));
        let indexability = text(&row, "indexability");
        let class = status_class(recorded_status(&row["status"]));
        for count in [&mut by_status[class], &mut by_indexability[indexability]] {
            *count = json!(count.as_u64().unwrap_or_default() + 1);
        }
        let excluded = matches!(
            indexability,
            "robots-blocked" | "noindex" | "canonical-elsewhere" | "redirect" | "non-html"
        ) || matches!(
            records.get(MEASUREMENT, &url)?.as_str(),
            Some("filtered" | "redirect-policy-blocked")
        );
        let has_seed = rows(&row["sources"])
            .iter()
            .any(|source| matches!(source.as_str(), Some("sitemap" | "import")));
        if opts.sitemap_only && has_seed {
            let state = match indexability {
                "redirect" => "redirected",
                "http-status" if matches!(row["status"].as_u64(), Some(404 | 410)) => "missing",
                "noindex" | "canonical-elsewhere" | "non-html" => "nonIndexable",
                "indexable" => "indexable",
                _ => "unknown",
            };
            membership[state] = json!(membership[state].as_u64().unwrap() + 1);
            row["sitemapStatus"] = json!(state);
        }
        let landing = rows(&row["sources"])
            .iter()
            .any(|source| matches!(source.as_str(), Some("gsc" | "ga4")));
        let isolated = !opts.sitemap_only
            && !excluded
            && row["indexability"] == "indexable"
            && (has_seed || landing)
            && (url != entry || !opts.seed_urls.is_empty())
            && link_distance.is_none()
            && parents == 0;
        let incomplete = isolated && opts.seed_urls.is_empty() && !complete_links;
        let orphan = isolated && !incomplete;
        let relationship = if excluded {
            "excluded"
        } else if link_distance.is_some() {
            "reachable"
        } else if graph.is_some() && parents != 0 {
            "unreachable-linked"
        } else if orphan {
            "orphan-candidate"
        } else {
            "unknown"
        };
        if landing || (has_seed && opts.seed_urls.is_empty() && !opts.sitemap_only) {
            row["linkCoverage"] = json!(if complete_links {
                "complete"
            } else {
                "incomplete"
            });
        }
        row["orphanCandidate"] = if incomplete {
            Value::Null
        } else {
            json!(orphan)
        };
        row["crawlDepth"] = row["depth"].clone();
        row["linkDistance"] = json!(link_distance);
        row["reachability"] = json!(relationship);
        if let Some((_, unavailable)) = &extractions {
            let fields = records.get("extraction", key)?;
            row["customExtraction"] = if fields.is_null() {
                get(&db, "copy", key)?.unwrap_or_else(|| unavailable.clone())
            } else {
                fields
            };
        }
        set(&db, "row", key, &row)
    })?;
    if let Some(graph) = &graph {
        graph.check()?;
    }
    let mut result = json!({
        "rows":null, "links":null, "invalidRows":opts.invalid_seeds,
        "scope":{"entry":opts.url,"seeds":opts.seed_urls,"mode":if opts.sitemap_only{"sitemap"}else if opts.seed_urls.is_empty(){"linked"}else{"list"}},
        "coverage":{"anchorScope":"http-links","completeLinks":complete_links,"statusClass":by_status,"indexability":by_indexability,
            "attempted":coverage["attempted"],"measured":coverage["measured"],"notFetched":coverage["notFetched"]}
    });
    if opts.sitemap_only {
        result["coverage"]["unclassifiedMembers"] = membership["unknown"].clone();
        result["sitemapAudit"] = membership;
    }
    for key in ["mobilePageLimit", "privateCaptures", "textAnalysis"] {
        if let Some(value) = coverage.get(key) {
            result["coverage"][key] = value.clone();
        }
    }
    if let Some(discovery) = coverage.get("discovery") {
        result["coverage"]["discovery"] = discovery.clone();
    }
    result["coverage"]["redirects"]=db.query_row("SELECT count(DISTINCT source), count(DISTINCT COALESCE(json_extract(data,'$.linkedUrl'),target)) FROM edges WHERE json_type(data,'$.destination')='object'",[],|row|Ok(json!({"referrers":row.get::<_,usize>(0)?,"targets":row.get::<_,usize>(1)?})))?;
    mismatches.attach(&mut result["coverage"]);
    staged::Staged::finish(db, result)
}

fn media_type(value: &str) -> Option<&str> {
    let media = value.split(';').next().unwrap_or("").trim();
    (media.len() <= 127
        && media.split_once('/').is_some_and(|(kind, subtype)| {
            [kind, subtype].iter().all(|token| {
                !token.is_empty()
                    && token.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
                    })
            })
        }))
    .then_some(media)
}

fn analysis_text(page: &Context) -> Value {
    let mut body = page
        .first("body")
        .map(Context::analysis_sample)
        .unwrap_or_default();
    let clipped = body.len() > 16384;
    if clipped {
        body.truncate(body.floor_char_boundary(16384));
    }
    let mut limited = false;
    let headings: Vec<_> = page
        .select("h1,h2,h3,h4,h5,h6")
        .into_iter()
        .map(Context::analysis_sample)
        .filter(|text| !text.is_empty())
        .take(65)
        .enumerate()
        .filter_map(|(i, text)| {
            limited |= i == 64 || text.chars().nth(256).is_some();
            (i < 64).then(|| compact_text(&text, 256))
        })
        .collect();
    let topics = topics::rank(
        &page.main_text_with_block_boundaries(),
        &page.attr("html", "lang").unwrap_or_default(),
    );
    json!({"topics":topics,"jsonLd":history::schema_sample(page),"body":body,"bodyMethod":"visible-blocks","bodyLimited":clipped,"headings":headings,"headingsLimited":limited,
        "lang":page.attr("html","lang").map(|tag|compact_text(&tag,48))})
}

fn canonical_declarations(page: &Context, html: bool) -> (Value, Option<String>) {
    let base = page.original_document_base();
    let document = page.document_url();
    let mut targets = BTreeSet::new();
    let mut sources = Vec::new();
    let mut invalid = false;
    let mut truncated = false;
    let mut observe = |source: &str, base: &url::Url, value: &str| {
        let target = base.join(value).ok().filter(|url| {
            !value.trim().is_empty()
                && matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
        });
        if let Some(url) = &target {
            if targets.len() < 2 {
                targets.insert(page.normalize_site_url(url.as_str()));
            }
        } else {
            invalid = true
        }
        if sources.len() == 8 {
            truncated = true;
        } else {
            let destination = target.and_then(detail::evidence_url);
            sources.push(json!({"source":source,"destination":destination.as_ref().map(|p|&p.0),"queryRedacted":destination.is_some_and(|p|p.1)}));
        }
    };
    if html {
        for tag in page.select("head link[rel~=canonical i]") {
            observe("HTML", &base, tag.attr("href").unwrap_or(""));
        }
    }
    for value in crate::rules::group1::header_canonicals(page) {
        observe("HTTP Link", &document, value);
    }
    let state = if targets.len() > 1 {
        "Conflicting"
    } else if invalid {
        "Invalid"
    } else if targets.is_empty() {
        "Missing"
    } else if targets.contains(&page.normalize_site_url(document.as_str())) {
        "Self"
    } else {
        "Other target"
    };
    (
        json!({"state":state,"sources":sources,"truncated":truncated}),
        targets.pop_first(),
    )
}

#[test]
fn equivalent_and_conflicting_canonical_declarations() {
    let invalid = Context::from_html(
        "https://example.test/a",
        "<body><link rel=canonical href='/a'>",
    );
    assert_eq!(canonical_declarations(&invalid, true).0["state"], "Missing");
    let query = Context::from_html(
        "https://example.test/a",
        "<head><link rel=canonical href='/view?id=1'></head><body><link rel=canonical href='/ignored'>",
    );
    let (evidence, target) = canonical_declarations(&query, true);
    assert_eq!(evidence["state"], "Other target");
    assert_eq!(
        target.unwrap(),
        query.normalize_site_url("https://example.test/view?id=1")
    );
    assert!(!evidence.to_string().contains("id=1"));
    let mut page = Context::from_html("https://example.test/a", "<link rel=canonical href='/a'>");
    page.headers.insert(
        "link".into(),
        "<https://example.test/a>; rel=canonical".into(),
    );
    assert_eq!(canonical_declarations(&page, true).0["state"], "Self");
    page.headers
        .insert("link".into(), "</b>; rel=canonical".into());
    assert_eq!(
        canonical_declarations(&page, true).0["state"],
        "Conflicting"
    );
    assert_eq!(
        canonical_declarations(&page, false).0["state"],
        "Other target"
    );
}
pub(crate) fn is_html(page: &Context, media: &str) -> bool {
    !page.html.trim().is_empty()
        && (media.eq_ignore_ascii_case("text/html")
            || media.eq_ignore_ascii_case("application/xhtml+xml")
            || media.is_empty() && crate::rules::compiled_regex(
                r"(?i)<(?:!doctype\s+html|html|head|body|title|meta|main|article|section|h1|p|div|a)\b",
            ).is_match(&page.html))
}

pub(crate) fn single_metadata(page: &Context, row: &mut Value) {
    let media = page
        .header("content-type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    if (200..300).contains(&page.status)
        && page.status != 206
        && !page.private_response()
        && is_html(page, media)
    {
        row["socialMeta"] = insights::social::capture(page);
        row["canonicalEvidence"] = canonical_declarations(page, true).0;
        row["contentStats"] = json!({"titles":page.html_title_elements().count(),"descriptions":page.select("meta[name=description i]").len()});
    }
    row["openGraph"] = json!(insights::social::assessment(&row["socialMeta"]));
}

fn link_region(element: scraper::ElementRef<'_>) -> &'static str {
    for parent in element.ancestors().filter_map(scraper::ElementRef::wrap) {
        let role = parent
            .attr("role")
            .and_then(|v| v.split_ascii_whitespace().next())
            .unwrap_or_default();
        match role.to_ascii_lowercase().as_str() {
            "navigation" => return "Navigation",
            "banner" => return "Header",
            "main" => return "Main content",
            "contentinfo" => return "Footer",
            "none" | "presentation" => continue,
            _ => {}
        }
        match parent.value().name() {
            "nav" => return "Navigation",
            "header" => return "Header",
            "main" => return "Main content",
            "footer" => return "Footer",
            _ => {}
        }
    }
    "Other"
}

fn page_observations(
    db: &rusqlite::Connection,
    page: &Context,
    stored: Option<&Value>,
    canonical: Option<&str>,
    robots_directives: &[String],
    discover_javascript: bool,
    has_links: bool,
) -> Result<Map<String, Value>> {
    let mut fields = Map::new();
    let timing = stored.and_then(|row| {
        ["loadTime", "responseTime"]
            .into_iter()
            .find_map(|key| observed_number(&row[key]))
    });
    if let Some(timing) = timing {
        fields.insert("responseTimeMs".into(), json!(timing));
    }
    // Native snapshots omit the chain for requests with no redirect. Older data
    // may omit both the chain and the timing, which leaves this count unknown.
    if !page.redirect_chain.is_empty()
        || timing.is_some()
        || stored.is_some_and(|row| row["redirectChain"].is_array())
    {
        fields.insert(
            "redirectCount".into(),
            json!(page.redirect_chain.len().saturating_sub(1)),
        );
    }

    if let Some(weights) = detail::weights(page) {
        fields.insert("weights".into(), weights);
    }
    let media = page
        .header("content-type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    if let Some(media) = media_type(media) {
        fields.insert("contentType".into(), json!(media.to_ascii_lowercase()));
    }
    let html = is_html(page, media);
    if html {
        if (200..300).contains(&page.status) && page.status != 206 && !page.private_response() {
            if page.rendered_html.is_some() || page.render_diagnostics.is_some() {
                fields.insert("domChanges".into(), render::compare(page));
            }
            fields.insert("socialMeta".into(), insights::social::capture(page));
        }
        let language = page.attr("html", "lang").map(|v| compact_text(&v, 64));
        let tags = page.select("link[rel~=alternate i][hreflang][href]");
        let alternates = tags
            .iter()
            .filter_map(|tag| tag.attr("hreflang"))
            .take(128)
            .map(|v| compact_text(v, 64))
            .collect::<BTreeSet<_>>();
        fields.insert(
            "languages".into(),
            json!({"html":language.iter().collect::<Vec<_>>(),"alternates":alternates,"truncated":tags.len()>128}),
        );
        let headings = page.select("h1");
        let first = headings
            .first()
            .map(|heading| heading.text().collect::<String>());
        let description = page.attr("meta[name=description i]", "content");
        let title = page.document_title();
        fields.insert(
            "title".into(),
            json!(compact_text(title.as_deref().unwrap_or(""), 300)),
        );
        fields.insert(
            "metaDescription".into(),
            json!(compact_text(description.as_deref().unwrap_or(""), 500)),
        );
        fields.insert(
            "h1".into(),
            json!(compact_text(first.as_deref().unwrap_or(""), 300)),
        );
        let mut images = [0usize; 4];
        let mut examples = Vec::new();
        let base = page.original_document_base();
        for (index, image) in page.select("img").into_iter().enumerate() {
            let category = match image.attr("alt") {
                None => 0,
                Some(value) if !value.trim().is_empty() => 2,
                _ if image.attr("role").is_some_and(|role| {
                    role.eq_ignore_ascii_case("presentation") || role.eq_ignore_ascii_case("none")
                }) || image
                    .attr("aria-hidden")
                    .is_some_and(|v| v.eq_ignore_ascii_case("true")) =>
                {
                    3
                }
                _ => 1,
            };
            images[category] += 1;
            if images[category] <= 3 {
                let src = image
                    .attr("src")
                    .filter(|src| !src.trim().is_empty() && src.len() <= 512)
                    .and_then(|src| base.join(src).ok())
                    .and_then(detail::evidence_url)
                    .filter(|(url, _)| url.len() <= 512);
                examples.push(json!({"position":index+1,"category":category,"url":src.as_ref().map(|p|&p.0),"queryRedacted":src.is_some_and(|p|p.1)}));
            }
        }
        let length = |v: &Option<String>| v.as_ref().map(|text| text.trim().chars().count());
        fields.insert("contentStats".into(),json!({
            "title":length(&title),"titles":page.html_title_elements().count(),
            "description":length(&description),"descriptions":page.select("meta[name=description i]").len(),
            "heading":length(&first),"images":images,"imageExamples":examples,
            "readingEase":crate::rules::group2::reading_ease(page)
        }));
        fields.insert("h1Count".into(), json!(headings.len()));
        fields.insert("wordCountSource".into(), json!("main-unicode-v1"));
        fields.insert(
            "wordCount".into(),
            json!(
                page.main_text_with_block_boundaries()
                    .unicode_words()
                    .count()
            ),
        );
        if has_links {
            let (internal, external) = outbound_counts(db, page)?;
            fields.insert("internalOutlinkCount".into(), json!(internal));
            fields.insert("externalOutlinkCount".into(), json!(external));
        }
    }
    if html || canonical.is_some() {
        let state = match canonical {
            None => "missing",
            Some(url)
                if page.normalize_site_url(url)
                    == page.normalize_site_url(page.document_url().as_str()) =>
            {
                "self"
            }
            Some(_) => "other",
        };
        fields.insert("canonicalState".into(), json!(state));
    }
    if html || page.header("x-robots-tag").is_some() {
        let tokens = robots_directives
            .iter()
            .filter(|value| {
                value.len() <= 48
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
            })
            .cloned()
            .chain(crate::rules::group1::observed_robots_arguments(page))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(32)
            .collect::<Vec<_>>();
        fields.insert("robotsDirectives".into(), json!(tokens));
    }
    if let Some(layout) = page.trusted_mobile_layout() {
        fields.insert("mobileLayout".into(),json!({"viewportWidth":layout["viewportWidth"],"documentWidth":layout["documentWidth"]}));
    }
    let rendered = page.rendered_html.is_some() || page.crawl_rendered_links.is_some();
    if rendered || discover_javascript {
        fields.insert("rendered".into(), json!(rendered));
    }
    if let Some(cwv) = &page.cwv {
        for (metric, key) in [("lcp", "lcpMs"), ("cls", "cls"), ("inp", "inpMs")] {
            let key = if metric == "inp" && cwv["inpSynthetic"] == true {
                "syntheticInpMs"
            } else {
                key
            };
            if let Some(value) = observed_number(&cwv[metric]) {
                fields.insert(key.into(), json!(value));
            }
        }
    }
    Ok(fields)
}

fn observed_number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn compact_text(text: &str, limit: usize) -> String {
    let mut result = String::new();
    let mut length = 0;
    let mut space = false;
    for character in text.chars() {
        if matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            continue;
        }
        if character.is_whitespace() || character.is_control() || character == '\u{feff}' {
            space = !result.is_empty();
            continue;
        }
        if length + usize::from(space) >= limit {
            break;
        }
        if space {
            result.push(' ');
            length += 1;
            space = false;
        }
        result.push(character);
        length += 1;
    }
    result
}

fn outbound_counts(db: &rusqlite::Connection, page: &Context) -> Result<(usize, usize)> {
    db.prepare_cached("DELETE FROM outbound")?.execute([])?;
    let mut insert = db.prepare_cached("INSERT OR IGNORE INTO outbound VALUES(?1,?2)")?;
    let mut counts = [0usize; 2];
    let current = page.normalize_site_url(page.document_url().as_str());
    let requested = page.normalize_site_url(page.url.as_str());
    let mut add = |href: &str, internal: bool| -> Result<()> {
        if href.len() <= crate::context::MAX_URL_BYTES
            && let Ok(url) = crate::context::validate_url(href)
        {
            let url = page.normalize_site_url(url.as_str());
            if url != current && url != requested {
                counts[usize::from(internal)] +=
                    insert.execute(rusqlite::params![internal, url])?;
            }
        }
        Ok(())
    };
    let mut query = db.prepare_cached(
        "SELECT target,json_extract(data,'$.external') FROM edges WHERE source=?1",
    )?;
    let mut rows = query.query([page.url.as_str()])?;
    while let Some(row) = rows.next()? {
        add(row.get_ref(0)?.as_str()?, !row.get::<_, bool>(1)?)?;
    }
    Ok((counts[1], counts[0]))
}

fn page_indexability(
    status: Option<u64>,
    page: Option<&Context>,
    noindex: bool,
    canonical: Option<&str>,
    url: &str,
    normalize: &impl Fn(&str) -> String,
) -> &'static str {
    if !status.is_some_and(|code| (200..300).contains(&code)) {
        "http-status"
    } else if noindex {
        "noindex"
    } else if canonical.is_some_and(|target| normalize(target) != normalize(url)) {
        "canonical-elsewhere"
    } else if page.is_none_or(|page| {
        page.html.trim().is_empty()
            || page.header("content-type").is_some_and(|value| {
                !matches!(
                    value
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "text/html" | "application/xhtml+xml" | ""
                )
            })
    }) {
        "non-html"
    } else {
        "indexable"
    }
}

// The dashboard and its immutable inventory keys are published in one transaction.
pub(crate) const INVENTORY_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "/inventory-1");

fn inventory_columns() -> impl Iterator<Item = &'static str> {
    columns(true).chain(["customExtraction"])
}

pub(crate) fn inventory_insert(db: &rusqlite::Connection) -> Result<rusqlite::Statement<'_>> {
    let names = inventory_columns().collect::<Vec<_>>();
    let placeholders = vec!["?"; names.len() + 6].join(",");
    Ok(db.prepare(&format!(
        "INSERT INTO native_inventory(audit_id,{},path,titleState,descriptionState,h1State,foldedUrl)
         VALUES({placeholders})", names.join(",")
    ))?)
}

pub(crate) fn index_inventory_row(
    insert: &mut rusqlite::Statement<'_>,
    id: &str,
    row: &Value,
) -> Result<()> {
    use rusqlite::types::Value as Sql;
    let url = text(row, "url");
    let keys = inventory_columns().map(|field| {
        sort_key(row, field)
            .map(SortKey::sqlite)
            .unwrap_or(Sql::Null)
    });
    let path = url::Url::parse(url).ok().map(|u| u.path().to_owned());
    let states = ["title", "metaDescription", "h1"]
        .map(|field| Sql::Text(text_state(row[field].as_str()).into()));
    let values = std::iter::once(Sql::Text(id.into()))
        .chain(keys)
        .chain([Sql::from(path)])
        .chain(states)
        .chain([Sql::Text(url.to_lowercase())]);
    insert.execute(rusqlite::params_from_iter(values))?;
    Ok(())
}

pub(crate) struct InventoryQuery<'a> {
    content: Option<history::ContentQuery<'a>>,
    search: Option<String>,
    url_regex: Option<regex::Regex>,
    extraction: Option<(&'a str, &'a str)>,
    status: Option<&'a str>,
    status_class: Option<&'a str>,
    indexability: Option<&'a str>,
    canonical: Option<String>,
    canonical_state: Option<&'a str>,
    path: Option<&'a str>,
    source: Option<&'a str>,
    orphans: bool,
    measurement: Option<&'a str>,
    content_type: Option<String>,
    text_states: [(&'static str, Option<&'a str>); 3],
    max_depth: Option<u64>,
    min_inlinks: Option<u64>,
    sort: Option<&'a str>,
    descending: bool,
}

impl<'a> InventoryQuery<'a> {
    pub(crate) fn has_filters(&self) -> bool {
        self.search.is_some()
            || self.url_regex.is_some()
            || self.extraction.is_some()
            || self.status.is_some()
            || self.status_class.is_some()
            || self.indexability.is_some()
            || self.canonical.is_some()
            || self.canonical_state.is_some()
            || self.path.is_some()
            || self.source.is_some()
            || self.orphans
            || self.measurement.is_some()
            || self.content_type.is_some()
            || self.text_states.iter().any(|(_, state)| state.is_some())
            || self.max_depth.is_some()
            || self.min_inlinks.is_some()
    }

    pub(crate) fn parse(mut param: impl FnMut(&str) -> Option<&'a str>) -> Result<Self> {
        let content = history::ContentQuery::parse(&mut param)?;
        let mut get = |key| param(key).filter(|value| !value.is_empty());
        let search = get("q").map(str::trim).filter(|value| !value.is_empty());
        if search.is_some_and(|value| value.chars().count() > 300) {
            bail!("Search must contain at most 300 characters.");
        }
        let url_regex = get("urlRegex")
            .map(|pattern| -> Result<_> {
                anyhow::ensure!(pattern.len() <= 512, "URL regex must be at most 512 bytes.");
                regex::RegexBuilder::new(pattern)
                    .size_limit(1024 * 1024)
                    .dfa_size_limit(1024 * 1024)
                    .build()
                    .map_err(|_| anyhow::anyhow!("Invalid or overly complex URL regex."))
            })
            .transpose()?;
        let extraction = match (get("extractionName"), get("extractionValue")) {
            (None, None) => None,
            (Some(name), Some(value)) if name.len() <= 256 && value.len() <= 512 => {
                Some((name, value))
            }
            _ => bail!("Supply an extraction name and exact value (up to 256 and 512 bytes)."),
        };
        let sort = get("sort");
        if sort.is_some_and(|field| !inventory_columns().any(|column| column == field)) {
            bail!("Choose a supported inventory sort column.");
        }
        let order = choice(
            "order",
            get("order").or_else(|| get("direction")),
            &["asc", "desc"],
        )?;
        let text_states = [
            (
                "title",
                choice("titleState", get("titleState"), TEXT_STATES)?,
            ),
            (
                "metaDescription",
                choice("descriptionState", get("descriptionState"), TEXT_STATES)?,
            ),
            ("h1", choice("h1State", get("h1State"), TEXT_STATES)?),
        ];
        Ok(Self {
            url_regex,
            extraction,
            content,
            search: search.map(str::to_lowercase),
            status: get("status"),
            status_class: choice(
                "statusClass",
                get("statusClass"),
                &["1xx", "2xx", "3xx", "4xx", "5xx", "none"],
            )?,
            indexability: get("indexability"),
            canonical: get("canonical").map(str::to_lowercase),
            canonical_state: choice(
                "canonicalState",
                get("canonicalState"),
                &["missing", "self", "other", "unmeasured"],
            )?,
            path: get("path"),
            source: get("source"),
            orphans: get("orphans") == Some("true"),
            measurement: get("measurement"),
            content_type: get("contentType").map(str::to_lowercase),
            text_states,
            max_depth: query_count("maxDepth", get("maxDepth"))?,
            min_inlinks: query_count("minInlinks", get("minInlinks"))?,
            sort,
            descending: order == Some("desc"),
        })
    }

    pub(crate) fn matches(&self, row: &Value) -> bool {
        let status = recorded_status(&row["status"]);
        self.status
            .is_none_or(|wanted| status.is_some_and(|code| code.to_string() == wanted))
            && self
                .status_class
                .is_none_or(|wanted| wanted == status_class(status))
            && self
                .indexability
                .is_none_or(|wanted| row["indexability"] == wanted)
            && self
                .canonical
                .as_ref()
                .is_none_or(|wanted| text(row, "canonical").to_lowercase().contains(wanted))
            && self.canonical_state.is_none_or(|wanted| {
                row["canonicalState"].as_str().unwrap_or("unmeasured") == wanted
            })
            && self
                .url_regex
                .as_ref()
                .is_none_or(|pattern| pattern.is_match(text(row, "url")))
            && self.extraction.is_none_or(|(name, value)| {
                extraction_entries(row).iter().any(|entry| {
                    entry["name"] == name && rows(&entry["values"]).iter().any(|v| v == value)
                })
            })
            && self.path.is_none_or(|wanted| {
                url::Url::parse(text(row, "url")).is_ok_and(|url| url.path().contains(wanted))
            })
            && self
                .source
                .is_none_or(|wanted| rows(&row["sources"]).iter().any(|value| value == wanted))
            && (!self.orphans || row["orphanCandidate"] == true)
            && self.measurement.is_none_or(|wanted| {
                let state = measurement(row);
                state == wanted || wanted == "unmeasured" && state != "measured"
            })
            && self
                .content_type
                .as_ref()
                .is_none_or(|wanted| text(row, "contentType").to_lowercase().contains(wanted))
            && self
                .max_depth
                .is_none_or(|maximum| row["depth"].as_u64().is_some_and(|depth| depth <= maximum))
            && self.min_inlinks.is_none_or(|minimum| {
                row["inlinkCount"]
                    .as_u64()
                    .is_some_and(|count| count >= minimum)
            })
            && self.text_states.iter().all(|(field, state)| {
                state.is_none_or(|wanted| wanted == text_state(row[field].as_str()))
            })
            && self.search.as_ref().is_none_or(|wanted| {
                [
                    "url",
                    "title",
                    "metaDescription",
                    "h1",
                    "canonical",
                    "finalUrl",
                ]
                .iter()
                .any(|field| text(row, field).to_lowercase().contains(wanted))
            })
    }

    // Predicates refer only to stored keys. Rules needing the original JSON use matches().
    fn indexed_filters(&self) -> Option<(String, Vec<rusqlite::types::Value>)> {
        if self.content.is_some()
            || self.url_regex.is_some()
            || self.extraction.is_some()
            || self.source.is_some()
            || self.status_class.is_some()
        {
            return None;
        }
        let mut sql = String::new();
        let mut args = Vec::new();
        let mut add = |predicate: &str, value| {
            sql.push_str(" AND ");
            sql.push_str(predicate);
            args.push(value);
        };
        // Bind once after the audit ID. Each key was lowercased in Rust, including
        // Unicode. Keep fields separate and treat SQL wildcard characters literally.
        if let Some(search) = &self.search {
            add(
                "(instr(foldedUrl, ?2) OR instr(title, ?2) OR instr(metaDescription, ?2)
                  OR instr(h1, ?2) OR instr(canonical, ?2) OR instr(finalUrl, ?2))",
                rusqlite::types::Value::Text(search.clone()),
            );
        }
        for (predicate, value) in [
            ("instr(path, ?)", self.path),
            ("instr(canonical, ?)", self.canonical.as_deref()),
            ("instr(contentType, ?)", self.content_type.as_deref()),
            ("canonicalState = ?", self.canonical_state),
            ("indexability = ?", self.indexability),
            ("titleState = ?", self.text_states[0].1),
            ("descriptionState = ?", self.text_states[1].1),
            ("h1State = ?", self.text_states[2].1),
        ] {
            if let Some(value) = value {
                add(predicate, SortKey::Text(value.to_owned()).sqlite());
            }
        }
        if let Some(state) = self.measurement {
            let (predicate, value) = if state == "unmeasured" {
                ("measurement <> ?", "measured")
            } else {
                ("measurement = ?", state)
            };
            add(predicate, SortKey::Text(value.to_owned()).sqlite());
        }
        if let Some(status) = self.status {
            let code = status.parse::<u16>().ok()?;
            if !(100..600).contains(&code) || code.to_string() != status {
                return None;
            }
            add("status = ?", SortKey::Number(code.into()).sqlite());
        }
        if self.orphans {
            add("orphanCandidate = ?", SortKey::Bool(true).sqlite());
        }
        if let Some(max) = self.max_depth {
            add("depth <= ?", SortKey::Number(max as f64).sqlite());
        }
        if let Some(min) = self.min_inlinks {
            add("inlinkCount >= ?", SortKey::Number(min as f64).sqlite());
        }
        Some((sql, args))
    }

    /// Order narrow keys first, then read the full evidence for the requested window only.
    pub(crate) fn window(
        &self,
        source: &Source<'_>,
        offset: usize,
        limit: usize,
        retained: &mut crate::resource::OwnedDocument,
        project: impl Fn(&Value) -> Value,
    ) -> Result<Option<Value>> {
        use rusqlite::OptionalExtension;
        let stats = match &source.rows {
            SourceRows::Indexed { db, id, counts } => db
                .query_row(
                    "SELECT inventory FROM native_dashboard
                     WHERE audit_id=?1 AND version=?2 AND inventory IS NOT NULL",
                    rusqlite::params![id, INVENTORY_VERSION],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .map(|stats| (db, id, counts.0, stats)),
            _ => None,
        };
        if let Some((db, id, count, stats)) = stats
            && let Some((filter, args)) = self.indexed_filters()
        {
            use rusqlite::{params_from_iter, types::Value as Sql};
            let mut result: Value = serde_json::from_str(&stats)?;
            let mut params = vec![Sql::Text(id.clone())];
            params.extend(args);
            let n = db.query_row(
                "SELECT count(*) FROM native_crawl_rows WHERE audit_id=?1",
                [id],
                |r| r.get::<_, usize>(0),
            )?;
            anyhow::ensure!(n == count, "Incomplete saved crawl index section rows");
            // Only a static column name may enter SQL. URL breaks ties in either direction.
            let field = inventory_columns()
                .find(|&key| Some(key) == self.sort)
                .unwrap_or("url");
            let direction = if self.descending && self.sort.is_some() {
                "DESC"
            } else {
                "ASC"
            };
            let mut total = count;
            let sql = if field == "url" && filter.is_empty() {
                format!(
                    "SELECT data FROM native_crawl_rows WHERE audit_id=?1 ORDER BY url {direction} LIMIT ?2 OFFSET ?3"
                )
            } else {
                let indexed = db.query_row(
                    "SELECT count(*) FROM native_inventory WHERE audit_id=?1",
                    [id],
                    |r| r.get::<_, usize>(0),
                )?;
                anyhow::ensure!(indexed == count, "Incomplete inventory keys");
                if !filter.is_empty() {
                    let (matches, measured) = db.query_row(
                        &format!(
                            "SELECT count(*), count(*) FILTER (WHERE measurement='measured')
                                  FROM native_inventory WHERE audit_id=?1{filter}"
                        ),
                        params_from_iter(&params),
                        |r| Ok((r.get::<_, usize>(0)?, r.get::<_, usize>(1)?)),
                    )?;
                    total = matches;
                    result["measured"] = json!(measured);
                }
                format!(
                    "SELECT (SELECT data FROM native_crawl_rows WHERE audit_id=?1 AND url=page.url)
                         FROM (SELECT url,{field} AS k FROM native_inventory WHERE audit_id=?1{filter}
                               ORDER BY k {direction} NULLS LAST,url LIMIT ? OFFSET ?) AS page
                         ORDER BY k {direction} NULLS LAST,url"
                )
            };
            let mut query = db.prepare(&sql)?;
            params.push(Sql::Integer(limit.try_into()?));
            params.push(Sql::Integer(offset.try_into()?));
            let mut cursor = query.query(params_from_iter(&params))?;
            let mut lease = source.budget().acquire("inventory reader", 0)?;
            let mut selected = Vec::new();
            while let Some(row) = cursor.next()? {
                let raw = row.get_ref(0)?.as_str()?;
                lease.cover_json(raw.as_bytes())?;
                let item = project(&serde_json::from_str(raw)?);
                serde_json::to_writer(&mut *retained, &item)?;
                selected.push(item);
            }
            anyhow::ensure!(
                selected.len() == limit.min(total.saturating_sub(offset)),
                "Incomplete inventory window"
            );
            for key in ["scope", "coverage", "invalidRows"] {
                result[key] = source.header[key].clone();
            }
            result["total"] = json!(total);
            result["population"] = json!(n);
            result["rows"] = Value::Array(selected);
            return Ok(Some(result));
        }
        self.listing(offset, limit, retained, project, |visit| {
            source.visit("rows", visit)?;
            Ok(Some(source.header.clone()))
        })
    }

    /// Scan a saved or staged inventory in its recorded order. Only an explicit
    /// sort needs a disk index. The response owns just the requested window.
    pub(crate) fn listing(
        &self,
        offset: usize,
        limit: usize,
        retained: &mut crate::resource::OwnedDocument,
        project: impl Fn(&Value) -> Value,
        scan: impl FnOnce(&mut dyn FnMut(&Value) -> Result<()>) -> Result<Option<Value>>,
    ) -> Result<Option<Value>> {
        let mut selected = Vec::new();
        let mut total = 0;
        let mut population = 0usize;
        let mut measured = 0usize;
        let mut sources = BTreeSet::<String>::new();
        let db = if self.sort.is_some() {
            let db = crate::resource::scratch()?;
            db.execute_batch("CREATE TABLE ordered(k,url TEXT,data TEXT)")?;
            Some(db)
        } else {
            None
        };
        let mut insert = db
            .as_ref()
            .map(|db| db.prepare("INSERT INTO ordered VALUES(?1,?2,?3)"))
            .transpose()?;
        let Some(header) = scan(&mut |row| {
            population += 1;
            for source in rows(&row["sources"]).iter().filter_map(Value::as_str) {
                if !sources.contains(source) {
                    serde_json::to_writer(&mut *retained, &[source])?;
                    sources.insert(source.to_owned());
                }
            }
            if !self.matches(row) {
                return Ok(());
            }
            measured += usize::from(measurement(row) == "measured");
            if let (Some(field), Some(stmt)) = (self.sort, &mut insert) {
                let key = sort_key(row, field).map(SortKey::sqlite);
                stmt.execute(rusqlite::params![
                    key,
                    text(row, "url"),
                    serde_json::to_string(&project(row))?
                ])?;
            } else if total >= offset && selected.len() < limit {
                let item = project(row);
                serde_json::to_writer(&mut *retained, &item)?;
                selected.push(item);
            }
            total += 1;
            Ok(())
        })?
        else {
            return Ok(None);
        };
        drop(insert);
        if let Some(db) = db {
            let mut query = db.prepare(if self.descending {
                "SELECT data FROM ordered ORDER BY k DESC NULLS LAST,url,rowid LIMIT ?1 OFFSET ?2"
            } else {
                "SELECT data FROM ordered ORDER BY k NULLS LAST,url,rowid LIMIT ?1 OFFSET ?2"
            })?;
            let mut rows = query.query([limit, offset])?;
            while let Some(row) = rows.next()? {
                let bytes = row.get_ref(0)?.as_str()?.as_bytes();
                std::io::Write::write_all(retained, bytes)?;
                selected.push(crate::engine::parse_preserved_row(bytes)?);
            }
        }
        let mut listing = json!({"total":total,"population":population,"measured":measured,"sources":sources,"scope":header["scope"],
            "coverage":header["coverage"],"invalidRows":header["invalidRows"]});
        listing["rows"] = Value::Array(selected);
        Ok(Some(listing))
    }

    #[cfg(test)]
    pub(crate) fn select<'row>(&self, inventory: &'row Value) -> Vec<&'row Value> {
        let selected = rows(&inventory["rows"])
            .iter()
            .filter(|row| self.matches(row));
        let Some(field) = self.sort else {
            return selected.collect();
        };
        let mut keyed: Vec<_> = selected.map(|row| (sort_key(row, field), row)).collect();
        keyed.sort_unstable_by(|(left, left_row), (right, right_row)| {
            let primary = match (left, right) {
                (Some(left), Some(right)) if self.descending => right.cmp(left),
                (Some(left), Some(right)) => left.cmp(right),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            primary.then_with(|| text(left_row, "url").cmp(text(right_row, "url")))
        });
        keyed.into_iter().map(|(_, row)| row).collect()
    }
}

const TEXT_STATES: &[&str] = &["present", "missing", "unmeasured"];

fn choice<'a>(name: &str, value: Option<&'a str>, allowed: &[&str]) -> Result<Option<&'a str>> {
    if value.is_some_and(|value| !allowed.contains(&value)) {
        bail!("{name} must be one of {}.", allowed.join(", "));
    }
    Ok(value)
}

fn query_count(name: &str, value: Option<&str>) -> Result<Option<u64>> {
    value
        .map(|value| {
            value
                .parse::<u64>()
                .ok()
                .filter(|value| *value <= 1_000_000)
                .ok_or_else(|| {
                    anyhow::anyhow!("{name} must be an integer between 0 and 1,000,000.")
                })
        })
        .transpose()
}

fn text_state(value: Option<&str>) -> &'static str {
    match value {
        Some(value) if !value.trim().is_empty() => "present",
        Some(_) => "missing",
        None => "unmeasured",
    }
}

// Saved JSON can encode an HTTP code as either 200 or 200.0.
pub(crate) fn recorded_status(value: &Value) -> Option<u16> {
    let code = value.as_f64()?;
    (code.fract() == 0. && (100.0..600.0).contains(&code)).then_some(code as u16)
}

pub(crate) fn status_class(status: Option<u16>) -> &'static str {
    match status {
        Some(100..=199) => "1xx",
        Some(200..=299) => "2xx",
        Some(300..=399) => "3xx",
        Some(400..=499) => "4xx",
        Some(500..=599) => "5xx",
        Some(0) | None => "none",
        _ => "",
    }
}

pub(crate) fn measurement(row: &Value) -> &str {
    row["measurement"].as_str().unwrap_or_else(|| {
        if recorded_status(&row["finalStatus"]).is_some()
            || recorded_status(&row["status"]).is_some()
        {
            "measured"
        } else if row["indexability"] == "robots-blocked" {
            "robots-blocked"
        } else if row["error"].is_string() {
            "fetch-failed"
        } else {
            "not-fetched"
        }
    })
}

enum SortKey {
    Number(f64),
    Text(String),
    Bool(bool),
}

impl SortKey {
    // SQLite orders integer, text and blob keys in that order. The signed
    // integer transform is the one used by f64::total_cmp, including -0.
    fn sqlite(self) -> rusqlite::types::Value {
        use rusqlite::types::Value;
        match self {
            Self::Number(n) => {
                let bits = n.to_bits() as i64;
                Value::Integer(bits ^ (((bits >> 63) as u64 >> 1) as i64))
            }
            Self::Text(text) => Value::Text(text),
            Self::Bool(flag) => Value::Blob(vec![u8::from(flag)]),
        }
    }

    #[cfg(test)]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use SortKey::{Bool, Number, Text};
        use std::cmp::Ordering::{Greater, Less};
        match (self, other) {
            (Number(a), Number(b)) => a.total_cmp(b),
            (Text(a), Text(b)) => a.cmp(b),
            (Bool(a), Bool(b)) => a.cmp(b),
            (Number(_), _) | (Text(_), Bool(_)) => Less,
            _ => Greater,
        }
    }
}

fn sort_key(row: &Value, field: &str) -> Option<SortKey> {
    if field == "measurement" {
        return Some(SortKey::Text(measurement(row).to_owned()));
    }
    if field == "customExtraction" {
        return row[field].as_array().map(|entries| {
            SortKey::Number(
                entries
                    .iter()
                    .filter(|entry| entry["status"] == "matched")
                    .count() as f64,
            )
        });
    }
    match &row[field] {
        Value::Number(number) => number.as_f64().map(SortKey::Number),
        Value::Bool(value) => Some(SortKey::Bool(*value)),
        Value::String(value) if !value.trim().is_empty() => {
            Some(SortKey::Text(if field == "url" {
                value.clone()
            } else {
                value.to_lowercase()
            }))
        }
        Value::Array(values) => Some(SortKey::Text(
            values
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
                .to_lowercase(),
        )),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) fn page(inventory: &Value, url: &str) -> Option<Value> {
    let row = rows(&inventory["rows"])
        .iter()
        .find(|row| row["url"] == url)?;
    let inlinks = rows(&inventory["links"])
        .iter()
        .filter(|link| link["external"] != true && link["targetUrl"] == url)
        .collect::<Vec<_>>();
    let outlinks = rows(&inventory["links"])
        .iter()
        .filter(|link| link["external"] != true && link["sourceUrl"] == url)
        .collect::<Vec<_>>();
    Some(json!({"row":inventory_row(row),"inlinks":inlinks,"outlinks":outlinks}))
}

pub(crate) fn detail_row(row: &Value) -> Value {
    let mut result = inventory_row(row);
    if let Some(topics) = row["analysisText"].get("topics") {
        result["topics"] = topics.clone();
    }
    result
}

pub(crate) fn inventory_row(row: &Value) -> Value {
    let mut result = row.clone();
    if let Some(fields) = result.as_object_mut() {
        fields.remove("analysisText");
        fields.insert("measurement".to_owned(), json!(measurement(row)));
    }
    result
}

pub(crate) fn inventory_listing_row(row: &Value) -> Value {
    let Some(entries) = row["customExtraction"].as_array() else {
        let mut item = inventory_row(row);
        if let Some(fields) = item.as_object_mut() {
            fields.remove("sitemapEvidence");
        }
        return item;
    };
    let mut fields: Map<_, _> = row
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| {
            !matches!(
                key.as_str(),
                "analysisText" | "customExtraction" | "sitemapEvidence"
            )
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let entries = entries
        .iter()
        .map(|entry| {
            let values = rows(&entry["values"]);
            let preview = values.first().and_then(Value::as_str).map(|value| {
                let mut chars = value.chars();
                let mut preview: String = chars.by_ref().take(150).collect();
                if chars.next().is_some() {
                    preview.push('…');
                }
                preview
            });
            json!({"name":entry["name"],"source":entry["source"],"status":entry["status"],
            "preview":preview,"matches":values.len(),"truncated":entry["truncated"] == true})
        })
        .collect();
    fields.insert("customExtraction".to_owned(), Value::Array(entries));
    fields.insert("measurement".to_owned(), json!(measurement(row)));
    Value::Object(fields)
}

pub(crate) fn extraction_entries(row: &Value) -> &[Value] {
    rows(&row["customExtraction"])
}

pub(crate) fn extraction_text(entry: &Value) -> Cow<'_, str> {
    match rows(&entry["values"]) {
        [] => "".into(),
        [value] if value.is_string() => value.as_str().unwrap_or_default().into(),
        _ => entry["values"].to_string().into(),
    }
}

const COLUMNS: [&str; 10] = [
    "url",
    "status",
    "finalUrl",
    "finalStatus",
    "canonical",
    "indexability",
    "sources",
    "depth",
    "inlinkCount",
    "orphanCandidate",
];

const SEO_COLUMNS: [&str; 19] = [
    "measurement",
    "title",
    "metaDescription",
    "h1",
    "h1Count",
    "wordCount",
    "contentType",
    "responseTimeMs",
    "redirectCount",
    "robotsDirectives",
    "canonicalState",
    "internalOutlinkCount",
    "externalOutlinkCount",
    "rendered",
    "lcpMs",
    "cls",
    "inpMs",
    "error",
    "linkCoverage",
];

pub(crate) fn columns(comprehensive: bool) -> impl Iterator<Item = &'static str> {
    COLUMNS
        .into_iter()
        .chain(comprehensive.then_some(SEO_COLUMNS).into_iter().flatten())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum InventoryExport {
    Urls,
    Inventory,
    BrokenInlinks,
}

/// Order on the original (unredacted) keys and retain only the requested
/// projection. Repeated scans do not reconstruct the selected population.
pub(crate) struct Selected {
    budget: crate::resource::MemoryBudget,
    db: rusqlite::Connection,
    order: &'static str,
    pub(crate) count: usize,
    pub(crate) extractions: bool,
}

impl Selected {
    pub(crate) fn new(
        query: &InventoryQuery<'_>,
        budget: crate::resource::MemoryBudget,
    ) -> Result<Self> {
        let db = crate::resource::scratch()?;
        db.execute_batch("CREATE TABLE selected(k,url TEXT,data TEXT)")?;
        let order = if query.sort.is_none() {
            "SELECT data FROM selected ORDER BY rowid"
        } else if query.descending {
            "SELECT data FROM selected ORDER BY k DESC NULLS LAST,url,rowid"
        } else {
            "SELECT data FROM selected ORDER BY k NULLS LAST,url,rowid"
        };
        Ok(Self {
            db,
            budget,
            order,
            count: 0,
            extractions: false,
        })
    }
    pub(crate) fn push(
        &mut self,
        query: &InventoryQuery<'_>,
        row: &Value,
        projected: &Value,
    ) -> Result<()> {
        let key = query
            .sort
            .and_then(|field| sort_key(row, field))
            .map(SortKey::sqlite);
        self.db
            .prepare_cached("INSERT INTO selected VALUES (?1,?2,?3)")?
            .execute(rusqlite::params![
                key,
                text(row, "url"),
                serde_json::to_string(projected)?
            ])?;
        self.count += 1;
        self.extractions |= !extraction_entries(projected).is_empty();
        Ok(())
    }
    pub(crate) fn visit(&self, mut visit: impl FnMut(usize, &Value) -> Result<()>) -> Result<()> {
        let mut query = self.db.prepare(self.order)?;
        let mut cursor = query.query([])?;
        let mut index = 0;
        let mut lease = self.budget.acquire("inventory export", 0)?;
        while let Some(record) = cursor.next()? {
            let raw = record.get_ref(0)?.as_str()?;
            lease.cover_json(raw.as_bytes())?;
            visit(index, &serde_json::from_str(raw)?)?;
            index += 1;
        }
        anyhow::ensure!(index == self.count, "Missing inventory export rows");
        Ok(())
    }
}

/// Spool only matching rows. Extraction columns come from the first
/// unfiltered observation, even when no row matches the export.
pub(crate) fn write_csv(
    inventory: &Source<'_>,
    selection: &InventoryQuery<'_>,
    export: InventoryExport,
    output: impl std::io::Write,
) -> Result<()> {
    let mut selected = Selected::new(selection, inventory.budget())?;
    selected.db.execute_batch(
        "CREATE TABLE broken(url TEXT PRIMARY KEY, status INTEGER, final_url TEXT) WITHOUT ROWID;",
    )?;
    let mut extraction_columns = Vec::new();
    inventory.visit("rows", |row| {
        if extraction_columns.is_empty() && export == InventoryExport::Inventory {
            extraction_columns.extend(extraction_entries(row).iter().map(|entry| {
                (
                    text(entry, "name").to_owned(),
                    text(entry, "source").to_owned(),
                )
            }));
        }
        if selection.matches(row) {
            let url = text(row, "url");
            if export == InventoryExport::BrokenInlinks {
                if let Some(status @ 400..=599) = recorded_status(&row["finalStatus"]) {
                    selected
                        .db
                        .prepare_cached("INSERT OR IGNORE INTO broken VALUES (?1,?2,?3)")?
                        .execute(rusqlite::params![url, status, text(row, "finalUrl")])?;
                }
            } else {
                selected.push(selection, row, row)?;
            }
        }
        Ok(())
    })?;
    write_csv_rows(inventory, &selected, export, &extraction_columns, output)
}

pub(crate) fn safe_cell(value: Cow<'_, str>) -> Cow<'_, str> {
    if value.starts_with(['\t', '\r', '\n'])
        || value
            .trim_start()
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
    {
        return format!("'{value}").into();
    }
    value
}

fn write_csv_rows(
    inventory: &Source<'_>,
    selected: &Selected,
    export: InventoryExport,
    extraction_columns: &[(String, String)],
    output: impl std::io::Write,
) -> Result<()> {
    fn bytes(value: Cow<'_, str>) -> Cow<'_, [u8]> {
        match value {
            Cow::Borrowed(value) => Cow::Borrowed(value.as_bytes()),
            Cow::Owned(value) => Cow::Owned(value.into_bytes()),
        }
    }

    fn field(value: &Value) -> String {
        let value = match value {
            Value::Null => String::new(),
            Value::String(value) => value.clone(),
            Value::Array(values) => values
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            _ => value.to_string(),
        };
        safe_cell(value.into()).into_owned()
    }
    let mut writer = csv::Writer::from_writer(output);
    if export == InventoryExport::BrokenInlinks {
        let columns = ["sourceUrl", "targetUrl", "anchor", "linkType"];
        writer.write_record(columns.into_iter().chain([
            "statusCode",
            "classification",
            "finalUrl",
        ]))?;
        let mut targets = selected
            .db
            .prepare("SELECT status,final_url FROM broken WHERE url=?1")?;
        inventory.visit("links", |link| {
            if link["external"] != true
                && let Some(row) = targets.query([text(link, "targetUrl")])?.next()?
            {
                let status: u16 = row.get(0)?;
                let final_url: String = row.get(1)?;
                writer.write_record(columns.map(|key| field(&link[key])).into_iter().chain([
                    status.to_string(),
                    crate::external::response_class(status).to_owned(),
                    safe_cell(final_url.into()).into_owned(),
                ]))?;
            }
            Ok(())
        })?;
    } else {
        let fields = || columns(export == InventoryExport::Inventory);
        let extraction_headers =
            extraction_columns
                .iter()
                .enumerate()
                .flat_map(|(index, (name, source))| {
                    let label = if extraction_columns
                        .iter()
                        .filter(|(n, s)| n == name && s == source)
                        .count()
                        > 1
                    {
                        format!("Extraction: {name} [{source}] (rule {})", index + 1)
                    } else {
                        format!("Extraction: {name} [{source}]")
                    };
                    ["status", "values", "limited"]
                        .map(|field| Cow::Owned(format!("{label} {field}")))
                });
        writer.write_record(
            fields()
                .map(Cow::Borrowed)
                .chain(extraction_headers)
                .map(bytes),
        )?;
        selected.visit(|_, row| {
            let base_fields = fields().map(|key| {
                if key == "measurement" {
                    field(&json!(measurement(row)))
                } else {
                    field(&row[key])
                }
            });
            let entries = extraction_entries(row);
            let extraction_fields =
                extraction_columns
                    .iter()
                    .enumerate()
                    .flat_map(|(index, (name, source))| {
                        let entry = entries
                            .get(index)
                            .filter(|entry| entry["name"] == *name && entry["source"] == *source);
                        let Some(entry) = entry else {
                            return [
                                Cow::Borrowed("unavailable"),
                                Cow::Borrowed(""),
                                Cow::Borrowed(""),
                            ];
                        };
                        [
                            safe_cell(text(entry, "status").into()),
                            safe_cell(extraction_text(entry)),
                            (if entry["truncated"] == true {
                                "yes"
                            } else {
                                ""
                            })
                            .into(),
                        ]
                    });
            writer.write_record(
                base_fields
                    .map(Cow::Owned)
                    .chain(extraction_fields)
                    .map(bytes),
            )?;
            Ok(())
        })?;
    }
    writer.flush()?;
    Ok(())
}

const COMPARED_PAGE_FIELDS: [&str; 13] = [
    "status",
    "finalStatus",
    "finalUrl",
    "canonical",
    "indexability",
    "title",
    "metaDescription",
    "h1",
    "h1Count",
    "depth",
    "linkDistance",
    "reachability",
    "internalOutlinkCount",
];

#[cfg(test)]
type InboundLink<'a> = (&'a str, &'a str, &'a str);

#[cfg(test)]
fn pages_by_url(inventory: &Value) -> BTreeMap<&str, &Value> {
    rows(&inventory["rows"])
        .iter()
        .map(|row| (text(row, "url"), row))
        .collect()
}

#[cfg(test)]
fn inbound_links(inventory: &Value) -> BTreeMap<&str, Vec<InboundLink<'_>>> {
    let mut by_target = BTreeMap::<_, Vec<_>>::new();
    for link in rows(&inventory["links"]) {
        by_target.entry(text(link, "targetUrl")).or_default().push((
            text(link, "sourceUrl"),
            text(link, "anchor"),
            text(link, "linkType"),
        ));
    }
    for links in by_target.values_mut() {
        links.sort_unstable();
        links.dedup();
    }
    by_target
}

#[cfg(test)]
pub(crate) fn comparison(before: &Value, after: &Value, prior_run: &Value, run: &Value) -> Value {
    let previous = pages_by_url(before);
    let current = pages_by_url(after);
    let old_inbound = inbound_links(before);
    let new_inbound = inbound_links(after);
    let added = current
        .keys()
        .filter(|url| !previous.contains_key(*url))
        .collect::<Vec<_>>();
    let removed = previous
        .keys()
        .filter(|url| !current.contains_key(*url))
        .collect::<Vec<_>>();
    let changed = current.iter().filter_map(|(url, now)| {
        let old = previous.get(url)?;
        let mut fields = serde_json::Map::new();
        for key in COMPARED_PAGE_FIELDS {
            if old[key] != now[key] {
                fields.insert(key.into(),json!({"before":old[key],"after":now[key]}));
            }
        }
        let a = old_inbound.get(url);
        let b = new_inbound.get(url);
        if a != b {
            let evidence = |links: Option<&Vec<InboundLink<'_>>>| {
                links.into_iter().flatten().map(|(source,anchor,kind)| json!({"sourceUrl":source,"anchor":anchor,"linkType":kind})).collect::<Vec<_>>()
            };
            fields.insert("inlinks".into(), json!({"before":evidence(a),"after":evidence(b)}));
        }
        (!fields.is_empty()).then(|| json!({"url":url,"fields":fields}))
    }).collect::<Vec<_>>();
    let settings = crate::storage::compare_run_profiles(prior_run, run);
    json!({"added":added,"removed":removed,"changed":changed,"scopeChanged":before["scope"]!=after["scope"],"settings":settings,
        "coverage":{"before":before["coverage"],"after":after["coverage"]}})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv(
        inventory: &Value,
        query: &InventoryQuery<'_>,
        export: InventoryExport,
    ) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        write_csv(
            &Source::borrowed(inventory).unwrap(),
            query,
            export,
            &mut out,
        )?;
        Ok(out)
    }

    #[test]
    fn link_regions_preserve_occurrences_and_filter_exports() -> Result<()> {
        let url = "https://example.test/a";
        let html = r#"<header><nav><a href="/b" rel="nofollow sponsored">Nav</a></nav></header>
            <main><a href="/b">Same</a><a href="/b">Same</a></main>
            <div role="contentinfo"><a href="/b">Footer</a></div>
            <a href="https://out.test/">Other</a>"#;
        let mut page = Context::from_html(url, html);
        page.rendered_html = Some(format!(
            r#"{}<main><a href="/b">Same</a><a href="/added">Only rendered</a>
            <a href="https://out.test/" rel="sponsored nofollow">Sponsor</a></main>"#,
            html.replace("nofollow sponsored", "SPONSORED  nofollow nofollow")
        ));
        let inventory = capture(
            &AuditOptions {
                url: url.into(),
                crawl: true,
                ..Default::default()
            },
            &[page],
            &[],
            &[json!({"url":url,"statusCode":200})],
            &json!({"pages":[{"url":url}]}),
            &json!({}),
        );
        let select = |scope: Option<&'static str>| {
            insights::Insights::build(
                Source::borrowed(&inventory).unwrap(),
                &InventoryQuery::parse(|_| None)?,
                &insights::Filters::parse("links", |key| match key {
                    "linkRegion" if scope.is_some() => Some("Main content"),
                    "linkScope" => scope,
                    _ => None,
                })?,
                |_| unreachable!(),
            )
        };
        let totals = select(None)?.page(0, 25)?;
        assert_eq!(inventory["rows"][0]["internalOutlinkCount"], 2);
        assert_eq!(totals["total"], 8);
        assert_eq!(
            totals["coverage"]["regions"],
            json!([
                ["internal", "Footer", 1, 1, 1, 0],
                ["internal", "Main content", 4, 2, 2, 2],
                ["internal", "Navigation", 1, 1, 1, 0],
                ["external", "Main content", 1, 1, 0, 1],
                ["external", "Other", 1, 1, 1, 0]
            ])
        );
        let external = select(Some("external"))?;
        let mut bytes = Vec::new();
        external.csv(&mut bytes)?;
        let csv = String::from_utf8(bytes)?;
        assert_eq!(csv.lines().count(), 2);
        assert!(csv.contains("sponsored nofollow,external,javascript,Main content"));
        Ok(())
    }

    #[test]
    fn page_inventory_reuses_collected_html_http_robots_and_lab_evidence() {
        let url = "https://example.test/a";
        let mut page = Context::from_html(
            url,
            &format!(
                r#"
            <title>  Persian  فارسی {}</title>
            <meta name="Description" content=" An&#10;example ">
            <link rel=canonical href="/a#top">
            <meta name=googlebot content="nofollow, max-snippet: 0 max-image-preview: large">
            <img src="/a.png?private=secret"><img alt=""><img alt="Cat"><img alt="" role="presentation">
            <svg><title>Icon</title></svg><main><h1>Heading</h1><h1>Another</h1><p>one two</p></main>
            <a href="/b?utm_source=a">One</a><a href="/b#heading">Two</a>
            <a href="/a#self">Self</a><a href="https://other.test">External</a>
            <a href="https://user:password@other.test/secret">Skip user info</a>
            <a href="mailto:test@example.test">Email</a>"#,
                "é".repeat(400)
            ),
        );
        page.headers
            .insert("content-type".into(), "Text/HTML; charset=utf-8".into());
        page.headers.insert(
            "x-robots-tag".into(),
            "otherbot: noindex, max-snippet: 50\nGooglebot: noarchive, unavailable_after: 2028-05-01T10:00:00Z".into(),
        );
        page.headers
            .insert("set-cookie".into(), "private=secret".into());
        page.cwv = Some(json!({"lcp":1250,"cls":0,"inp":12,"inpSynthetic":true}));
        page.crawl_rendered_links = Some(vec![crate::context::LinkInfo {
            href: "https://example.test/added".into(),
            text: "JS".into(),
            is_internal: true,
            is_no_follow: false,
            in_chrome: false,
        }]);
        let opts = AuditOptions {
            url: url.into(),
            crawl: true,
            ..Default::default()
        };
        let snapshot = json!({"pages":[{"url":url,"loadTime":0}],
            "_discoverySources":{"https://example.test/unfetched":["sitemap"]}});
        let inventory = capture(
            &opts,
            &[page],
            &[],
            &[json!({"url":url,"statusCode":200})],
            &snapshot,
            &json!({"discovery":{"javascript":{"enabled":true}}}),
        );
        let row = &inventory["rows"][0];
        assert_eq!(row["canonicalEvidence"]["sources"][0]["status"], 200);
        assert_eq!(row["contentStats"]["titles"], 1);
        assert_eq!(row["contentStats"]["images"], json!([1, 1, 1, 1]));
        assert_eq!(
            row["contentStats"]["imageExamples"][0]["url"],
            "https://example.test/a.png"
        );
        assert_eq!(
            row["contentStats"]["imageExamples"][0]["queryRedacted"],
            true
        );
        assert_eq!(row["title"].as_str().unwrap().chars().count(), 300);
        assert!(row["title"].as_str().unwrap().starts_with("Persian فارسی"));
        assert_eq!(row["metaDescription"], "An example");
        assert_eq!(row["h1"], "Heading");
        assert_eq!(row["h1Count"], 2);
        assert!(row["wordCount"].as_u64().unwrap() >= 4);
        assert_eq!(row["contentType"], "text/html");
        assert_eq!(row["canonicalState"], "self");
        assert_eq!(
            row["robotsDirectives"],
            json!([
                "max-image-preview:large",
                "max-snippet:0",
                "noarchive",
                "nofollow",
                "unavailable_after:2028-05-01T10:00:00+00:00"
            ])
        );
        assert_eq!(row["internalOutlinkCount"], 2);
        assert_eq!(row["externalOutlinkCount"], 1);
        assert_eq!(row["responseTimeMs"].as_f64(), Some(0.0));
        assert_eq!(row["redirectCount"], 0);
        assert_eq!(row["rendered"], true);
        assert_eq!(row["lcpMs"].as_f64(), Some(1250.0));
        assert_eq!(row["cls"].as_f64(), Some(0.0));
        assert!(row.get("inpMs").is_none());
        assert_eq!(row["syntheticInpMs"], 12.0);
        assert!(!inventory.to_string().contains("private=secret"));
        for key in ["statusClass", "indexability"] {
            let counts = inventory["coverage"][key].as_object().unwrap();
            let mut total = 0;
            for (bucket, count) in counts {
                let filter =
                    InventoryQuery::parse(|name| (name == key).then_some(bucket.as_str())).unwrap();
                let matched = filter.select(&inventory).len();
                assert_eq!(*count, matched);
                total += matched;
            }
            assert_eq!(total, inventory["rows"].as_array().unwrap().len());
        }
        let unfetched = &inventory["rows"][1];
        assert_eq!(unfetched["indexability"], "not-fetched");
        assert!(unfetched.get("title").is_none());
        assert!(unfetched.get("responseTimeMs").is_none());
    }

    #[test]
    fn historical_crawl_can_reuse_html_without_inventing_timing_or_non_html_metadata() {
        let url = "https://example.test/a";
        let pdf = "https://example.test/z.pdf";
        let historical = json!({"url":url,"pages":[
            {"url":url,"status":200,"html":"<html><body><p>one two</p></body></html>"},
            {"url":pdf,"status":200,"html":"<title>Not an HTML response</title>",
                "headers":{"content-type":"application/pdf"},"responseTime":18},
        ]});
        let (opts, collected) = crate::crawl_store::load_value(&historical).unwrap();
        let inventory = capture(
            &opts,
            &collected.pages,
            &[],
            &collected.page_records,
            &historical,
            &Value::Null,
        );
        let first = &inventory["rows"][0];
        assert_eq!(first["title"], "");
        assert_eq!(first["metaDescription"], "");
        assert_eq!(first["h1Count"], 0);
        assert_eq!(first["wordCount"], 2);
        assert_eq!(first["robotsDirectives"], json!([]));
        assert_eq!(first["canonicalState"], "missing");
        assert!(first.get("responseTimeMs").is_none());
        assert!(first.get("redirectCount").is_none());
        assert!(first.get("rendered").is_none());
        let second = &inventory["rows"][1];
        assert_eq!(second["contentType"], "application/pdf");
        assert_eq!(second["responseTimeMs"].as_f64(), Some(18.0));
        assert!(second.get("title").is_none());
        assert!(second.get("wordCount").is_none());
        assert!(second.get("canonicalState").is_none());
    }

    #[test]
    fn inventory_canonical_and_outlinks_use_the_observed_html_base() {
        let url = "https://example.test/a";
        let page = Context::from_html(
            url,
            r#"<base href="https://other.test/guides/">
            <link rel=canonical href="home"><a href="intro">Guide</a>
            <a href="https://example.test/page">Internal</a>"#,
        );
        let options = AuditOptions {
            url: url.into(),
            crawl: true,
            ..Default::default()
        };
        let inventory = capture(
            &options,
            &[page],
            &[],
            &[json!({"url":url,"statusCode":200})],
            &Value::Null,
            &Value::Null,
        );
        let row = &inventory["rows"][0];
        assert_eq!(row["canonical"], "https://other.test/guides/home");
        assert_eq!(row["canonicalState"], "other");
        assert_eq!(row["indexability"], "canonical-elsewhere");
        assert_eq!(row["internalOutlinkCount"], 1);
        assert_eq!(row["externalOutlinkCount"], 1);
        assert_eq!(rows(&inventory["links"]).len(), 2);
        assert_eq!(inventory["links"][0]["external"], true);
        assert_eq!(
            inventory["links"][0]["targetUrl"],
            "https://other.test/guides/intro"
        );
        assert_eq!(inventory["links"][1]["external"], false);
        assert_eq!(
            inventory["links"][1]["targetUrl"],
            "https://example.test/page"
        );
    }

    #[test]
    fn csv_urls_deduplicate_fragments_and_report_bad_rows() {
        let (urls, invalid) = parse_seeds(
            "Label,URL\r\n\"With a, comma\",https://example.com/page\r\nDuplicate,https://example.com/page#anchor\r\nBad,javascript:void(0)\r\nMissing,\r\n",
            true,
        ).unwrap();
        assert_eq!(urls, ["https://example.com/page"]);
        let numbers: Vec<_> = invalid
            .iter()
            .map(|row| row["row"].as_u64().unwrap())
            .collect();
        assert_eq!(numbers, [4, 5]);
    }

    #[test]
    fn pasted_urls_keep_order_and_remove_credentials_from_invalid_evidence() {
        let (urls, invalid) = parse_seeds(
            " https://example.com/b\nhttps://example.com/b#anchor\nhttps://example.com/a\nhttps://user:password@example.com/\n",
            false,
        ).unwrap();
        assert_eq!(urls, ["https://example.com/b", "https://example.com/a"]);
        assert_eq!(invalid[0]["row"], 4);
        assert_eq!(invalid[0]["value"], "https://example.com/");
    }

    #[test]
    fn custom_extraction_inventory_preview_is_bounded_and_csv_keeps_recorded_outcomes() {
        let url = "https://example.test/a";
        let long = "界".repeat(220);
        let row = json!({"url":url,"customExtraction":[
            {"name":"Offer","source":"original","status":"matched","values":["=SUM(1,2)"]},
            {"name":"Labels","source":"original","status":"matched","values":[long,"next\nline"],"truncated":true},
            {"name":"Rendered title","source":"rendered","status":"unavailable","values":[]},
        ]});
        let inventory = json!({"rows":[row]});
        let row = &inventory["rows"][0];
        let overview = inventory_listing_row(row);
        assert_eq!(
            overview["customExtraction"][1]["preview"],
            format!("{}…", "界".repeat(150))
        );
        assert_eq!(overview["customExtraction"][1]["matches"], 2);
        assert!(overview["customExtraction"][1]["values"].is_null());
        assert_eq!(
            page(&inventory, url).unwrap()["row"]["customExtraction"],
            row["customExtraction"]
        );

        let bytes = csv(
            &inventory,
            &InventoryQuery::parse(|_| None).unwrap(),
            InventoryExport::Inventory,
        )
        .unwrap();
        let mut reader = csv::Reader::from_reader(bytes.as_slice());
        let header = reader.headers().unwrap().clone();
        let record = reader.records().next().unwrap().unwrap();
        let column =
            |name| record[header.iter().position(|field| field == name).unwrap()].to_owned();
        assert_eq!(column("Extraction: Offer [original] values"), "'=SUM(1,2)");
        assert_eq!(column("Extraction: Labels [original] limited"), "yes");
        let values: Value =
            serde_json::from_str(&column("Extraction: Labels [original] values")).unwrap();
        assert_eq!(values, row["customExtraction"][1]["values"]);
        assert_eq!(
            column("Extraction: Rendered title [rendered] status"),
            "unavailable"
        );
        assert_eq!(
            csv(
                &inventory,
                &InventoryQuery::parse(|key| (key == "status").then_some("404")).unwrap(),
                InventoryExport::Inventory
            )
            .unwrap(),
            bytes.split_inclusive(|&byte| byte == b'\n').next().unwrap(),
        );
        assert!(
            !String::from_utf8(
                csv(
                    &inventory,
                    &InventoryQuery::parse(|_| None).unwrap(),
                    InventoryExport::Urls
                )
                .unwrap()
            )
            .unwrap()
            .contains("Extraction")
        );
    }

    #[test]
    fn broken_link_csv_preserves_quoted_unicode_and_defuses_formulas() {
        let source = "https://example.com/a";
        let target = "https://example.com/missing";
        let anchors = [
            "فارسی, \"نقل قول\"\nСтрока",
            "=SUM(1,2)",
            " +1",
            "-1",
            "@command",
            "\tplain",
        ];
        let inventory = json!({
            "rows":[{"url":target,"status":404,"finalStatus":404},{"url":"https://example.com/healthy","status":200,"finalStatus":200}],
            "links":anchors.map(|anchor| json!({"sourceUrl":source,"targetUrl":target,"anchor":anchor,"linkType":"follow"}))
        });
        let selected = InventoryQuery::parse(|key| (key == "status").then_some("404")).unwrap();
        assert_eq!(selected.select(&inventory).len(), 1);
        let bytes = csv(&inventory, &selected, InventoryExport::BrokenInlinks).unwrap();
        let mut reader = csv::Reader::from_reader(bytes.as_slice());
        let actual: Vec<_> = reader
            .records()
            .map(|row| row.unwrap().get(2).unwrap().to_owned())
            .collect();
        assert_eq!(
            actual,
            [
                anchors[0],
                "'=SUM(1,2)",
                "' +1",
                "'-1",
                "'@command",
                "'\tplain"
            ]
        );
    }

    #[test]
    fn link_error_csv_distinguishes_missing_from_unverified_destinations() {
        let statuses = [200, 400, 401, 403, 404, 405, 408, 410, 429, 500, 502, 503];
        let rows = statuses.map(|status| {
            json!({"url":format!("https://example.com/{status}"),"status":status,"finalStatus":status})
        });
        let links = rows.each_ref().map(|row| {
            json!({"sourceUrl":"https://example.com/","targetUrl":row["url"],"anchor":"Reference","linkType":"follow"})
        });
        let inventory = json!({"rows":rows,"links":links});
        let read_targets = |selected: InventoryQuery| {
            let bytes = csv(&inventory, &selected, InventoryExport::BrokenInlinks).unwrap();
            csv::Reader::from_reader(bytes.as_slice())
                .records()
                .map(|row| {
                    let row = row.unwrap();
                    assert_eq!(
                        &row[5],
                        crate::external::response_class(row[4].parse().unwrap())
                    );
                    row[1].to_owned()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            read_targets(InventoryQuery::parse(|_| None).unwrap()),
            statuses[1..]
                .iter()
                .map(|status| format!("https://example.com/{status}"))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            read_targets(InventoryQuery::parse(|key| (key == "status").then_some("410")).unwrap()),
            ["https://example.com/410"]
        );
    }

    #[test]
    fn inventory_combines_search_and_seo_filters_without_treating_unknown_fields_as_absent() {
        let inventory = json!({"rows":[
            {"url":"https://example.com/a","status":200,"title":"HÉLLO","metaDescription":"",
                "canonicalState":"self","contentType":"text/html","depth":1,"inlinkCount":4,"sources":["javascript"]},
            {"url":"https://example.com/b","status":200,"title":"héllo","metaDescription":"",
                "canonicalState":"other","contentType":"text/html","depth":1,"inlinkCount":5,"sources":["javascript"]},
            {"url":"https://example.com/c","status":200,"title":"héllo","depth":2,"inlinkCount":5,"sources":["sitemap"]},
            {"url":"https://example.com/d","title":"","measurement":"filtered"},
        ]});
        let select = |parameters: &[(&str, &str)]| {
            InventoryQuery::parse(|key| {
                parameters
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| *value)
            })
            .unwrap()
            .select(&inventory)
            .into_iter()
            .map(|row| text(row, "url"))
            .collect::<Vec<_>>()
        };
        assert_eq!(
            select(&[
                ("q", "  héllO  "),
                ("statusClass", "2xx"),
                ("descriptionState", "missing"),
                ("canonicalState", "self"),
                ("source", "javascript"),
                ("contentType", "HTML"),
                ("maxDepth", "2"),
                ("minInlinks", "1"),
                ("measurement", "measured")
            ]),
            ["https://example.com/a"]
        );
        assert_eq!(
            select(&[("descriptionState", "unmeasured")]),
            ["https://example.com/c", "https://example.com/d"]
        );
        assert_eq!(
            select(&[("measurement", "unmeasured")]),
            ["https://example.com/d"]
        );
        assert_eq!(
            select(&[("statusClass", "none"), ("titleState", "missing")]),
            ["https://example.com/d"]
        );
        let oversized = "é".repeat(301);
        assert!(InventoryQuery::parse(|key| (key == "q").then_some(&oversized)).is_err());
        assert!(InventoryQuery::parse(|key| (key == "sort").then_some("invalidColumn")).is_err());
        assert!(InventoryQuery::parse(|key| (key == "maxDepth").then_some("-1")).is_err());
        assert!(InventoryQuery::parse(|key| (key == "titleState").then_some("empty")).is_err());
    }

    #[test]
    fn inventory_sort_is_numeric_with_nulls_last_and_csv_keeps_the_filtered_order() {
        let inventory = json!({"rows":[
            {"url":"https://example.com/c","title":"=SUM(1,2)","wordCount":10},
            {"url":"https://example.com/d","title":"Not measured"},
            {"url":"https://example.com/a","wordCount":10},
            {"url":"https://example.com/b","wordCount":2},
        ]});
        let sort = |order| {
            InventoryQuery::parse(|key| match key {
                "sort" => Some("wordCount"),
                "order" => Some(order),
                _ => None,
            })
            .unwrap()
        };
        let paths = |rows: Vec<&Value>| {
            rows.into_iter()
                .map(|row| text(row, "url").chars().last().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(paths(sort("asc").select(&inventory)), ['b', 'a', 'c', 'd']);
        assert_eq!(paths(sort("desc").select(&inventory)), ['a', 'c', 'b', 'd']);
        let bytes = csv(&inventory, &sort("desc"), InventoryExport::Inventory).unwrap();
        let mut reader = csv::Reader::from_reader(bytes.as_slice());
        let title = reader
            .headers()
            .unwrap()
            .iter()
            .position(|key| key == "title")
            .unwrap();
        let records = reader.records().collect::<csv::Result<Vec<_>>>().unwrap();
        assert_eq!(records[1].get(title), Some("'=SUM(1,2)"));
        assert_eq!(
            records
                .iter()
                .map(|r| r[0].chars().last().unwrap())
                .collect::<Vec<_>>(),
            ['a', 'c', 'b', 'd']
        );
        let bytes = csv(&inventory, &sort("desc"), InventoryExport::Urls).unwrap();
        let mut reader = csv::Reader::from_reader(bytes.as_slice());
        assert_eq!(
            reader.headers().unwrap().iter().collect::<Vec<_>>(),
            COLUMNS
        );
    }

    #[test]
    fn comparison_reports_canonical_status_indexability_and_changed_inbound_edges() {
        let a = "https://example.com/a";
        let b = "https://example.com/b";
        let before = json!({"rows":[{"url":a,"status":404,"finalStatus":404,"canonical":null,"indexability":"http-status"},{"url":b}],
            "links":[{"sourceUrl":b,"targetUrl":a,"anchor":"Open","linkType":"nofollow"}],
            "scope":{"mode":"linked"}});
        let after = json!({"rows":[{"url":a,"status":200,"finalStatus":200,"canonical":b,"indexability":"canonical-elsewhere"}],
            "links":[],"scope":{"mode":"list","seeds":[a]}});
        let report = comparison(
            &before,
            &after,
            &json!({"maxPages":2}),
            &json!({"maxPages":1}),
        );
        assert_eq!(report["scopeChanged"], true);
        assert_eq!(report["removed"], json!([b]));
        assert_eq!(
            report["changed"][0]["fields"]["status"],
            json!({"before":404,"after":200})
        );
        assert_eq!(report["changed"][0]["fields"]["canonical"]["after"], b);
        assert_eq!(
            report["changed"][0]["fields"]["indexability"]["after"],
            "canonical-elsewhere"
        );
        assert_eq!(
            report["changed"][0]["fields"]["inlinks"]["before"][0]["sourceUrl"],
            b
        );
        assert_eq!(
            report["changed"][0]["fields"]["inlinks"]["after"],
            json!([])
        );
        assert_eq!(report["settings"][0]["option"], "page limit");
    }
}
#[test]
fn inventory_status_filters_match_recorded_http_codes() {
    let query = InventoryQuery::parse(|key| match key {
        "status" => Some("200"),
        "statusClass" => Some("2xx"),
        "measurement" => Some("measured"),
        _ => None,
    })
    .unwrap();
    for code in [json!(200), json!(200.0)] {
        assert!(query.matches(&json!({"status":code})));
    }
    for code in [json!(200.1), json!(0), json!(600), Value::Null] {
        assert!(recorded_status(&code).is_none());
    }
}

#[test]
fn inventory_measurement_matches_filters_and_details_for_legacy_rows() {
    let inventory = json!({"rows":[
        {"url":"https://example.com/ok","status":200},
        {"url":"https://example.com/blocked","indexability":"robots-blocked"},
        {"url":"https://example.com/error","status":0,"error":"Fetch failed"},
        {"url":"https://example.com/queued"}
    ]});
    for (path, state) in [
        ("ok", "measured"),
        ("blocked", "robots-blocked"),
        ("error", "fetch-failed"),
        ("queued", "not-fetched"),
    ] {
        let selected = InventoryQuery::parse(|key| (key == "measurement").then_some(state))
            .unwrap()
            .select(&inventory);
        assert_eq!(selected.len(), 1);
        let url = format!("https://example.com/{path}");
        assert_eq!(inventory_row(selected[0])["url"], url);
        assert_eq!(inventory_row(selected[0])["measurement"], state);
        assert_eq!(page(&inventory, &url).unwrap()["row"]["measurement"], state);
    }
}

#[test]
fn excluded_html_can_expose_metadata_without_claiming_unrecorded_links() {
    let entry = Context::from_html("https://example.com/", "<title>Entry</title>");
    let excluded = Context::from_html(
        "https://example.com/missing",
        "<title>Error document</title><a href='/elsewhere'>Recovery link</a>",
    );
    let opts = AuditOptions {
        url: entry.url.to_string(),
        ..Default::default()
    };
    let inventory = capture(
        &opts,
        &[entry],
        &[excluded],
        &[json!({"url":"https://example.com/missing","statusCode":404})],
        &json!({}),
        &json!({"measured":1}),
    );
    let detail = page(&inventory, "https://example.com/missing").unwrap();
    assert_eq!(detail["row"]["title"], "Error document");
    assert!(detail["row"].get("internalOutlinkCount").is_none());
    assert_eq!(detail["outlinks"], json!([]));
}
