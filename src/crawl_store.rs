//! Versioned native crawl snapshots, separate from history, for crawl → analyze.
use crate::{
    context::{validate_url, Context, FetchedPage, Fetcher},
    engine::{self, AuditOptions, Collected},
    storage,
};
use anyhow::{bail, Context as _, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
fn directory() -> PathBuf {
    storage::home().join("crawls")
}
fn valid_id(s: &str) -> bool {
    regex::Regex::new(r"^\d{4}-\d{2}-\d{2}-[a-z0-9]{1,12}$")
        .unwrap()
        .is_match(s)
}
pub fn save(
    opts: &AuditOptions,
    collected: &Collected,
    output: Option<&Path>,
) -> Result<(String, PathBuf)> {
    let id = storage::id();
    let dir = output.map(Path::to_path_buf).unwrap_or_else(directory);
    std::fs::create_dir_all(&dir)?;
    let pages=collected.pages.iter().map(|c|{let mut headers=c.headers.clone();headers.remove("set-cookie");json!({"url":c.url.as_str(),"html":c.html,"headers":headers,"statusCode":c.status,"responseTime":c.response_time_ms,"cookies":c.cookies,"redirectChain":c.redirect_chain,"robotsTxtContent":c.robots_txt,"sitemapContent":c.sitemap_content,"sitemapUrls":c.sitemap_urls,"sitemapEntries":c.sitemap_entries,"sitemapDocuments":c.sitemap_documents})}).collect::<Vec<_>>();
    let value = json!({"schemaVersion":1,"crawlId":id,"startUrl":opts.url,"timestamp":engine::now(),"options":opts,"attempted":collected.attempted,"failed":collected.failures,"crawlReport":collected.crawl_report,"pages":pages});
    let path = dir.join(format!("{id}.json"));
    std::fs::write(&path, serde_json::to_vec_pretty(&value)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok((id, path))
}
pub fn load(id: Option<&str>) -> Result<(AuditOptions, Collected)> {
    let dir = directory();
    let path = if let Some(id) = id {
        if !valid_id(id) {
            bail!("Malformed crawl id");
        }
        dir.join(format!("{id}.json"))
    } else {
        let mut paths = std::fs::read_dir(&dir)
            .context("No stored crawls; run cargo run -- crawl <url> first")?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect::<Vec<_>>();
        paths.sort();
        paths.pop().context("No stored crawls")?
    };
    let v: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    if v["schemaVersion"] != 1 {
        bail!("Unsupported native crawl schema");
    }
    let opts: AuditOptions = serde_json::from_value(v["options"].clone())?;
    opts.validate()?;
    let target = validate_url(&opts.url)?;
    let fetcher = Fetcher::new(&target, opts.timeout);
    let mut pages = vec![];
    for p in v["pages"]
        .as_array()
        .context("Stored crawl is missing pages")?
    {
        let url = validate_url(p["url"].as_str().context("Stored page URL is missing")?)?;
        let html = p["html"]
            .as_str()
            .context("Stored page HTML is missing")?
            .to_owned();
        let headers: HashMap<String, String> = serde_json::from_value(p["headers"].clone())?;
        let page = FetchedPage {
            url,
            bytes: html.as_bytes().to_vec(),
            html,
            headers,
            status: p["statusCode"].as_u64().unwrap_or(200) as u16,
            response_time_ms: p["responseTime"].as_f64().unwrap_or(0.),
            redirect_chain: p["redirectChain"].as_array().cloned().unwrap_or_default(),
        };
        let mut c = Context::from_page(page, fetcher.clone());
        c.cookies = p["cookies"].as_array().cloned();
        c.robots_txt = p["robotsTxtContent"].as_str().map(str::to_string);
        c.sitemap_content = p["sitemapContent"].as_str().map(str::to_string);
        c.sitemap_urls = serde_json::from_value(p["sitemapUrls"].clone()).unwrap_or_default();
        c.sitemap_entries = p["sitemapEntries"].as_array().cloned().unwrap_or_default();
        c.sitemap_documents = p["sitemapDocuments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        pages.push(c);
    }
    Ok((
        opts,
        Collected {
            pages,
            attempted: v["attempted"].as_u64().unwrap_or(0) as usize,
            failures: v["failed"].as_u64().unwrap_or(0) as usize,
            crawl_report: v.get("crawlReport").cloned().unwrap_or_else(|| json!({})),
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
}
