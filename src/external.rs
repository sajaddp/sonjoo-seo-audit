//! Run-scoped external-link budgets and source-compatible persistent status cache.
use crate::{
    context::{Context, StatusCache},
    engine, rules,
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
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
        crate::resource::configure_database(&db)?;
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
        let checked = crate::engine::parse_timestamp(&checked)?;
        let age = jiff::Timestamp::now().duration_since(checked);
        (status > 0 && (age.as_millis() as f64) < self.ttl.as_secs_f64() * 1000.).then_some(status)
    }
    fn set(&self, url: &str, status: u16) {
        if let Ok(db) = self.connection() {
            let _=db.execute("INSERT INTO link_cache(url,status_code,error,checked_at) VALUES(?1,?2,NULL,?3) ON CONFLICT(url) DO UPDATE SET status_code=excluded.status_code,error=NULL,checked_at=excluded.checked_at",params![url,status,engine::now()]);
        }
    }
}
pub(crate) fn reference(source: &Url, property: &str, position: usize, raw: &str) -> Value {
    let target = (!raw.trim().is_empty() && raw.len() <= 2048)
        .then(|| source.join(raw.trim()).ok())
        .flatten()
        .and_then(|u| crate::context::validate_url(u.as_str()).ok())
        .and_then(|url| target(url.as_str()));
    json!({"source":source,"property":property,"position":position,"declared":target.as_ref().map(|_|raw),"target":target,
        "state":if target.is_some(){"unmeasured"}else{"invalid-url"}})
}

pub(crate) fn broken_reference(row: &Value) -> bool {
    row["state"] == "invalid-url" || row["response"]["verdict"] == "broken"
}

pub fn target(href: &str) -> Option<String> {
    let mut url = Url::parse(href).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    url.set_fragment(None);
    Some(url.to_string())
}
pub(crate) fn failure(error: &str) -> &'static str {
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
pub(crate) fn response_class(status: u16) -> &'static str {
    match status {
        0 => "no-response",
        404 | 410 => "missing",
        401 | 403 | 407 | 451 => "access-restricted",
        408 | 504 => "timeout",
        429 => "rate-limited",
        400..=499 => "client-error",
        500..=599 => "server-error",
        _ => "response",
    }
}

#[test]
fn http_errors_do_not_all_imply_missing() {
    for status in [400, 401, 403, 405, 408, 429, 500, 502, 503] {
        assert_ne!(response_class(status), "missing");
        assert_ne!(verdict(status, None), "broken");
        assert!(unverified_reason(&json!({"status":status})).starts_with(response_class(status)));
    }
    for status in [404, 410] {
        assert_eq!(response_class(status), "missing");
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
    } else if matches!(status, 404 | 410) {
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
        format!("{} (HTTP {status})", response_class(status as u16))
    } else if info["failure"] == "timeout" {
        "timed out".into()
    } else if info["failure"] == "private-address" {
        "private address".into()
    } else {
        "no response".into()
    }
}

/// Build an owned external-link inventory for the caller. The audit pipeline
/// queries the indexed checks directly instead of retaining this value.
pub fn prepare(
    pages: &[Context],
    config: &Value,
    crawl: bool,
    cancel: Arc<AtomicBool>,
    cache: Option<Arc<LinkCache>>,
    progress: impl FnMut(Value),
) -> Result<Value> {
    let budget =
        crate::resource::MemoryBudget::new(false, crate::config::crawl_memory_budget(config)?)?;
    prepare_from_source(
        pages,
        config,
        (crawl, Selection::anchors()),
        cancel,
        cache,
        progress,
        &budget,
    )?
    .owned(budget)
}

/// One disk record per target, plus ordered referring-page occurrences.
pub(crate) struct Checks(Option<Connection>, Selection);

#[derive(Clone, Copy, Default)]
pub(crate) struct Selection {
    pub anchors: bool,
    pub same_as: bool,
    pub llms: bool,
}
impl Selection {
    fn anchors() -> Self {
        Self {
            anchors: true,
            ..Default::default()
        }
    }
}

impl Checks {
    fn owned(&self, budget: crate::resource::MemoryBudget) -> Result<Value> {
        use std::io::Write;
        let mut admission = crate::resource::OwnedDocument::new(budget);
        let mut out =
            json!({"enabled":self.0.is_some(),"results":{},"notChecked":[],"linkedFrom":{}});
        if let Some(db) = &self.0 {
            let mut stmt = db.prepare("SELECT id,url,info FROM targets ORDER BY id")?;
            let mut linked = db.prepare("SELECT src FROM refs WHERE target=?1 ORDER BY rowid")?;
            let mut rows = stmt.query([])?;
            let mut skipped = Vec::new();
            while let Some(row) = rows.next()? {
                let url = row.get_ref(1)?.as_str()?;
                // Charge both URL keys and the source list before retaining them.
                serde_json::to_writer(&mut admission, &(url, url, ()))?;
                let mut sources = Vec::new();
                let mut refs = linked.query([row.get::<_, i64>(0)?])?;
                while let Some(source) = refs.next()? {
                    let source = source.get_ref(0)?.as_str()?;
                    serde_json::to_writer(&mut admission, &(source,))?;
                    sources.push(Value::String(source.to_owned()));
                }
                out["linkedFrom"][url] = Value::Array(sources);
                if let Some(info) = row.get_ref(2)?.as_str_or_null()? {
                    admission.write_all(info.as_bytes())?;
                    out["results"][url] = serde_json::from_str(info)?;
                } else {
                    skipped.push(url.to_owned());
                }
            }
            skipped.sort_unstable();
            out["notChecked"] = Value::Array(skipped.into_iter().map(Value::String).collect());
        }
        Ok(out)
    }

    pub(crate) fn page(&self, page: &Context) -> Result<Value> {
        let mut results = Map::new();
        let mut check = json!({"enabled":self.0.is_some()});
        if let Some(db) = &self.0 {
            let mut select = db.prepare_cached("SELECT info FROM targets WHERE url=?1")?;
            for url in page
                .links
                .iter()
                .filter(|l| self.1.anchors && !l.is_internal)
                .filter_map(|l| target(&l.href))
            {
                if results.contains_key(&url) {
                    continue;
                }
                let info: Option<String> = select.query_row([&url], |r| r.get(0))?;
                if let Some(data) = info {
                    results.insert(url, serde_json::from_str(&data)?);
                }
            }
            if (self.1.llms || self.1.same_as)
                && let Some(data) = db
                    .prepare_cached("SELECT data FROM declarations WHERE src=?1")?
                    .query_row([page.url.as_str()], |r| r.get::<_, String>(0))
                    .optional()?
            {
                let mut declared: Value = serde_json::from_str(&data)?;
                for key in ["sameAs", "markdown"] {
                    for row in declared[key].as_array_mut().into_iter().flatten() {
                        if let Some(url) = row["target"].as_str()
                            && let Some(info) =
                                select.query_row([url], |r| r.get::<_, Option<String>>(0))?
                        {
                            row["response"] = serde_json::from_str(&info)?;
                            row["state"] = row["response"]["verdict"].clone();
                        }
                    }
                    check[key] = declared[key].take();
                }
                if self.1.llms {
                    check["llms"] = declared["llms"].take();
                }
            }
        }
        check["results"] = Value::Object(results);
        Ok(check)
    }

    pub(crate) fn summary(&self) -> Result<Option<Value>> {
        let Some(db) = &self.0 else { return Ok(None) };
        let total: usize = db.query_row("SELECT count(*) FROM targets", [], |r| r.get(0))?;
        if total == 0 {
            return Ok(None);
        }
        let (mut checked, mut broken, mut unknown, mut cached) = (0usize, 0usize, 0usize, 0usize);
        let (mut failures, mut unverified, mut recovered) = (vec![], vec![], vec![]);
        let mut select=db.prepare("SELECT t.id,t.url,t.n,t.info FROM queue q JOIN targets t ON q.target=t.id WHERE t.info IS NOT NULL ORDER BY q.id")?;
        let mut linked =
            db.prepare("SELECT src FROM refs WHERE target=?1 ORDER BY rowid LIMIT 20")?;
        let mut rows = select.query([])?;
        while let Some(row) = rows.next()? {
            let info: Value = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
            checked += 1;
            cached += usize::from(info["cached"] == true);
            let url = row.get_ref(1)?.as_str()?;
            let n: usize = row.get(2)?;
            let (list, reason) = if info["verdict"] == "broken" {
                broken += 1;
                (&mut failures, broken_reason(&info))
            } else if info["verdict"] != "ok" {
                unknown += 1;
                (&mut unverified, unverified_reason(&info))
            } else if info["headStatus"].is_number() {
                (&mut recovered, "GET succeeded after HEAD".to_owned())
            } else {
                continue;
            };
            if list.len() < 500 {
                let pages = linked
                    .query_map([row.get::<_, i64>(0)?], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let mut detail = info;
                detail["url"] = json!(url);
                detail["reason"] = json!(reason);
                detail["linkedFrom"] = json!(pages);
                detail["linkedFromCount"] = json!(n);
                list.push(detail);
            }
        }
        Ok(Some(
            json!({"checked":checked,"broken":broken,"couldNotVerify":unknown,"notChecked":total-checked,"fromCache":cached,"brokenTargets":failures,"unverifiedTargets":unverified,"successfulFallbacks":recovered}),
        ))
    }
}

pub(crate) fn prepare_from_source(
    pages: &(impl crate::context::ContextAccess + ?Sized),
    config: &Value,
    (crawl, selection): (bool, Selection),
    cancel: Arc<AtomicBool>,
    cache: Option<Arc<LinkCache>>,
    mut progress: impl FnMut(Value),
    budget: &crate::resource::MemoryBudget,
) -> Result<Checks> {
    if config["external_links"]["enabled"] == false {
        return Ok(Checks(None, selection));
    }
    let db = crate::resource::scratch()?;
    db.create_collation("priority", crate::collation::compare)?;
    db.execute_batch("CREATE TABLE targets(id INTEGER PRIMARY KEY,url TEXT UNIQUE,n INTEGER,last TEXT,info TEXT);
        CREATE TABLE refs(target INTEGER,src TEXT);CREATE INDEX by_target ON refs(target);
        CREATE TABLE declarations(src TEXT PRIMARY KEY,data TEXT NOT NULL);
        CREATE TABLE queue(id INTEGER PRIMARY KEY,target INTEGER);")?;
    let mut fetcher = None;
    {
        let mut insert=db.prepare("INSERT INTO targets(url,n,last) VALUES(?1,1,?2)
            ON CONFLICT(url) DO UPDATE SET n=n+1,last=excluded.last WHERE last!=excluded.last RETURNING id")?;
        let mut refer = db.prepare("INSERT INTO refs VALUES(?1,?2)")?;
        for i in 0..pages.len() {
            if cancel.load(Ordering::Relaxed) {
                anyhow::bail!("aborted: Audit cancelled")
            }
            pages.with_context(i, |page| -> Result<()> {
                fetcher.get_or_insert_with(|| page.fetcher.clone());
                let mut declared = json!({});
                let mut markdown = Vec::new();
                if selection.llms {
                    declared["llms"] = rules::group2::inspect_llms(page, &mut markdown);
                }
                let same_as = if selection.same_as {
                    rules::group2::same_as(page)
                } else {
                    Vec::new()
                };
                page.check_parser_memory()?;
                let anchors = page
                    .links
                    .iter()
                    .filter(|l| selection.anchors && !l.is_internal)
                    .filter_map(|l| target(&l.href));
                let machine = markdown
                    .iter()
                    .chain(&same_as)
                    .filter_map(|r| r["target"].as_str().map(str::to_owned));
                for url in anchors.chain(machine) {
                    let mut result = insert.query([&url, page.url.as_str()])?;
                    if let Some(r) = result.next()? {
                        refer.execute(params![r.get::<_, i64>(0)?, page.url.as_str()])?;
                    }
                }
                if selection.llms || !same_as.is_empty() {
                    declared["markdown"] = Value::Array(markdown);
                    declared["sameAs"] = Value::Array(same_as);
                    db.prepare_cached("INSERT OR REPLACE INTO declarations VALUES(?1,?2)")?
                        .execute(params![
                            page.url.as_str(),
                            serde_json::to_string(&declared)?
                        ])?;
                }
                Ok(())
            })??;
        }
    }
    let options =
        crate::config::effective_rule_options(&config["rule_options"], "links-external-valid");
    let max = options["max_urls"].as_f64().unwrap_or(2000.) as usize;
    let n=db.execute("INSERT INTO queue(target) SELECT id FROM targets ORDER BY n DESC,url COLLATE priority,id LIMIT ?1",[i64::try_from(max).unwrap_or(i64::MAX)])?;
    let deadline = Instant::now()
        + Duration::from_secs_f64(if crawl {
            options["max_seconds"].as_f64().unwrap_or(300.)
        } else {
            30.
        });
    if n > 0 {
        progress(json!({"activity":format!("Checking {n} external links")}));
    }
    let workers = config["external_links"]["concurrency"]
        .as_f64()
        .unwrap_or(5.)
        .ceil()
        .max(1.) as usize;
    let workers = workers.min(budget.worker_capacity(false));
    let db = Mutex::new(db);
    let cursor = AtomicUsize::new(0);
    if let Some(fetcher) = &fetcher {
        let run = || -> Result<()> {
            loop {
                if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline || !budget.refresh()
                {
                    break;
                }
                let index = cursor.fetch_add(1, Ordering::Relaxed);
                if index >= n {
                    break;
                }
                let (id,url):(i64,String)=db.lock().unwrap().prepare_cached(
                    "SELECT t.id,t.url FROM queue q JOIN targets t ON q.target=t.id WHERE q.id=?1")?
                    .query_row([index+1],|r|Ok((r.get(0)?,r.get(1)?)))?;
                let cached = if config["_runtime"]["refresh"] == true {
                    None
                } else {
                    cache
                        .as_ref()
                        .and_then(|c| c.get(&url))
                        .filter(|s| *s < 400 || matches!(*s, 404 | 410))
                };
                let info = match fetcher.status_observation(&url, Some(deadline), None) {
                    Ok((page, head, method)) => {
                        let mut v = json!({"url":url,"status":page.status,"finalUrl":page.url.as_str(),"verdict":verdict(page.status,None),"classification":response_class(page.status),"headStatus":head,"method":method});
                        if page.redirect_chain.len() > 1 {
                            v["redirectChain"] = json!(page.redirect_chain);
                        }
                        if page.status == 429
                            || page.status == 503 && page.header("retry-after").is_some()
                        {
                            v["rateLimited"] = json!(true);
                        }
                        if cached.is_some() {
                            v["cached"] = json!(true);
                        }
                        v
                    }
                    Err(error) => {
                        let text = error.to_string();
                        if cancel.load(Ordering::Relaxed)
                            || Instant::now() >= deadline
                            || text.contains("abandoned:")
                            || text.contains("budget")
                        {
                            continue;
                        }
                        let fail = failure(&text);
                        json!({"url":url,"status":0,"classification":"no-response","headStatus":crate::context::rejected_head(&error),"method":crate::context::rejected_head(&error).map(|_|"GET"),"verdict":verdict(0,Some(fail)),"failure":fail})
                    }
                };
                db.lock()
                    .unwrap()
                    .prepare_cached("UPDATE targets SET info=?1 WHERE id=?2")?
                    .execute(params![serde_json::to_string(&info)?, id])?;
            }
            Ok(())
        };
        while cursor.load(Ordering::Relaxed) < n
            && Instant::now() < deadline
            && !cancel.load(Ordering::Relaxed)
        {
            std::thread::scope(|scope| -> Result<()> {
                let mut handles = Vec::new();
                for _ in 0..workers.min(n - cursor.load(Ordering::Relaxed).min(n)) {
                    budget.refresh();
                    let Some(lease) = budget.reserve() else { break };
                    let run = &run;
                    handles.push(std::thread::Builder::new().spawn_scoped(scope, move || {
                        let _lease = lease;
                        run()
                    })?);
                }
                if handles.is_empty() {
                    return Err(budget.exhausted());
                }
                for handle in handles {
                    handle
                        .join()
                        .map_err(|_| anyhow::anyhow!("External link worker failed"))??;
                }
                Ok(())
            })?;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("aborted: Audit cancelled")
    }
    progress(json!({"activity":null}));
    Ok(Checks(Some(db.into_inner().unwrap()), selection))
}
pub fn extras(check: &Value) -> Option<Value> {
    let linked = check["linkedFrom"].as_object()?;
    if check["enabled"] != true || linked.is_empty() {
        return None;
    }
    let results = check["results"].as_object()?;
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
    // Keep stable ties across batches in the same order as a full stable sort.
    let mut broken = Vec::new();
    let mut unverified = Vec::new();
    let mut recovered = Vec::new();
    let (mut failures, mut unknown, mut cached) = (0usize, 0usize, 0usize);
    for (url, info) in results {
        cached += usize::from(info["cached"] == true);
        let pages = linked
            .get(url)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let (rows, reason) = if info["verdict"] == "broken" {
            failures += 1;
            (&mut broken, broken_reason(info))
        } else if info["verdict"] != "ok" {
            unknown += 1;
            (&mut unverified, unverified_reason(info))
        } else if info["headStatus"].is_number() {
            (&mut recovered, "GET succeeded after HEAD".to_owned())
        } else {
            continue;
        };
        let mut detail = info.clone();
        detail["url"] = json!(url);
        detail["reason"] = json!(reason);
        detail["linkedFrom"] = json!(&pages[..pages.len().min(20)]);
        detail["linkedFromCount"] = json!(pages.len());
        rows.push(detail);
        if rows.len() == 1000 {
            rows.sort_by(order);
            rows.truncate(500);
        }
    }
    for rows in [&mut broken, &mut unverified, &mut recovered] {
        rows.sort_by(order);
        rows.truncate(500);
    }
    Some(json!({
        "checked": results.len(), "broken": failures, "couldNotVerify": unknown,
        "notChecked": check["notChecked"].as_array().map(Vec::len).unwrap_or(0),
        "fromCache": cached, "brokenTargets": broken, "unverifiedTargets": unverified, "successfulFallbacks":recovered
    }))
}
pub fn rule_result(context: &Context) -> Value {
    if !context.external_link_check.is_null() {
        return evaluate(context, &context.external_link_check);
    }
    let mut config = crate::config::default_config();
    config["rule_options"] = context.rule_options.clone();
    let budget = crate::resource::MemoryBudget::reader();
    let result = prepare_from_source(
        std::slice::from_ref(context),
        &config,
        (false, Selection::anchors()),
        Arc::new(AtomicBool::new(false)),
        None,
        |_| {},
        &budget,
    )
    .and_then(|checks| checks.page(context));
    match result {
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
    let mut observations = Vec::new();
    for url in &targets {
        let Some(info) = check["results"].get(url) else {
            skipped += 1;
            continue;
        };
        if observations.len() < 24 && (info["verdict"] != "ok" || info["headStatus"].is_number()) {
            observations.push(json!({"href":url,"statusCode":info["status"],"classification":info["classification"],"method":info["method"],"finalUrl":info["finalUrl"],"headStatus":info["headStatus"],"failure":info["failure"]}));
        }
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
    if !observations.is_empty() {
        details["destinationSamples"] = json!(observations);
        details["sourceUrl"] = json!(context.url);
    }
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
    } else if !unverified.is_empty() {
        rules::not_measured(
            id,
            format!("{verified} reachable external link(s){suffix}"),
            details,
            "could-not-verify",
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
    fn reuses_the_last_worker_when_its_lease_exactly_fits() -> Result<()> {
        #[derive(Default)]
        struct Cache(Mutex<Vec<std::thread::ThreadId>>);
        impl StatusCache for Cache {
            fn get(&self, _: &str) -> Option<u16> {
                self.0.lock().unwrap().push(std::thread::current().id());
                Some(200)
            }
            fn set(&self, _: &str, _: u16) {
                panic!("unexpected cache miss");
            }
        }

        let mut page = Context::from_html(
            "https://source.test/",
            "<a href='https://other.test/a'>A</a><a href='https://other.test/b'>B</a>",
        );
        let cache = Arc::new(Cache::default());
        page.fetcher = page.fetcher.with_status_cache(cache.clone());
        let budget = crate::resource::MemoryBudget::new(false, crate::resource::MIN_BYTES)?;
        let worker = budget.reserve().unwrap();
        let _held = budget.acquire("other work", budget.available())?;
        drop(worker);
        prepare_from_source(
            std::slice::from_ref(&page),
            &json!({}),
            (true, Selection::anchors()),
            Arc::new(AtomicBool::new(false)),
            None,
            |_| {},
            &budget,
        )?;
        let workers = cache.0.lock().unwrap();
        assert_eq!(workers.len(), 2);
        assert_eq!(workers[0], workers[1]);
        Ok(())
    }

    #[test]
    fn external_evidence_is_read_only_for_referenced_targets() -> Result<()> {
        let db = crate::resource::scratch()?;
        db.execute_batch("CREATE TABLE targets(url TEXT PRIMARY KEY,info TEXT)")?;
        let evidence = json!({"status":200,"verdict":"ok","evidence":"e".repeat(65536)});
        db.execute("INSERT INTO targets VALUES('https://external.example/',?1),('https://other.example/',?1)",[evidence.to_string()])?;
        let checks = Checks(Some(db), Selection::anchors());
        let mut page = Context::from_html(
            "https://example.com/",
            "<a href='https://external.example/'>External</a>",
        );
        page.external_link_check = std::sync::Arc::new(checks.page(&page)?);
        assert_eq!(
            page.external_link_check["results"],
            json!({"https://external.example/":evidence})
        );
        assert_eq!(rule_result(&page)["status"], "pass");
        Ok(())
    }

    #[test]
    fn owned_and_indexed_external_summaries_agree_across_batches() -> Result<()> {
        let db = crate::resource::scratch()?;
        db.execute_batch(
            r#"CREATE TABLE targets(id INTEGER PRIMARY KEY,url TEXT,n INTEGER,info TEXT);
             CREATE TABLE refs(target INTEGER,src TEXT);
             CREATE TABLE queue(id INTEGER PRIMARY KEY,target INTEGER);
             WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<1001)
             INSERT INTO targets SELECT i,printf('https://example.test/%04d',1002-i),1,
                 '{"verdict":"broken","status":404}' FROM seq;
             INSERT INTO refs SELECT id,'https://source.test/' FROM targets;
             INSERT INTO queue SELECT 1002-id,id FROM targets;"#,
        )?;
        let checks = Checks(Some(db), Selection::anchors());
        let owned = checks.owned(crate::resource::MemoryBudget::reader())?;
        let summary = extras(&owned).unwrap();
        assert_eq!(summary["broken"], 1001);
        assert_eq!(summary["brokenTargets"].as_array().unwrap().len(), 500);
        assert_eq!(Some(summary), checks.summary()?);
        Ok(())
    }

    #[test]
    fn mixed_external_errors_do_not_pass_as_reachable() {
        let ctx = Context::from_html(
            "https://example.test/",
            "<a href='https://other.test/a'>A</a><a href='https://other.test/b'>B</a>",
        );
        let result = evaluate(
            &ctx,
            &json!({"results":{
                "https://other.test/a":{"status":200,"verdict":"ok"},
                "https://other.test/b":{"status":400,"classification":"client-error","verdict":"blocked","method":"GET"}
            }}),
        );
        assert_ne!(result["status"], "pass");
        assert_eq!(
            result["details"]["destinationSamples"][0]["statusCode"],
            400
        );
    }
    #[test]
    fn http_summary_preserves_fallbacks_and_counts_destinations_separately() {
        let report=extras(&json!({"enabled":true,"results":{
            "https://example.test/a":{"status":405,"classification":"client-error","verdict":"blocked","method":"GET"},
            "https://example.test/b":{"status":200,"headStatus":405,"verdict":"ok","method":"GET"}
        },"linkedFrom":{"https://example.test/a":["/one","/two"],"https://example.test/b":["/two"]}})).unwrap();
        assert_eq!(report["broken"], 0);
        assert_eq!(report["couldNotVerify"], 1);
        assert_eq!(report["unverifiedTargets"][0]["linkedFromCount"], 2);
        assert_eq!(
            report["unverifiedTargets"][0]["classification"],
            "client-error"
        );
        assert_eq!(report["successfulFallbacks"][0]["headStatus"], 405);
    }

    #[test]
    fn classifications_preserve_unverified_readings() {
        assert_eq!(verdict(503, None), "blocked");
        assert_eq!(verdict(500, None), "blocked");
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
