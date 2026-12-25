//! Upstream StoredCrawl snapshots, with additive native measurement evidence.
use crate::crawl_inventory::{DEPTH, FIRST, Inventory, MEASUREMENT, OBSERVATION, SOURCES, Section};
use crate::resource::{
    MemoryBudget,
    json::{Record, checked_input},
};
use crate::{
    context::{Context, FetchedPage, Fetcher, validate_url},
    engine::{self, AuditOptions, Collected},
    storage,
};
use anyhow::{Context as _, Result, bail};
use serde::{
    Deserialize, Serialize, Serializer,
    de::{IgnoredAny, MapAccess, Visitor},
    ser::{Error as _, SerializeMap, SerializeSeq},
};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};
#[path = "crawl_journal.rs"]
mod journal;
pub use journal::CrawlJournal;
pub(crate) use journal::{MobileSlots, RETRY_SCHEMA};

fn directories() -> Vec<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    [cwd.join(".sonjoo"), storage::home()]
        .into_iter()
        .map(|root| root.join("crawls"))
        .collect()
}
pub(crate) fn valid_id(id: &str) -> bool {
    regex::Regex::new(r"^\d{4}-\d{2}-\d{2}-[a-z0-9]{1,12}$")
        .unwrap()
        .is_match(id)
}
pub fn save(
    opts: &AuditOptions,
    collected: &Collected,
    output: Option<&Path>,
) -> Result<(String, PathBuf)> {
    save_with_config(opts, collected, &json!({}), output)
}
pub fn save_with_config(
    opts: &AuditOptions,
    collected: &Collected,
    config: &Value,
    output: Option<&Path>,
) -> Result<(String, PathBuf)> {
    let id = storage::id();
    let path = write_snapshot(&id, opts, collected, config, output, None)?;
    Ok((id, path))
}

pub fn save_journal_snapshot(
    journal: &CrawlJournal,
    opts: &AuditOptions,
    collected: &Collected,
    config: &Value,
    output: Option<&Path>,
) -> Result<PathBuf> {
    write_snapshot(journal.id(), opts, collected, config, output, Some(journal))
}

pub fn save_streamed_journal_snapshot(
    journal: &CrawlJournal,
    opts: &AuditOptions,
    mut run: engine::JournalCollection,
    config: &Value,
    output: Option<&Path>,
) -> Result<PathBuf> {
    let collected = &mut run.collected;
    let mut snapshot = collected
        .crawl_snapshot
        .take()
        .context("Crawl did not return snapshot metadata")?;
    snapshot["id"] = json!(journal.id());
    snapshot["project"] = json!(project_name(config));
    snapshot["config"] = config.clone();
    snapshot["nativeOptions"] = json!(opts);
    snapshot["attempted"] = json!(collected.attempted);
    snapshot["failed"] = json!(collected.failures);
    snapshot["crawlReport"] = std::mem::take(&mut collected.crawl_report);
    snapshot["pageRecords"] = Value::Null;
    snapshot
        .as_object_mut()
        .unwrap()
        .shift_remove("_frontierPending");
    if run.pages.entry_included() {
        snapshot["robotsTxtContent"] = run.robots_txt.take().map_or(Value::Null, Value::String);
        snapshot["sitemapUrls"] = json!([]);
    }

    struct Pages<'a>(
        &'a CrawlJournal,
        RefCell<&'a mut crate::crawler::JournalPages>,
        &'a Inventory,
    );
    impl Serialize for Pages<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            let mut pages = self.1.borrow_mut();
            let mut rows = serializer.serialize_seq(Some(pages.len()))?;
            let budget = pages.budget.clone();
            self.0
                .visit_pages_in(&budget, |page| {
                    if let Some(page) = pages.snapshot_page(self.2, page)? {
                        rows.serialize_element(&page)
                            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
                    }
                    Ok(())
                })
                .map_err(S::Error::custom)?;
            pages.finish().map_err(S::Error::custom)?;
            rows.end()
        }
    }
    struct Snapshot<'a>(&'a Value, Pages<'a>, Option<&'a crate::sitemap::Rows>);
    impl Serialize for Snapshot<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            let fields = self
                .0
                .as_object()
                .ok_or_else(|| S::Error::custom("Invalid snapshot metadata"))?;
            let mut map = serializer.serialize_map(Some(fields.len()))?;
            for (key, value) in fields {
                if let ("sitemapUrls", Some(rows)) = (key.as_str(), self.2) {
                    map.serialize_entry(key, rows)?;
                } else if key == "pages" {
                    map.serialize_entry(key, &self.1)?;
                } else if matches!(
                    key.as_str(),
                    "pageRecords" | "_frontier" | DEPTH | SOURCES | FIRST | MEASUREMENT
                ) {
                    map.serialize_entry(key, &Section(self.1.2, key))?;
                } else {
                    map.serialize_entry(key, value)?;
                }
            }
            map.end()
        }
    }

    publish_snapshot(
        journal.id(),
        output,
        Some(journal),
        &Snapshot(
            &snapshot,
            Pages(journal, RefCell::new(&mut run.pages), &run.inventory),
            run.sitemap_urls.as_deref(),
        ),
    )
}

fn project_name(config: &Value) -> &str {
    config["project"]["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("default")
}

fn write_snapshot(
    id: &str,
    opts: &AuditOptions,
    collected: &Collected,
    config: &Value,
    output: Option<&Path>,
    journal: Option<&CrawlJournal>,
) -> Result<PathBuf> {
    let project = project_name(config);
    let value = if let Some(snapshot) = &collected.crawl_snapshot {
        let mut value = snapshot.clone();
        value["id"] = json!(id);
        value["project"] = json!(project);
        value["config"] = config.clone();
        value["nativeOptions"] = json!(opts);
        value["attempted"] = json!(collected.attempted);
        value["failed"] = json!(collected.failures);
        value["crawlReport"] = collected.crawl_report.clone();
        value["pageRecords"] = json!(collected.page_records);
        if let Some(entry) = collected
            .pages
            .iter()
            .find(|page| page.url.as_str() == page.normalize_site_url(&opts.url))
        {
            value["robotsTxtContent"] = json!(entry.robots_txt);
            value["sitemapUrls"] = json!(entry.sitemap_urls);
        }
        value
    } else {
        // Journal snapshots already hold a compact copy of the pages and shared sitemap.
        let pages=collected.pages.iter().map(|c|{let mut headers=c.headers.clone();headers.retain(|k,_|!["set-cookie","cookie","authorization","proxy-authorization"].contains(&k.to_ascii_lowercase().as_str()));let mut p=json!({"url":c.url,"html":c.html,"headers":headers,"status":c.status,"depth":if c.url.as_str()==opts.url{0}else{1},"loadTime":c.response_time_ms,"cookies":c.cookies,"privateResponse":c.private_response(),"redirectChain":c.redirect_chain,"robotsTxtContent":c.robots_txt,"sitemapContent":c.sitemap_content,"sitemapUrls":c.sitemap_urls,"sitemapEntries":c.sitemap_entries,"sitemapDocuments":c.sitemap_documents});for(k,v)in[("cwv",c.cwv.clone()),("renderedHtml",c.rendered_html.clone().map(Value::String)),("mobileHtml",c.mobile_html.clone().map(Value::String)),("renderDiagnostics",c.render_diagnostics.clone()),("probes",c.probes.clone()),("assets",c.assets.clone().map(|a|json!(a))),("coverage",c.coverage.clone())]{if let Some(v)=v{p[k]=v;}}p}).collect::<Vec<_>>();
        json!({"id":id,"url":opts.url,"project":project,"timestamp":engine::now(),"config":config,"pages":pages,"stats":{"totalPages":collected.pages.len(),"duration":collected.pages.iter().map(|p|p.response_time_ms).sum::<f64>(),"errorCount":collected.failures},"nativeOptions":opts,"attempted":collected.attempted,"failed":collected.failures,"crawlReport":collected.crawl_report})
    };
    publish_snapshot(id, output, journal, &value)
}

fn publish_snapshot(
    id: &str,
    output: Option<&Path>,
    journal: Option<&CrawlJournal>,
    value: &impl Serialize,
) -> Result<PathBuf> {
    let base = match output {
        Some(path) => path.to_path_buf(),
        None => std::env::current_dir()?,
    };
    let dir = base.join(".sonjoo/crawls");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.json"));
    let mut temporary = match journal {
        Some(journal) => journal.stage_snapshot(&dir)?,
        None => tempfile::NamedTempFile::new_in(&dir)?,
    };
    {
        let mut writer = BufWriter::with_capacity(64 * 1024, temporary.as_file_mut());
        serde_json::to_writer_pretty(&mut writer, value)?;
        writer.flush()?;
    }
    temporary.as_file().sync_all()?;
    temporary.persist(&path).map_err(|error| error.error)?;
    // Sync the directory entry after the atomic rename.
    #[cfg(unix)]
    std::fs::File::open(&dir)?.sync_all()?;
    Ok(path)
}
pub fn find_snapshot(id: Option<&str>) -> Result<PathBuf> {
    select_snapshot(id, &MemoryBudget::reader())
}

fn select_snapshot(id: Option<&str>, budget: &MemoryBudget) -> Result<PathBuf> {
    if let Some(id) = id {
        if !valid_id(id) {
            bail!("Malformed crawl id")
        }
        for dir in directories() {
            let p = dir.join(format!("{id}.json"));
            if p.is_file() {
                return Ok(p);
            }
        }
        bail!("Crawl not found: {id}")
    }
    let mut latest: Option<(String, PathBuf)> = None;
    for dir in directories() {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let p = entry.path();
                if p.extension().is_some_and(|e| e == "json") {
                    let timestamp = match snapshot_timestamp(&p, budget) {
                        Ok(timestamp) => timestamp,
                        Err(error) if error.to_string().contains("resource-exhausted:") => {
                            return Err(error);
                        }
                        Err(_) => String::new(),
                    };
                    // Preserve the last entry on ties, as with a stable sort.
                    if latest.as_ref().is_none_or(|(time, _)| timestamp >= *time) {
                        latest = Some((timestamp, p));
                    }
                }
            }
        }
    }
    latest.map(|(_, path)| path).context("No stored crawls")
}

fn snapshot_timestamp(path: &Path, budget: &MemoryBudget) -> Result<String> {
    struct Timestamp(Record);
    impl<'de> Visitor<'de> for Timestamp {
        type Value = String;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a crawl snapshot")
        }

        fn visit_map<A: MapAccess<'de>>(
            mut self,
            mut map: A,
        ) -> std::result::Result<String, A::Error> {
            let mut timestamp = Value::Null;
            while let Some(key) = map.next_key::<String>()? {
                if key == "timestamp" {
                    timestamp = map.next_value_seed(&mut self.0)?;
                } else {
                    map.next_value::<DiscardJson>()?;
                }
            }
            Ok(timestamp.as_str().unwrap_or_default().into())
        }
    }

    let reader = checked_input(std::fs::File::open(path)?, Record::for_run(budget));
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    let timestamp = serde::Deserializer::deserialize_map(
        &mut deserializer,
        Timestamp(Record::for_run(budget)),
    )?;
    deserializer.end()?;
    Ok(timestamp)
}

/// Consume an ordinary JSON value with the same nesting and number checks as
/// `Value`, without allocating arrays or objects.
pub(crate) struct DiscardJson(Option<bool>);

impl<'de> Deserialize<'de> for DiscardJson {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(Self(None))
    }
}

impl<'de> Visitor<'de> for DiscardJson {
    type Value = Self;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut values: A,
    ) -> std::result::Result<Self, A::Error> {
        let nonempty = values.next_element::<Self>()?.is_some();
        if nonempty {
            while values.next_element::<Self>()?.is_some() {}
        }
        Ok(Self(Some(nonempty)))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> std::result::Result<Self, A::Error> {
        while fields.next_entry::<Self, Self>()?.is_some() {}
        Ok(self)
    }
}
pub fn load(id: Option<&str>) -> Result<(AuditOptions, Collected)> {
    let path = find_snapshot(id)?;
    let mut charge = crate::resource::OwnedDocument::default();
    let snapshot = charge.decode(&mut std::fs::File::open(path)?)?;
    load_snapshot(Cow::Owned(snapshot))
}
pub fn load_value(v: &Value) -> Result<(AuditOptions, Collected)> {
    load_snapshot(Cow::Borrowed(v))
}
fn load_snapshot(v: Cow<'_, Value>) -> Result<(AuditOptions, Collected)> {
    let budget = MemoryBudget::reader();
    let opts = stored_options(&v, v["pages"].as_array().map(Vec::len))?;
    let target = validate_url(&opts.url)?;
    let fetcher = Fetcher::new(&target, opts.timeout);
    let filters = v["config"]
        .get("crawler")
        .map(crate::url_filter::UrlFilterOptions::from_crawler_config)
        .unwrap_or_default();
    let sitemap_urls = std::sync::Arc::new(serde_json::from_value::<Vec<String>>(
        v.get("sitemapUrls").cloned().unwrap_or_else(|| json!([])),
    )?);
    let mut pages = Vec::new();
    for p in v["pages"]
        .as_array()
        .context("Stored crawl is missing pages")?
    {
        pages.push(stored_context(
            p,
            &v,
            &fetcher,
            &filters,
            &sitemap_urls,
            &budget,
        )?);
    }
    let attempted = v["attempted"].as_u64().unwrap_or(pages.len() as u64) as usize;
    let failures = v["failed"]
        .as_u64()
        .or_else(|| v["stats"]["errorCount"].as_u64())
        .unwrap_or(0) as usize;
    let records = v["pageRecords"].as_array().cloned().unwrap_or_else(|| {
        v["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                let mut p = p.clone();
                p["statusCode"] = p
                    .get("statusCode")
                    .or_else(|| p.get("status"))
                    .cloned()
                    .unwrap_or(json!(200));
                p
            })
            .collect()
    });
    Ok((
        opts,
        Collected {
            pages,
            attempted,
            failures,
            page_records: records,
            crawl_report: v.get("crawlReport").cloned().unwrap_or_else(|| json!({})),
            crawl_snapshot: Some(v.into_owned()),
        },
    ))
}
fn stored_options(v: &Value, page_count: Option<usize>) -> Result<AuditOptions> {
    let mut opts = if let Some(opts) = v.get("nativeOptions").or_else(|| v.get("options")) {
        serde_json::from_value::<AuditOptions>(opts.clone())?
    } else {
        AuditOptions {
            url: v["url"]
                .as_str()
                .or_else(|| v["startUrl"].as_str())
                .context("Stored crawl URL is missing")?
                .into(),
            crawl: true,
            max_pages: page_count
                .unwrap_or(crate::config::DEFAULT_AUDIT_MAX_PAGES)
                .max(1),
            measure_cwv: false,
            ..Default::default()
        }
    };
    opts.crawl = true;
    Ok(opts)
}

pub(crate) fn stored_links(page: &Value) -> Result<Option<Vec<crate::context::LinkInfo>>> {
    page.get("crawlRenderedLinks")
        .map(Vec::deserialize)
        .transpose()
        .context("Invalid stored crawlRenderedLinks evidence")
}

/// Account for the retained copy before cloning fields out of a decoded row.
/// The reader separately owns the source row until its callback finishes.
pub(crate) fn reserve_restored_page(
    page: &Value,
    url: &url::Url,
    budget: &MemoryBudget,
) -> Result<crate::resource::Reservation> {
    let chain = page["redirectChain"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let base = crate::context::final_response_url(url, chain);
    let parser = crate::resource::html_cost(page["html"].as_str().unwrap_or(""), base.as_str())?;
    let mut lease = budget.acquire("restored HTML", parser)?;
    let mut cost = crate::resource::JsonCost::default();
    for (field, value) in page.as_object().context("Expected stored page object")? {
        // Raw and rendered markup have their own parser reservations.
        if !matches!(field.as_str(), "html" | "renderedHtml") {
            serde_json::to_writer(&mut cost, value)?;
        }
    }
    lease.grow("restored evidence", cost.bytes)?;
    Ok(lease)
}

fn stored_context(
    p: &Value,
    v: &Value,
    fetcher: &Fetcher,
    filters: &crate::url_filter::UrlFilterOptions,
    sitemap_urls: &std::sync::Arc<Vec<String>>,
    budget: &MemoryBudget,
) -> Result<Context> {
    let url = validate_url(p["url"].as_str().context("Stored page URL is missing")?)?;
    let lease = reserve_restored_page(p, &url, budget)?;
    let html = p["html"]
        .as_str()
        .context("Stored page HTML is missing")?
        .to_owned();
    let headers: HashMap<String, String> =
        serde_json::from_value(p.get("headers").cloned().unwrap_or_else(|| json!({})))?;
    let fetched = FetchedPage {
        url,
        bytes: Vec::new(),
        html,
        headers,
        status: p["status"]
            .as_u64()
            .or_else(|| p["statusCode"].as_u64())
            .unwrap_or(200) as u16,
        response_time_ms: p["loadTime"]
            .as_f64()
            .or_else(|| p["responseTime"].as_f64())
            .unwrap_or(0.),
        redirect_chain: p["redirectChain"].as_array().cloned().unwrap_or_default(),
    };
    let mut c = Context::from_page(fetched, fetcher.clone());
    c.capture_lease = Some(lease);
    if let Some(rendered) = p["renderedHtml"].as_str() {
        c.admit_rendered_document(rendered)?;
    }
    c.url_filter_options = filters.clone();
    c.cookies = p["cookies"].as_array().cloned();
    c.restore_privacy(p);
    c.robots_txt = p["robotsTxtContent"]
        .as_str()
        .or_else(|| v["robotsTxtContent"].as_str())
        .map(str::to_owned);
    c.robots_response_status = p["robotsTxtStatus"]
        .as_u64()
        .and_then(|status| u16::try_from(status).ok());
    c.sitemap_content = p["sitemapContent"].as_str().map(std::sync::Arc::from);
    c.sitemap_urls = if let Some(urls) = p.get("sitemapUrls") {
        serde_json::from_value(urls.clone())?
    } else {
        sitemap_urls.clone()
    };
    c.sitemap_entries = p["sitemapEntries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into();
    c.sitemap_documents = p["sitemapDocuments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into();
    c.cwv = p.get("cwv").cloned();
    c.crawl_rendered_links = stored_links(p)?;
    c.rendered_html = p["renderedHtml"].as_str().map(str::to_owned);
    c.mobile_html = p["mobileHtml"].as_str().map(str::to_owned);
    c.render_diagnostics = p.get("renderDiagnostics").cloned();
    c.probes = p.get("probes").cloned();
    c.assets = p["assets"].as_array().cloned();
    c.coverage = p.get("coverage").cloned();
    c.now = v["timestamp"]
        .as_str()
        .and_then(crate::engine::timestamp_millis);
    Ok(c)
}

pub struct StoredCrawl {
    id: String,
    collected: engine::pipeline::SpoolCollected,
}

impl StoredCrawl {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn page_count(&self) -> usize {
        self.collected.page_count()
    }

    pub fn page_at(&self, ordinal: usize) -> Result<crate::context::Context> {
        self.collected.page_at(ordinal)
    }

    pub fn visit_records(&self, visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        self.collected.visit_records(visit)
    }

    pub fn analyze(
        self,
        opts: &AuditOptions,
        config: &Value,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        progress: impl FnMut(Value),
    ) -> Result<engine::SpooledAudit> {
        engine::analyze_spooled_contexts(opts, config, self.collected, cancel, progress)
    }
}

/// Verify and read the header before processing pages. Historical snapshots may
/// put their run options and shared sitemap/robots fields after the pages array.
pub fn load_spooled(id: Option<&str>) -> Result<(AuditOptions, StoredCrawl)> {
    load_spooled_with_config(id, &Value::Null)
}

/// Apply the analysis budget before the first stored page is decoded.
pub fn load_spooled_with_config(
    id: Option<&str>,
    config: &Value,
) -> Result<(AuditOptions, StoredCrawl)> {
    let budget = MemoryBudget::new(false, crate::config::crawl_memory_budget(config)?)?;
    load_spooled_path(&select_snapshot(id, &budget)?, budget)
}

fn load_spooled_path(path: &Path, budget: MemoryBudget) -> Result<(AuditOptions, StoredCrawl)> {
    use serde::de::DeserializeSeed as _;
    use std::io::{BufReader, Seek};

    let mut reader = BufReader::new(std::fs::File::open(path)?);
    let mut records = Inventory::new()?;
    let mut header = SnapshotReader {
        metadata: Record::for_run(&budget),
        budget: &budget,
        index: Some(&mut records),
        fields: serde_json::Map::new(),
        page_array: 0,
        sitemap: None,
        pages: None,
    };
    {
        let mut deserializer = serde_json::Deserializer::from_reader(checked_input(
            &mut reader,
            Record::for_run(&budget),
        ));
        header.deserialize(&mut deserializer)?;
        deserializer.end()?;
    }
    if header.page_array == 0 {
        bail!("Stored crawl is missing pages");
    }
    let page_array = header.page_array;
    let use_page_records = header.fields.remove("pageRecords").is_none();
    let snapshot = Value::Object(header.fields);
    let mut opts = stored_options(&snapshot, None)?;
    let target = validate_url(&opts.url)?;
    let fetcher = Fetcher::new(&target, opts.timeout);
    let filters = snapshot["config"]
        .get("crawler")
        .map(crate::url_filter::UrlFilterOptions::from_crawler_config)
        .unwrap_or_default();
    let sitemap_urls = std::sync::Arc::new(Vec::new());
    let shared_sitemap = header.sitemap.map(std::sync::Arc::new);
    if let Some(rows) = &shared_sitemap {
        rows.index_urls(&filters)?;
    }
    let shared_robots: Option<std::sync::Arc<str>> =
        snapshot["robotsTxtContent"].as_str().map(Into::into);
    let mut pages = engine::pipeline::PageSpool::new()?;
    pages.budget = budget.clone();
    pages.snapshot_charge = header.metadata;
    pages.shared_urls = Some(sitemap_urls.clone());
    pages.shared_sitemap = shared_sitemap;
    pages.shared_robots = shared_robots;
    reader.rewind()?;
    {
        let mut consume_page = |page: Value| -> Result<()> {
            let mut context =
                stored_context(&page, &snapshot, &fetcher, &filters, &sitemap_urls, &budget)?;
            if !page["robotsTxtContent"].is_string() {
                context.robots_txt = None;
            }
            pages.append(context)?;
            let mut observed = json!({"url": page["url"]});
            for key in ["loadTime", "responseTime", "redirectChain"] {
                if let Some(value) = page.get(key) {
                    observed[key] = value.clone();
                }
            }
            if page["headers"].is_object() {
                observed["headers"] = json!({});
            }
            if let Some(url) = page["url"].as_str() {
                records.set(OBSERVATION, url, &observed)?;
            }
            if use_page_records {
                let mut record = json!({"statusCode": page.get("statusCode").or_else(|| page.get("status")).cloned().unwrap_or(json!(200))});
                for key in [
                    "url",
                    "depth",
                    "blocked",
                    "error",
                    "redirectChain",
                    "redirectLoop",
                    "discoverySources",
                    "finalUrl",
                ] {
                    if let Some(value) = page.get(key) {
                        record[key] = value.clone();
                    }
                }
                records.append(&record)?;
            }
            Ok(())
        };
        let mut read_pages = SnapshotReader {
            metadata: Record::default(),
            budget: &budget,
            index: None,
            fields: serde_json::Map::new(),
            page_array: 0,
            sitemap: None,
            pages: Some((page_array, &mut consume_page)),
        };
        let mut deserializer = serde_json::Deserializer::from_reader(checked_input(
            &mut reader,
            Record::for_run(&budget),
        ));
        read_pages.deserialize(&mut deserializer)?;
        deserializer.end()?;
    }
    if snapshot
        .get("nativeOptions")
        .or_else(|| snapshot.get("options"))
        .is_none()
    {
        opts.max_pages = pages.len().max(1);
    }
    let attempted = snapshot["attempted"].as_u64().unwrap_or(pages.len() as u64) as usize;
    let failures = snapshot["failed"]
        .as_u64()
        .or_else(|| snapshot["stats"]["errorCount"].as_u64())
        .unwrap_or_default() as usize;
    let id = snapshot["id"].as_str().unwrap_or("").to_owned();
    let crawl_report = snapshot
        .get("crawlReport")
        .cloned()
        .unwrap_or_else(|| json!({}));
    Ok((
        opts,
        StoredCrawl {
            id,
            collected: engine::pipeline::SpoolCollected {
                pages,
                attempted,
                failures,
                crawl_report,
                page_records: records,
                crawl_snapshot: Some(snapshot),
            },
        },
    ))
}

type ConsumePage<'a> = &'a mut dyn FnMut(Value) -> Result<()>;

struct SnapshotReader<'a> {
    metadata: Record,
    budget: &'a MemoryBudget,
    sitemap: Option<crate::sitemap::Rows>,
    index: Option<&'a mut Inventory>,
    fields: serde_json::Map<String, Value>,
    page_array: usize,
    pages: Option<(usize, ConsumePage<'a>)>,
}

impl<'de> serde::de::DeserializeSeed<'de> for &mut SnapshotReader<'_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<(), D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for &mut SnapshotReader<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a crawl snapshot")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
        use serde::de::Error as _;
        while let Some(key) = map.next_key::<String>()? {
            if key == "pages" {
                self.page_array += 1;
                if let Some((selected, consume)) = &mut self.pages
                    && self.page_array == *selected
                {
                    map.next_value_seed(SnapshotPages(self.budget, *consume))?;
                    continue;
                }
            } else if self.pages.is_none()
                && matches!(
                    key.as_str(),
                    "pageRecords" | DEPTH | SOURCES | FIRST | MEASUREMENT
                )
            {
                let index = self.index.as_deref_mut().expect("header has an inventory");
                index.clear(&key).map_err(A::Error::custom)?;
                let present = map.next_value_seed(InventoryField(index, &key, self.budget))?;
                if key == "pageRecords" && present {
                    self.fields.insert(key, Value::Bool(true));
                } else {
                    self.fields.remove(&key);
                }
                continue;
            } else if key == "sitemapUrls" && self.pages.is_none() {
                let mut rows = crate::sitemap::Rows::new().map_err(A::Error::custom)?;
                map.next_value_seed(SnapshotPages(self.budget, &mut |value| {
                    let url = value
                        .as_str()
                        .ok_or_else(|| anyhow::anyhow!("Invalid sitemap URL in crawl snapshot"))?;
                    rows.append(url, &Value::Null, None)
                }))?;
                self.sitemap = Some(rows);
                continue;
            } else if key == "_frontier" && self.pages.is_none() {
                let frontier = map.next_value::<DiscardJson>()?;
                self.fields
                    .insert("_frontierPending".into(), json!(frontier.0));
                continue;
            } else if self.pages.is_none()
                && matches!(
                    key.as_str(),
                    "id" | "url"
                        | "startUrl"
                        | "timestamp"
                        | "nativeOptions"
                        | "maxDepth"
                        | "renderingProfile"
                        | "networkProfile"
                        | "options"
                        | "config"
                        | "robotsTxtContent"
                        | "attempted"
                        | "failed"
                        | "stats"
                        | "crawlReport"
                )
            {
                self.fields
                    .insert(key, map.next_value_seed(&mut self.metadata)?);
                continue;
            }
            if self.pages.is_none() {
                map.next_value::<DiscardJson>()?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        if self
            .pages
            .as_ref()
            .is_some_and(|(selected, _)| *selected != self.page_array)
        {
            return Err(A::Error::custom(
                "Crawl snapshot changed while reading pages",
            ));
        }
        Ok(())
    }
}

struct InventoryField<'a>(&'a mut Inventory, &'a str, &'a MemoryBudget);
impl<'de> serde::de::DeserializeSeed<'de> for InventoryField<'_> {
    type Value = bool;
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> std::result::Result<bool, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for InventoryField<'_> {
    type Value = bool;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a crawl inventory field")
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<bool, E> {
        Ok(false)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<bool, A::Error> {
        use serde::de::Error as _;
        if self.1 == "pageRecords" {
            return Err(A::Error::custom("Expected a page records array"));
        }
        let mut record = Record::for_run(self.2);
        while let Some(url) = map.next_key::<String>()? {
            record.reset();
            record.key(&url)?;
            let value = map.next_value_seed(&mut record)?;
            self.0.set(self.1, &url, &value).map_err(A::Error::custom)?;
        }
        Ok(true)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<bool, A::Error> {
        use serde::de::Error as _;
        if self.1 != "pageRecords" {
            return Err(A::Error::custom("Expected a URL map"));
        }
        let mut lease = Record::for_run(self.2);
        while let Some(record) = lease.next(&mut seq)? {
            self.0.append(&record).map_err(A::Error::custom)?;
        }
        Ok(true)
    }
}

struct SnapshotPages<'a>(&'a MemoryBudget, ConsumePage<'a>);

impl<'de> serde::de::DeserializeSeed<'de> for SnapshotPages<'_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for SnapshotPages<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("crawl pages")
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<(), A::Error> {
        use serde::de::Error as _;
        let mut lease = Record::for_run(self.0);
        while let Some(page) = lease.next(&mut seq)? {
            (self.1)(page).map_err(A::Error::custom)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_traversal() {
        assert!(load(Some("../../etc/passwd")).is_err());
    }
    #[test]
    fn read_upstream_snapshot() {
        let v = json!({"id":"2026-11-23-abc123","url":"https://example.com/","timestamp":"2026-01-02T00:00:00Z","pages":[{"url":"https://example.com/","html":"<title>Test</title>","status":201,"loadTime":12,"headers":{}}],"stats":{"totalPages":1,"errorCount":0}});
        let (opts, pages) = load_value(&v).unwrap();
        assert!(opts.crawl);
        assert_eq!(pages.pages[0].status, 201);
        assert_eq!(pages.pages[0].response_time_ms, 12.);
        assert!(pages.pages[0].now.is_some());
    }

    #[test]
    fn failed_snapshot_publish_removes_staging_file() {
        let directory = tempfile::tempdir().unwrap();
        let source = json!({"url":"https://example.com/","pages":[]});
        let (options, collected) = load_value(&source).unwrap();
        let id = "2026-01-02-abc123";
        let crawl_directory = directory.path().join(".sonjoo/crawls");
        let destination = crawl_directory.join(format!("{id}.json"));
        std::fs::create_dir_all(&destination).unwrap();
        assert!(
            write_snapshot(
                id,
                &options,
                &collected,
                &json!({}),
                Some(directory.path()),
                None,
            )
            .is_err()
        );
        let entries = std::fs::read_dir(crawl_directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(entries, [destination]);
    }
}

#[cfg(test)]
mod out_of_core_tests {
    use super::*;
    use std::fs;

    #[test]
    fn stored_analysis_checks_rendered_tree_against_the_run_budget() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let snapshot = json!({"url":"https://example.test/","pages":[{
            "url":"https://example.test/", "html":"<title>Entry</title>",
            "renderedHtml":"<br>".repeat(510_000)
        }]});
        serde_json::to_writer(&file, &snapshot).unwrap();
        let budget = MemoryBudget::new(false, crate::resource::MIN_BYTES).unwrap();
        let Err(error) = load_spooled_path(file.path(), budget) else {
            panic!("accepted a tree exceeding the remaining budget");
        };
        assert!(
            error
                .to_string()
                .contains("resource-exhausted: rendered HTML parser"),
            "{error:#}"
        );
    }

    #[test]
    fn large_snapshot_header_keeps_last_timestamp_and_rejects_bad_nested_numbers() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let body = "large snapshot body ".repeat(120_000);
        fs::write(
            file.path(),
            format!(r#"{{"timestamp":"first","pages":[{{"html":"{body}"}}],"timestamp":"last"}}"#),
        )
        .unwrap();
        assert_eq!(
            snapshot_timestamp(file.path(), &MemoryBudget::reader()).unwrap(),
            "last"
        );
        fs::write(file.path(), r#"{"timestamp":"ignored","unknown":[1e309]}"#).unwrap();
        assert!(snapshot_timestamp(file.path(), &MemoryBudget::reader()).is_err());
    }

    #[test]
    fn streamed_snapshot_import_uses_final_pages_and_trailing_shared_fields() {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            file.path(),
            r#"{
            "url":"https://example.test/",
            "pages":null,
            "pages":[{"url":"https://example.test/","html":"<title>Entry</title>","status":200}],
            "robotsTxtContent":"User-agent: *",
            "maxDepth":5,
            "renderingProfile":{"readySelector":"main"},
            "sitemapUrls":["https://example.test/"],
            "_frontier":["https://example.test/pending"],
            "timestamp":"2026-01-02T03:04:05Z",
            "id":"historical"
        }"#,
        )
        .unwrap();
        let (opts, loaded) = load_spooled_path(file.path(), MemoryBudget::reader()).unwrap();
        assert_eq!(opts.max_pages, 1);
        assert!(opts.crawl);
        assert_eq!(loaded.id(), "historical");
        assert_eq!(loaded.page_count(), 1);
        let page = loaded.collected.pages.read(0).unwrap();
        assert_eq!(page.document_title().as_deref(), Some("Entry"));
        assert_eq!(page.robots_txt.as_deref(), Some("User-agent: *"));
        assert_eq!(
            page.locations().collect::<Vec<_>>(),
            ["https://example.test/"]
        );
        assert_eq!(page.sitemap_items().count(), 0);
        assert_eq!(
            loaded
                .collected
                .page_records
                .record(page.url.as_str())
                .unwrap()
                .unwrap()["statusCode"],
            200
        );
        let snapshot = loaded.collected.crawl_snapshot.as_ref().unwrap();
        assert!(
            loaded
                .collected
                .page_records
                .get(OBSERVATION, page.url.as_str())
                .unwrap()["html"]
                .is_null()
        );
        assert_eq!(snapshot["_frontierPending"], true);
        let mut config = crate::config::default_config();
        config["crawler"]["max_depth"] = json!(1);
        config["external_links"]["enabled"] = json!(false);
        let mut opts = opts;
        opts.categories = vec!["js".to_owned()];
        let report = loaded
            .analyze(&opts, &config, Default::default(), |_| {})
            .unwrap();
        assert_eq!(report.header["run"]["maxDepth"], 5);
        assert_eq!(
            report.header["run"]["renderingProfile"]["readySelector"],
            "main"
        );
        fs::write(
            file.path(),
            r#"{"url":"https://example.test/","pages":[
          {"url":"https://example.test/","html":"","crawlRenderedLinks":[{"href":"invalid"}]}
        ]}"#,
        )
        .unwrap();
        let Err(error) = load_spooled_path(file.path(), MemoryBudget::reader()) else {
            panic!("malformed rendered link evidence was silently discarded")
        };
        assert!(
            error.to_string().contains("crawlRenderedLinks"),
            "{error:#}"
        );
    }
}
