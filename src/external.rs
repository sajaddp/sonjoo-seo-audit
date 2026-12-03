//! Run-scoped external-link budgets and source-compatible persistent status cache.
use crate::{
    context::{Context, StatusCache},
    engine, rules,
};
use anyhow::Result;
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use url::Url;

pub struct LinkCache {
    path: PathBuf,
    ttl: Duration,
}
impl LinkCache {
    pub fn open(path: PathBuf, ttl_days: f64) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let cache = Self {
            path,
            ttl: Duration::from_secs_f64((ttl_days * 86400.).max(0.)),
        };
        cache.connection()?;
        Ok(cache)
    }
    fn connection(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_millis(50))?;
        db.execute_batch("PRAGMA journal_mode=WAL;CREATE TABLE IF NOT EXISTS link_cache(url TEXT PRIMARY KEY,status_code INTEGER NOT NULL,error TEXT,checked_at TEXT NOT NULL);CREATE INDEX IF NOT EXISTS idx_checked_at ON link_cache(checked_at);")?;
        Ok(db)
    }
}
impl StatusCache for LinkCache {
    fn get(&self, url: &str) -> Option<u16> {
        let db = self.connection().ok()?;
        let (status, checked): (u16, String) = db
            .query_row(
                "SELECT status_code,checked_at FROM link_cache WHERE url=?1 AND error IS NULL",
                [url],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()?;
        let checked = chrono::DateTime::parse_from_rfc3339(&checked).ok()?;
        let age = chrono::Utc::now().signed_duration_since(checked);
        (status > 0 && (age.num_milliseconds() as f64) < self.ttl.as_secs_f64() * 1000.)
            .then_some(status)
    }
    fn set(&self, url: &str, status: u16) {
        if let Ok(db) = self.connection() {
            let _=db.execute("INSERT INTO link_cache(url,status_code,error,checked_at) VALUES(?1,?2,NULL,?3) ON CONFLICT(url) DO UPDATE SET status_code=excluded.status_code,error=NULL,checked_at=excluded.checked_at",params![url,status,engine::now()]);
        }
    }
}
pub fn target(href: &str) -> Option<String> {
    let mut url = Url::parse(href).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    url.set_fragment(None);
    Some(url.to_string())
}
fn failure(error: &str) -> &'static str {
    let error = error.to_lowercase();
    if error.contains("private-address") {
        "private-address"
    } else if error.contains("timeout") || error.contains("timed out") {
        "timeout"
    } else if error.contains("dns") || error.contains("name or service not known") {
        "dns"
    } else if error.contains("refused") {
        "refused"
    } else if error.contains("too large") || error.contains("byte safety limit") {
        "too-large"
    } else {
        "network"
    }
}
pub fn verdict(status: u16, fail: Option<&str>) -> &'static str {
    if status == 0 {
        match fail {
            Some("dns" | "refused") => "broken",
            Some("private-address") => "blocked",
            _ => "unknown",
        }
    } else if status < 400 {
        "ok"
    } else if matches!(status, 404 | 410) || (500..600).contains(&status) && status != 503 {
        "broken"
    } else {
        "blocked"
    }
}
pub fn broken_reason(info: &Value) -> String {
    let status = info["status"].as_u64().unwrap_or(0);
    if status > 0 {
        format!("HTTP {status}")
    } else if info["failure"] == "dns" {
        "domain does not resolve".into()
    } else if info["failure"] == "refused" {
        "connection refused".into()
    } else {
        "no response".into()
    }
}
pub fn unverified_reason(info: &Value) -> String {
    let status = info["status"].as_u64().unwrap_or(0);
    if info["rateLimited"] == true {
        format!("rate-limited (HTTP {status})")
    } else if status > 0 {
        format!("refused (HTTP {status})")
    } else if info["failure"] == "timeout" {
        "timed out".into()
    } else if info["failure"] == "private-address" {
        "private address".into()
    } else {
        "no response".into()
    }
}

pub fn prepare(
    pages: &[Context],
    config: &Value,
    crawl: bool,
    cancel: Arc<AtomicBool>,
    cache: Option<Arc<LinkCache>>,
    progress: impl FnMut(Value),
) -> Result<Value> {
    prepare_from_source(pages, config, crawl, cancel, cache, progress)
}

pub(crate) fn prepare_from_source(
    pages: &(impl crate::context::ContextAccess + ?Sized),
    config: &Value,
    crawl: bool,
    cancel: Arc<AtomicBool>,
    cache: Option<Arc<LinkCache>>,
    mut progress: impl FnMut(Value),
) -> Result<Value> {
    if config["external_links"]["enabled"] == false {
        return Ok(json!({"enabled":false,"results":{},"notChecked":[],"linkedFrom":{}}));
    }
    let mut linked = Map::<String, Value>::new();
    let mut fetcher = None;
    pages.visit(|page| {
        if fetcher.is_none() {
            fetcher = Some(page.fetcher.clone());
        }
        for link in page.links.iter().filter(|l| !l.is_internal) {
            if let Some(url) = target(&link.href) {
                let from = linked
                    .entry(url)
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                    .unwrap();
                if from.last().is_none_or(|v| *v != page.url.as_str()) {
                    from.push(json!(page.url.as_str()));
                }
            }
        }
    })?;
    let mut targets = linked.keys().cloned().collect::<Vec<_>>();
    targets.sort_by(|a, b| {
        linked[b]
            .as_array()
            .unwrap()
            .len()
            .cmp(&linked[a].as_array().unwrap().len())
            .then_with(|| crate::collation::compare(a, b))
    });
    let options =
        crate::config::effective_rule_options(&config["rule_options"], "links-external-valid");
    let max = options["max_urls"].as_f64().unwrap_or(2000.) as usize;
    let deadline = Instant::now()
        + Duration::from_secs_f64(if crawl {
            options["max_seconds"].as_f64().unwrap_or(300.)
        } else {
            30.
        });
    let mut not_checked = targets.iter().skip(max).cloned().collect::<HashSet<_>>();
    targets.truncate(max);
    if !targets.is_empty() {
        progress(json!({"activity":format!("Checking {} external links",targets.len())}));
    }
    let results = Mutex::new(Map::<String, Value>::new());
    let skipped = Mutex::new(Vec::<String>::new());
    let cursor = AtomicUsize::new(0);
    let workers = config["external_links"]["concurrency"]
        .as_f64()
        .unwrap_or(5.)
        .ceil()
        .max(1.) as usize;
    if let Some(fetcher) = &fetcher {
        std::thread::scope(|scope| {
            for _ in 0..workers.min(targets.len()) {
                let targets = &targets;
                let results = &results;
                let skipped = &skipped;
                let cursor = &cursor;
                let cache = &cache;
                let cancel = &cancel;
                scope.spawn(move||loop{let index=cursor.fetch_add(1,Ordering::Relaxed);let Some(url)=targets.get(index)else{break};
                if cancel.load(Ordering::Relaxed)||Instant::now()>=deadline{skipped.lock().unwrap().push(url.clone());continue;}
                let cached=if config["_runtime"]["refresh"]==true{None}else{cache.as_ref().and_then(|c|c.get(url)).filter(|s|*s<400||matches!(*s,404|410))};
                let info=match fetcher.fetch_status_with_deadline(url,Some(deadline)){
                    Ok(page)=>{let mut v=json!({"url":url,"status":page.status,"finalUrl":page.url.as_str(),"verdict":verdict(page.status,None)});if matches!(page.status,429|503){v["rateLimited"]=json!(true);}
                        if cached.is_some(){v["cached"]=json!(true);}v},
                    Err(error)=>{let text=error.to_string();if cancel.load(Ordering::Relaxed)||Instant::now()>=deadline||text.contains("abandoned:")||text.contains("budget"){skipped.lock().unwrap().push(url.clone());continue;}let fail=failure(&text);json!({"url":url,"status":0,"finalUrl":url,"verdict":verdict(0,Some(fail)),"failure":fail})}
                };results.lock().unwrap().insert(url.clone(),info);
            });
            }
        });
    }
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("aborted: Audit cancelled");
    }
    not_checked.extend(skipped.into_inner().unwrap());
    let mut not_checked = not_checked.into_iter().collect::<Vec<_>>();
    not_checked.sort();
    progress(json!({"activity":null}));
    Ok(
        json!({"enabled":true,"results":results.into_inner().unwrap(),"notChecked":not_checked,"linkedFrom":linked}),
    )
}
pub fn extras(check: &Value) -> Option<Value> {
    let linked = check["linkedFrom"].as_object()?;
    if check["enabled"] != true || linked.is_empty() {
        return None;
    }
    let results = check["results"].as_object()?;
    let (mut broken, mut unverified) = (vec![], vec![]);
    let mut cached = 0;
    for (url, info) in results {
        if info["cached"] == true {
            cached += 1;
        }
        let pages = linked
            .get(url)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if info["verdict"] == "broken" {
            broken.push(json!({"url":url,"status":info["status"],"reason":broken_reason(info),"linkedFrom":pages.iter().take(20).collect::<Vec<_>>(),"linkedFromCount":pages.len()}));
        } else if info["verdict"] != "ok" {
            unverified.push(json!({"url":url,"status":info["status"],"reason":unverified_reason(info),"linkedFromCount":pages.len()}));
        }
    }
    let order = |a: &Value, b: &Value| {
        b["linkedFromCount"]
            .as_u64()
            .cmp(&a["linkedFromCount"].as_u64())
            .then_with(|| {
                crate::collation::compare(
                    a["url"].as_str().unwrap_or(""),
                    b["url"].as_str().unwrap_or(""),
                )
            })
    };
    broken.sort_by(order);
    unverified.sort_by(order);
    Some(
        json!({"checked":results.len(),"broken":broken.len(),"couldNotVerify":unverified.len(),"notChecked":check["notChecked"].as_array().map(Vec::len).unwrap_or(0),"fromCache":cached,"brokenTargets":broken.into_iter().take(500).collect::<Vec<_>>(),"unverifiedTargets":unverified.into_iter().take(500).collect::<Vec<_>>() }),
    )
}
pub fn rule_result(context: &Context) -> Value {
    if !context.external_link_check.is_null() {
        return evaluate(context, &context.external_link_check);
    }
    let mut config = crate::config::default_config();
    config["rule_options"] = context.rule_options.clone();
    match prepare(
        std::slice::from_ref(context),
        &config,
        false,
        Arc::new(AtomicBool::new(false)),
        None,
        |_| {},
    ) {
        Ok(check) => evaluate(context, &check),
        Err(e) => rules::not_measured(
            "links-external-valid",
            format!("The check failed to run: {e}"),
            Value::Null,
            "rule-error",
        ),
    }
}
fn evaluate(context: &Context, check: &Value) -> Value {
    let id = "links-external-valid";
    if check["enabled"] == false {
        return rules::not_measured(
            id,
            "External link checking is turned off ([external_links] enabled = false)",
            Value::Null,
            "disabled",
        );
    }
    let mut seen = HashSet::new();
    let targets = context
        .links
        .iter()
        .filter(|l| !l.is_internal)
        .filter_map(|l| target(&l.href))
        .filter(|u| seen.insert(u.clone()))
        .collect::<Vec<_>>();
    if targets.is_empty() {
        return rules::pass(
            id,
            "No external links found to check",
            json!({"totalLinks":0}),
        );
    }
    let (mut broken, mut unverified) = (vec![], vec![]);
    let (mut reachable, mut skipped) = (0, 0);
    for url in &targets {
        let Some(info) = check["results"].get(url) else {
            skipped += 1;
            continue;
        };
        if info["verdict"] == "ok" {
            reachable += 1;
        } else if info["verdict"] == "broken" {
            broken
                .push(json!({"href":url,"statusCode":info["status"],"reason":broken_reason(info)}));
        } else {
            unverified.push(json!({"href":url,"reason":unverified_reason(info)}));
        }
    }
    let verified = reachable + broken.len();
    let mut details = json!({"totalExternal":targets.len(),"totalChecked":verified});
    if !broken.is_empty() {
        details["brokenCount"] = json!(broken.len());
        details["brokenLinks"] = json!(broken.iter().take(10).collect::<Vec<_>>());
    }
    if !unverified.is_empty() {
        details["couldNotVerifyCount"] = json!(unverified.len());
        details["couldNotVerify"] = json!(unverified.iter().take(10).collect::<Vec<_>>());
    }
    if skipped > 0 {
        details["notChecked"] = json!(skipped);
    }
    let mut aside = vec![];
    if !unverified.is_empty() {
        aside.push(format!("{} could not be verified", unverified.len()));
    }
    if skipped > 0 {
        aside.push(format!("{skipped} not checked"));
    }
    let suffix = if aside.is_empty() {
        String::new()
    } else {
        format!(" ({})", aside.join(", "))
    };
    if verified == 0 {
        rules::not_measured(
            id,
            format!("No external link could be verified{suffix}"),
            details,
            "could-not-verify",
        )
    } else if !broken.is_empty() {
        details["recommendation"] = json!("Update or remove links to pages that no longer exist.");
        rules::warn(
            id,
            format!(
                "Found {} broken external link(s) out of {verified} checked{suffix}",
                broken.len()
            ),
            details,
        )
    } else {
        rules::pass(
            id,
            format!("All {verified} checked external link(s) are reachable{suffix}"),
            details,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifications_preserve_unverified_readings() {
        assert_eq!(verdict(503, None), "blocked");
        assert_eq!(verdict(500, None), "broken");
        assert_eq!(verdict(0, Some("dns")), "broken");
        assert_eq!(verdict(0, Some("private-address")), "blocked");
    }
    #[test]
    fn disabled_does_not_pass_without_measurement() {
        let page = Context::from_html(
            "https://example.com",
            "<a href='https://other.example/'>Link</a>",
        );
        let row = evaluate(&page, &json!({"enabled":false}));
        assert_eq!(row["status"], "not-measured");
        assert_eq!(row["reason"], "disabled");
    }
    #[test]
    fn cache_honors_ttl_and_ignores_error_entries() {
        let path =
            std::env::temp_dir().join(format!("seo-link-cache-{}.db", rand::random::<u64>()));
        let cache = LinkCache::open(path.clone(), 7.).unwrap();
        cache.set("https://example.com", 404);
        assert_eq!(cache.get("https://example.com"), Some(404));
        let expired = LinkCache::open(path.clone(), 0.).unwrap();
        assert_eq!(expired.get("https://example.com"), None);
        let _ = std::fs::remove_file(path);
    }
}
