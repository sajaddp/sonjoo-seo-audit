//! Upstream StoredCrawl snapshots, with additive native measurement evidence.
use crate::{
    context::{validate_url, Context, FetchedPage, Fetcher},
    engine::{self, AuditOptions, Collected},
    storage,
};
use anyhow::{bail, Context as _, Result};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::HashMap,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};
#[path = "crawl_journal.rs"]
mod journal;
pub use journal::CrawlJournal;

fn directories() -> Vec<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    [cwd.join(".sonjoo"), storage::home()]
        .into_iter()
        .map(|root| root.join("crawls"))
        .collect()
}
fn valid_id(id: &str) -> bool {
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

fn write_snapshot(
    id: &str,
    opts: &AuditOptions,
    collected: &Collected,
    config: &Value,
    output: Option<&Path>,
    journal: Option<&CrawlJournal>,
) -> Result<PathBuf> {
    let base = match output {
        Some(path) => path.to_path_buf(),
        None => std::env::current_dir()?,
    };
    let dir = base.join(".sonjoo/crawls");
    std::fs::create_dir_all(&dir)?;
    let project = config["project"]["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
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
        let pages=collected.pages.iter().map(|c|{let mut headers=c.headers.clone();headers.retain(|k,_|!["set-cookie","cookie","authorization","proxy-authorization"].contains(&k.to_ascii_lowercase().as_str()));let mut p=json!({"url":c.url,"html":c.html,"headers":headers,"status":c.status,"depth":if c.url.as_str()==opts.url{0}else{1},"loadTime":c.response_time_ms,"cookies":c.cookies,"redirectChain":c.redirect_chain,"robotsTxtContent":c.robots_txt,"sitemapContent":c.sitemap_content,"sitemapUrls":c.sitemap_urls,"sitemapEntries":c.sitemap_entries,"sitemapDocuments":c.sitemap_documents});for(k,v)in[("cwv",c.cwv.clone()),("renderedHtml",c.rendered_html.clone().map(Value::String)),("mobileHtml",c.mobile_html.clone().map(Value::String)),("renderDiagnostics",c.render_diagnostics.clone()),("probes",c.probes.clone()),("assets",c.assets.clone().map(|a|json!(a))),("coverage",c.coverage.clone())]{if let Some(v)=v{p[k]=v;}}p}).collect::<Vec<_>>();
        json!({"id":id,"url":opts.url,"project":project,"timestamp":engine::now(),"config":config,"pages":pages,"stats":{"totalPages":collected.pages.len(),"duration":collected.pages.iter().map(|p|p.response_time_ms).sum::<f64>(),"errorCount":collected.failures},"nativeOptions":opts,"attempted":collected.attempted,"failed":collected.failures,"crawlReport":collected.crawl_report})
    };
    let path = dir.join(format!("{id}.json"));
    let mut temporary = match journal {
        Some(journal) => journal.stage_snapshot(&dir)?,
        None => tempfile::NamedTempFile::new_in(&dir)?,
    };
    {
        let mut writer = BufWriter::with_capacity(64 * 1024, temporary.as_file_mut());
        serde_json::to_writer_pretty(&mut writer, &value)?;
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
    let mut paths = Vec::new();
    for dir in directories() {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let p = entry.path();
                if p.extension().is_some_and(|e| e == "json") {
                    let time = std::fs::read(&p)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                        .and_then(|v| v["timestamp"].as_str().map(str::to_owned))
                        .unwrap_or_default();
                    paths.push((time, p));
                }
            }
        }
    }
    paths.sort_by(|a, b| a.0.cmp(&b.0));
    paths.pop().map(|p| p.1).context("No stored crawls")
}
pub fn load(id: Option<&str>) -> Result<(AuditOptions, Collected)> {
    let path = find_snapshot(id)?;
    let snapshot = serde_json::from_slice(&std::fs::read(path)?)?;
    load_snapshot(Cow::Owned(snapshot))
}
pub fn load_value(v: &Value) -> Result<(AuditOptions, Collected)> {
    load_snapshot(Cow::Borrowed(v))
}
fn load_snapshot(v: Cow<'_, Value>) -> Result<(AuditOptions, Collected)> {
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
            max_pages: v["pages"].as_array().map(Vec::len).unwrap_or(10).max(1),
            ..Default::default()
        }
    };
    opts.crawl = true;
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
        let url = validate_url(p["url"].as_str().context("Stored page URL is missing")?)?;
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
        c.url_filter_options = filters.clone();
        c.cookies = p["cookies"].as_array().cloned();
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
        c.crawl_rendered_links = p
            .get("crawlRenderedLinks")
            .and_then(|links| serde_json::from_value(links.clone()).ok());
        c.rendered_html = p["renderedHtml"].as_str().map(str::to_owned);
        c.mobile_html = p["mobileHtml"].as_str().map(str::to_owned);
        c.render_diagnostics = p.get("renderDiagnostics").cloned();
        c.probes = p.get("probes").cloned();
        c.assets = p["assets"].as_array().cloned();
        c.coverage = p.get("coverage").cloned();
        c.now = v["timestamp"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.timestamp_millis());
        pages.push(c);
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
        assert!(write_snapshot(
            id,
            &options,
            &collected,
            &json!({}),
            Some(directory.path()),
            None,
        )
        .is_err());
        let entries = std::fs::read_dir(crawl_directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(entries, [destination]);
    }
}
