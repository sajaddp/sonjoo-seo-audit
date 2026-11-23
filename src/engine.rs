use crate::{
    context::{validate_url, Context, Fetcher},
    rules,
};
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub fn registry() -> Vec<Value> {
    serde_json::from_str(include_str!("../reference/rules.json")).expect("pinned registry")
}
pub fn categories() -> Vec<Value> {
    serde_json::from_str(include_str!("../reference/categories.json")).expect("pinned categories")
}
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct AuditOptions {
    pub url: String,
    pub crawl: bool,
    pub max_pages: usize,
    pub concurrency: usize,
    pub timeout: u64,
    pub measure_cwv: bool,
    pub mobile: bool,
    pub simulate_interaction: bool,
    pub categories: Vec<String>,
    pub save: bool,
    pub staging: bool,
    pub refresh: bool,
    pub ignore_crawl_delay: bool,
    pub max_duration: Option<u64>,
}
impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            url: String::new(),
            crawl: false,
            max_pages: 10,
            concurrency: 3,
            timeout: 30000,
            measure_cwv: false,
            mobile: false,
            simulate_interaction: false,
            categories: vec![],
            save: true,
            staging: false,
            refresh: false,
            ignore_crawl_delay: false,
            max_duration: None,
        }
    }
}
impl AuditOptions {
    pub fn validate(&self) -> Result<()> {
        validate_url(&self.url)?;
        if !(1..=1000).contains(&self.max_pages) {
            bail!("maxPages must be between 1 and 1000");
        }
        if !(1..=20).contains(&self.concurrency) {
            bail!("concurrency must be between 1 and 20");
        }
        if !(1000..=120000).contains(&self.timeout) {
            bail!("timeout must be between 1000 and 120000");
        }
        if self
            .max_duration
            .is_some_and(|seconds| !(1..=86400).contains(&seconds))
        {
            bail!("maxDuration must be between 1 and 86400 seconds");
        }
        if self.measure_cwv || self.mobile || self.simulate_interaction {
            bail!("Browser measurements are not yet implemented in the native port; omit --render/--cwv/--mobile/--simulate-interaction");
        }
        Ok(())
    }
    pub fn profile(&self) -> Value {
        let mut profile = json!({"crawl":self.crawl,"maxPages":if self.crawl{self.max_pages}else{1},"concurrency":if self.crawl{self.concurrency}else{1},"timeout":self.timeout,"measureCwv":self.measure_cwv,"mobile":self.mobile,"simulateInteraction":self.simulate_interaction,"categories":self.categories,"scoringVersion":5,"enableRules":["*"],"disableRules":[]});
        if self.staging {
            profile["staging"] = json!(true);
        }
        profile
    }
}
fn aborted(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("aborted: Audit cancelled");
    }
    Ok(())
}
type RobotsGroup = (Vec<String>, Vec<(bool, String)>);
/// RFC 9309 longest path match and most specific user-agent group. Equal paths favor Allow.
pub fn robots_allowed(content: &str, url: &url::Url, agent: &str) -> bool {
    let mut groups: Vec<RobotsGroup> = vec![];
    let mut accepting = false;
    for raw in content.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let k = k.trim().to_lowercase();
        let v = v.trim();
        if k == "user-agent" {
            if !accepting {
                groups.push((vec![], vec![]));
            }
            accepting = true;
            groups.last_mut().unwrap().0.push(v.to_lowercase());
        } else if k == "allow" || k == "disallow" {
            accepting = false;
            if !v.is_empty() {
                if let Some(g) = groups.last_mut() {
                    g.1.push((k == "allow", v.to_string()));
                }
            }
        } else if k == "crawl-delay" {
            accepting = false;
        }
    }
    let agent = agent.to_lowercase();
    let group = groups
        .iter()
        .filter_map(|g| {
            g.0.iter()
                .filter_map(|a| {
                    if a == "*" {
                        Some(0)
                    } else if agent.starts_with(a) {
                        Some(a.len())
                    } else {
                        None
                    }
                })
                .max()
                .map(|n| (n, g))
        })
        .fold(None, |best: Option<(usize, &RobotsGroup)>, item| {
            if best.as_ref().is_none_or(|b| item.0 > b.0) {
                Some(item)
            } else {
                best
            }
        });
    let Some((_, g)) = group else { return true };
    let path = format!(
        "{}{}",
        url.path(),
        url.query().map(|q| format!("?{q}")).unwrap_or_default()
    );
    let mut best = (0, true);
    for (allow, p) in &g.1 {
        let specificity = p.len();
        let anchored = p.ends_with('$');
        let p = if anchored {
            &p[..p.len() - 1]
        } else {
            p.as_str()
        };
        let pattern = format!(
            "^{}{}",
            p.split('*')
                .map(regex::escape)
                .collect::<Vec<_>>()
                .join(".*"),
            if anchored { "$" } else { "" }
        );
        if Regex::new(&pattern).is_ok_and(|r| r.is_match(&path))
            && (specificity > best.0 || (specificity == best.0 && *allow))
        {
            best = (specificity, *allow);
        }
    }
    best.1
}
/// Crawl-delay belongs to the same most-specific robots group as Allow/Disallow.
/// The pinned reference honors at most ten seconds between starts on the entry host.
fn robots_requested_crawl_delay_ms(content: &str, agent: &str) -> Option<u64> {
    let mut groups: Vec<(Vec<String>, Option<f64>)> = Vec::new();
    let mut accepting = false;
    for raw in content.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        let field = field.trim().to_ascii_lowercase();
        let value = value.trim();
        if field == "user-agent" {
            if !accepting {
                groups.push((Vec::new(), None));
            }
            accepting = true;
            groups
                .last_mut()
                .unwrap()
                .0
                .push(value.to_ascii_lowercase());
        } else if field == "crawl-delay" {
            accepting = false;
            if let Some(group) = groups.last_mut() {
                let parsed = if value.is_empty() {
                    Some(0.)
                } else {
                    value.parse::<f64>().ok()
                };
                if let Some(seconds) = parsed.filter(|n| n.is_finite() && *n >= 0.) {
                    group.1 = Some(seconds);
                }
            }
        } else if field == "allow" || field == "disallow" {
            accepting = false;
        }
    }
    let agent = agent.to_ascii_lowercase();
    let mut best = None;
    let mut specificity = None;
    for (agents, delay) in groups {
        for a in agents {
            let length = if a == "*" {
                Some(0)
            } else if agent.starts_with(&a) {
                Some(a.len())
            } else {
                None
            };
            if let Some(length) = length {
                if specificity.is_none_or(|best| length > best) {
                    specificity = Some(length);
                    best = delay;
                }
            }
        }
    }
    best.filter(|n| *n > 0.)
        .map(|seconds| (seconds * 1000.).round() as u64)
}
fn robots_crawl_delay_ms(content: &str, agent: &str) -> Option<u64> {
    robots_requested_crawl_delay_ms(content, agent).map(|ms| ms.min(10000))
}
fn crawl_delay_ms(opts: &AuditOptions, robots: &str) -> u64 {
    if opts.ignore_crawl_delay || opts.staging || !opts.crawl {
        0
    } else {
        robots_crawl_delay_ms(robots, "seomatorbot").unwrap_or(0)
    }
}
/// Reserve a start while holding the host lock; cancellation/deadlines stay responsive.
fn wait_for_crawl_request(
    next: &Mutex<Instant>,
    delay_ms: u64,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
) -> Result<bool> {
    let mut next = next
        .lock()
        .map_err(|_| anyhow!("Crawl pacing lock poisoned"))?;
    loop {
        aborted(cancel)?;
        let now = Instant::now();
        if deadline.is_some_and(|d| now >= d) {
            return Ok(false);
        }
        if delay_ms == 0 || now >= *next {
            *next = now + Duration::from_millis(delay_ms);
            return Ok(true);
        }
        let remaining = next.saturating_duration_since(now);
        let remaining = deadline
            .map(|d| remaining.min(d.saturating_duration_since(now)))
            .unwrap_or(remaining);
        std::thread::sleep(remaining.min(Duration::from_millis(50)));
    }
}
/// Decode XML text without loading DTDs or expanding external entities.
fn decode_xml(value: &str) -> String {
    static CDATA: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(?s)<!\[CDATA\[(.*?)\]\]>").unwrap());
    static NUMERIC: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"&#(\d+);").unwrap());
    let value = CDATA
        .replace_all(value, "$1")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    let value = NUMERIC.replace_all(&value, |c: &regex::Captures<'_>| {
        c[1].parse::<u64>()
            .ok()
            .and_then(|n| char::from_u32((n % 65536) as u32))
            .unwrap_or('\u{fffd}')
            .to_string()
    });
    value.replace("&amp;", "&")
}
fn parse_sitemap_entries(xml: &str, source: &str) -> Vec<Value> {
    let tags = ["loc", "lastmod", "changefreq", "priority"].map(|tag| {
        (
            tag,
            Regex::new(&format!("(?is)<{tag}[^>]*>\\s*(.*?)\\s*</{tag}>")).unwrap(),
        )
    });
    let blocks = Regex::new(r"(?is)<url[\s>].*?</url>").unwrap();
    let mut entries = Vec::new();
    let numeric_prefix = Regex::new(r"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?").unwrap();
    for block in blocks.find_iter(xml) {
        let mut entry = json!({"source":source});
        for (tag, pattern) in &tags {
            if let Some(m) = pattern.captures(block.as_str()) {
                let value = decode_xml(m[1].trim());
                if *tag == "priority" {
                    if let Some(m) = numeric_prefix.find(&value) {
                        if let Ok(number) = m.as_str().parse::<f64>() {
                            if number.is_finite() {
                                entry[*tag] = json!(number);
                            }
                        }
                    }
                } else if !value.is_empty() {
                    entry[*tag] = json!(value);
                }
            }
        }
        if entry["loc"].is_string() {
            entries.push(entry);
        }
    }
    if entries.is_empty() {
        for m in tags[0].1.captures_iter(xml) {
            entries.push(json!({"loc":decode_xml(m[1].trim()),"source":source}));
        }
    }
    entries
}
fn supplement(ctx: &mut Context) {
    let root = ctx.url.join("/").unwrap();
    ctx.robots_txt = ctx
        .fetch_url(root.join("robots.txt").unwrap().as_str())
        .ok()
        .filter(|p| p.status == 200)
        .map(|p| p.html);
    let mut queue = VecDeque::from([root.join("sitemap.xml").unwrap().to_string()]);
    if let Some(r) = &ctx.robots_txt {
        for line in r.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("sitemap") {
                    if let Ok(u) = ctx.url.join(v.trim()) {
                        queue.push_back(u.to_string());
                    }
                }
            }
        }
    }
    let loc = Regex::new(r"(?is)<loc[^>]*>\s*(.*?)\s*</loc>").unwrap();
    let index_tag = Regex::new(r"(?i)<sitemapindex[\s>]").unwrap();
    let urlset_tag = Regex::new(r"(?i)<urlset[\s>]").unwrap();
    let mut seen = HashSet::new();
    while let Some(u) = queue.pop_front() {
        if !seen.insert(u.clone()) || seen.len() > 20 || ctx.sitemap_entries.len() >= 50_000 {
            continue;
        }
        let Ok(p) = ctx.fetch_url(&u) else { continue };
        if p.status != 200 {
            continue;
        }
        if ctx.sitemap_content.is_none() {
            ctx.sitemap_content = Some(p.html.clone());
        }
        let is_index = index_tag.is_match(&p.html);
        let urls = loc
            .captures_iter(&p.html)
            .map(|c| decode_xml(c[1].trim()))
            .collect::<Vec<_>>();
        if is_index {
            ctx.sitemap_documents
                .push(json!({"url":u,"urlCount":0,"bytes":p.bytes.len(),"isIndex":true}));
            queue.extend(urls);
        } else if urlset_tag.is_match(&p.html) {
            let entries = parse_sitemap_entries(&p.html, &u);
            ctx.sitemap_documents.push(
                json!({"url":u,"urlCount":entries.len(),"bytes":p.bytes.len(),"isIndex":false}),
            );
            for entry in entries.into_iter().take(50_000 - ctx.sitemap_entries.len()) {
                ctx.sitemap_urls
                    .push(entry["loc"].as_str().unwrap().to_string());
                ctx.sitemap_entries.push(entry);
            }
        }
    }
}
pub fn category_result(id: &str, results: Vec<Value>) -> Value {
    let mut counts = [0u64; 5];
    let (mut score, mut weight) = (0., 0.);
    for r in &results {
        let status = r["status"].as_str().unwrap_or("not-measured");
        if status == "not-measured" || r["weight"] == 0 {
            counts[3] += 1;
            continue;
        }
        if r["advisory"] == true {
            counts[4] += 1;
            continue;
        }
        let w = r["weight"].as_f64().unwrap_or(1.);
        score += match status {
            "pass" => 100.,
            "warn" => 50.,
            _ => 0.,
        } * w;
        weight += w;
        counts[match status {
            "pass" => 0,
            "warn" => 1,
            _ => 2,
        }] += 1;
    }
    let mut c = json!({"categoryId":id,"score":if weight>0.{(score/weight).round() as u64}else{0},"passCount":counts[0],"warnCount":counts[1],"failCount":counts[2],"notMeasuredCount":counts[3],"results":results});
    if counts[4] > 0 {
        c["advisoryCount"] = json!(counts[4]);
    }
    c
}
fn run_rules(ctx: &Context, opts: &AuditOptions) -> Vec<Value> {
    let mut all = vec![];
    all.extend(rules::group1::run_filtered(ctx, &opts.categories));
    all.extend(rules::group2::run_filtered(ctx, &opts.categories));
    all.extend(rules::group3::run_filtered(ctx, &opts.categories));
    all.extend(rules::group4::run_filtered(ctx, &opts.categories));
    let mut map = all
        .into_iter()
        .map(|r| (r["ruleId"].as_str().unwrap_or("").to_string(), r))
        .collect::<HashMap<_, _>>();
    registry()
        .iter()
        .filter(|m| {
            opts.categories.is_empty() || opts.categories.iter().any(|c| m["category"] == *c)
        })
        .map(|m| {
            let id = m["id"].as_str().unwrap();
            let mut r = if m["requiresRender"] == true && ctx.rendered_html.is_none() {
                rules::not_measured(
                    id,
                    "Needs a browser render: rerun with --render",
                    json!({"pageUrl":ctx.url.as_str()}),
                    "needs-render",
                )
            } else {
                map.remove(id).unwrap_or_else(|| {
                    rules::not_measured(
                        id,
                        "This rule has not been implemented in the Rust port",
                        Value::Null,
                        "unsupported",
                    )
                })
            };
            if r.get("weight").is_none() {
                r["weight"] = m["weight"].clone();
            }
            if m["advisory"] == true {
                r["advisory"] = json!(true);
            }
            if !r["details"].is_object() {
                r["details"] = json!({});
            }
            r["details"]["pageUrl"] = json!(ctx.url.as_str());
            r
        })
        .collect()
}
fn snapshot(c: &Context) -> Value {
    let mut p = json!({"og":{},"headings":c.select("h1,h2,h3,h4,h5,h6").into_iter().take(60).map(|e|json!({"level":e.value().name()[1..].parse::<u8>().unwrap_or(1),"text":e.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")})).collect::<Vec<_>>(),"metrics":{"wordCount":c.body_text().split_whitespace().count(),"internalLinks":c.links.iter().filter(|l|l.is_internal).count(),"externalLinks":c.links.iter().filter(|l|!l.is_internal).count(),"images":c.images.len(),"textRatio":if c.html.is_empty(){0.}else{(c.body_text().encode_utf16().count()as f64/c.html.encode_utf16().count()as f64*1000.).round()/10.}}});
    for (key, v) in [
        ("title", Some(c.text("title:not(svg title)"))),
        ("description", c.attr("meta[name=description]", "content")),
        ("canonical", c.attr("link[rel=canonical]", "href")),
        (
            "twitterCard",
            c.attr("meta[name='twitter:card']", "content"),
        ),
    ] {
        if let Some(v) = v.filter(|s| !s.trim().is_empty()) {
            p[key] = json!(v);
        }
    }
    for (key, prop) in [
        ("title", "og:title"),
        ("description", "og:description"),
        ("image", "og:image"),
        ("siteName", "og:site_name"),
        ("type", "og:type"),
    ] {
        if let Some(v) = c.attr(
            &format!("meta[property='{prop}'],meta[name='{prop}']"),
            "content",
        ) {
            p["og"][key] = json!(v);
        }
    }
    p
}

/// Only unscoped and Google-scoped X-Robots-Tag directives govern indexability.
pub fn google_directives(c: &Context) -> Vec<String> {
    let split = |s: &str| {
        s.to_lowercase()
            .split(|ch: char| ch == ',' || ch.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let mut tokens = c
        .select("meta[name=robots i],meta[name=googlebot i]")
        .iter()
        .filter_map(|m| m.value().attr("content"))
        .flat_map(split)
        .collect::<Vec<_>>();
    let mut agent = None;
    for segment in c.header("x-robots-tag").unwrap_or("").split(',') {
        let mut directive = segment;
        if let Some((name, body)) = segment.trim().split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            if ![
                "max-snippet",
                "max-image-preview",
                "max-video-preview",
                "unavailable_after",
            ]
            .contains(&name.as_str())
                && !name.contains(char::is_whitespace)
            {
                agent = Some(name);
                directive = body;
            }
        }
        if agent.as_deref().is_none_or(|a| a == "googlebot") {
            tokens.extend(split(directive));
        }
    }
    tokens
}
fn apply_caps(r: &mut Value, c: &Context, opts: &AuditOptions) {
    let mut caps = vec![];
    let mut waived = vec![];
    let subject = if opts.crawl {
        format!("the start page ({})", opts.url)
    } else {
        "this page".into()
    };
    let noindex = google_directives(c)
        .iter()
        .any(|t| t == "noindex" || t == "none");
    if noindex {
        caps.push(json!({"id":"noindex","ceiling":20,"reason":format!("A noindex directive (robots meta tag or X-Robots-Tag) keeps {subject} out of Google's index. {}",if opts.staging{"Remove it at launch."}else{"On a staging site that is expected: audit it with --staging."})}));
    }
    if !robots_allowed(c.robots_txt.as_deref().unwrap_or(""), &c.url, "googlebot") {
        caps.push(json!({"id":"robots-disallowed","ceiling":20,"reason":format!("robots.txt blocks Googlebot from fetching {subject}, so search engines cannot read its content. {}",if opts.staging{"Remove the Disallow rule that matches it at launch."}else{"Remove or narrow the Disallow rule that matches it, or audit a staging site with --staging."})}));
    }
    if opts.staging {
        waived = std::mem::take(&mut caps);
    }
    if !opts.crawl {
        let main = c.main_text();
        let words = Regex::new(r"[^a-zA-Z0-9_\s]")
            .unwrap()
            .replace_all(&main, " ")
            .split_whitespace()
            .count();
        let title = !c.text("title:not(svg title)").is_empty();
        let shell = ["#root", "#app", "#__next", "#__nuxt", "#__svelte"]
            .iter()
            .any(|s| {
                c.select(s).iter().any(|e| {
                    e.text().collect::<String>().trim().len() < 50
                        && e.child_elements().count() <= 2
                })
            });
        if !shell && words < 20 {
            let noun = if words == 1 { "word" } else { "words" };
            caps.push(if title{json!({"id":"thin-content","ceiling":49,"reason":format!("The page has {words} {noun} of main content: too little for a search engine to match to any query.")})}else{json!({"id":"empty-page","ceiling":30,"reason":format!("The page has no <title> and {words} {noun} of main content: nothing for a search engine to index.")})});
        } else if !title {
            caps.push(json!({"id":"no-title","ceiling":69,"reason":"The page has no <title>, which search engines use as the headline of its result; they will write one of their own."}));
        }
    }
    if !waived.is_empty() {
        r["waivedCaps"] = json!(waived);
    }
    let score = r["overallScore"].as_u64().unwrap_or(0);
    caps.retain(|c| c["ceiling"].as_u64().unwrap_or(100) < score);
    caps.sort_by_key(|c| c["ceiling"].as_u64().unwrap_or(100));
    if !caps.is_empty() {
        r["overallScore"] = caps[0]["ceiling"].clone();
        r["scoreCap"] = json!({"uncappedScore":score,"caps":caps});
    }
}
/// The callback receives a complete bounded RunState update; callers own persistence.
pub fn collect_pages(
    opts: &AuditOptions,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(Value),
) -> Result<Collected> {
    opts.validate()?;
    let start = Instant::now();
    let url = validate_url(&opts.url)?;
    let fetcher = Fetcher::new(&url, opts.timeout).with_cancel(cancel.clone());
    aborted(&cancel)?;
    let mut p = fetcher.fetch(url.as_str())?;
    p.url = url.clone();
    if p.status >= 400 {
        bail!("http-error: Site returned HTTP {}", p.status);
    }
    if !p
        .headers
        .get("content-type")
        .is_some_and(|c| c.contains("text/html") || c.contains("application/xhtml+xml"))
    {
        bail!("non-html: The URL did not return HTML");
    }
    let mut first = Context::from_page(p, fetcher.clone());
    supplement(&mut first);
    let mut pages = vec![first];
    let mut seen = HashSet::from([url.to_string()]);
    let mut attempted = 1;
    let mut failures = 0;
    let mut crawl_report = json!({"rateLimitedPages":0,"rateLimitedHosts":[],"notFetched":0,"abandonedHosts":[],"stoppedByDeadline":false,"crawlDelayApplied":null});
    if opts.crawl {
        let delay_ms = crawl_delay_ms(opts, pages[0].robots_txt.as_deref().unwrap_or(""));
        if delay_ms > 0 {
            let requested_ms = robots_requested_crawl_delay_ms(
                pages[0].robots_txt.as_deref().unwrap_or(""),
                "seomatorbot",
            )
            .unwrap_or(delay_ms);
            crawl_report["crawlDelayApplied"] = json!({"host":url.authority(),"delayMs":delay_ms,"requestedMs":requested_ms,"capped":requested_ms>delay_ms,"projectedMs":delay_ms*opts.max_pages.saturating_sub(1)as u64});
        }
        let next_request = Mutex::new(start + Duration::from_millis(delay_ms));
        let deadline = opts
            .max_duration
            .map(|seconds| start + Duration::from_secs(seconds));
        let mut queue: VecDeque<String> = pages[0]
            .links
            .iter()
            .filter(|l| l.is_internal)
            .map(|l| l.href.clone())
            .collect();
        while pages.len() < opts.max_pages && !queue.is_empty() {
            aborted(&cancel)?;
            if opts
                .max_duration
                .is_some_and(|s| start.elapsed().as_secs() >= s)
            {
                let pending = queue
                    .iter()
                    .filter_map(|u| validate_url(u).ok())
                    .filter(|u| {
                        !seen.contains(u.as_str())
                            && (opts.staging
                                || robots_allowed(
                                    pages[0].robots_txt.as_deref().unwrap_or(""),
                                    u,
                                    "seomatorbot",
                                ))
                    })
                    .map(|u| u.to_string())
                    .collect::<HashSet<_>>()
                    .len()
                    .min(opts.max_pages - pages.len());
                attempted += pending;
                failures += pending;
                crawl_report["notFetched"] =
                    json!(crawl_report["notFetched"].as_u64().unwrap_or(0) + pending as u64);
                crawl_report["stoppedByDeadline"] = json!(true);
                break;
            }
            let mut batch = vec![];
            while batch.len() < opts.concurrency && pages.len() + batch.len() < opts.max_pages {
                let Some(u) = queue.pop_front() else { break };
                let mut parsed = match validate_url(&u) {
                    Ok(u) => u,
                    Err(_) => continue,
                };
                parsed.set_fragment(None);
                if !seen.insert(parsed.to_string()) {
                    continue;
                }
                if !opts.staging
                    && !robots_allowed(
                        pages[0].robots_txt.as_deref().unwrap_or(""),
                        &parsed,
                        "seomatorbot",
                    )
                {
                    continue;
                }
                batch.push(parsed.to_string());
            }
            if batch.is_empty() {
                continue;
            }
            attempted += batch.len();
            let fetched = std::thread::scope(|scope| {
                batch
                    .iter()
                    .map(|u| {
                        let f = &fetcher;
                        let next_request=&next_request;
                        let cancel=&cancel;
                        scope.spawn(move || {
                            if !wait_for_crawl_request(next_request,delay_ms,cancel,deadline)? {
                                bail!("deadline: Crawl time budget reached before requesting this page");
                            }
                            f.fetch(u)
                        })
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| Err(anyhow!("Fetch worker panicked")))
                    })
                    .collect::<Vec<_>>()
            });
            for p in fetched {
                match p {
                    Ok(p)
                        if p.status < 400
                            && p.headers
                                .get("content-type")
                                .is_some_and(|t| t.contains("html")) =>
                    {
                        let mut c = Context::from_page(p, fetcher.clone());
                        c.robots_txt = pages[0].robots_txt.clone();
                        c.sitemap_content = pages[0].sitemap_content.clone();
                        c.sitemap_urls = pages[0].sitemap_urls.clone();
                        c.sitemap_entries = pages[0].sitemap_entries.clone();
                        c.sitemap_documents = pages[0].sitemap_documents.clone();
                        queue.extend(
                            c.links
                                .iter()
                                .filter(|l| l.is_internal && !seen.contains(&l.href))
                                .map(|l| l.href.clone()),
                        );
                        pages.push(c);
                    }
                    Ok(p) if matches!(p.status, 429 | 503) => {
                        failures += 1;
                        let host = p.url.authority().to_owned();
                        crawl_report["rateLimitedPages"] =
                            json!(crawl_report["rateLimitedPages"].as_u64().unwrap_or(0) + 1);
                        let hosts = crawl_report["rateLimitedHosts"].as_array_mut().unwrap();
                        if let Some(h) = hosts.iter_mut().find(|h| h["host"] == host) {
                            h["pages"] = json!(h["pages"].as_u64().unwrap_or(0) + 1);
                        } else {
                            hosts.push(json!({"host":host,"pages":1,"lastRetryAfterS":p.headers.get("retry-after").and_then(|s|s.parse::<u64>().ok())}));
                        }
                    }
                    Err(e) if e.to_string().contains("deadline:") => {
                        failures += 1;
                        crawl_report["notFetched"] =
                            json!(crawl_report["notFetched"].as_u64().unwrap_or(0) + 1);
                        crawl_report["stoppedByDeadline"] = json!(true);
                    }
                    _ => failures += 1,
                }
            }
            progress(
                json!({"phase":"crawling","crawl":{"crawled":pages.len(),"total":pages.len()+queue.len(),"discovered":seen.len()+queue.len(),"maxPages":opts.max_pages,"currentUrl":pages.last().unwrap().url.as_str(),"done":queue.is_empty()}}),
            );
        }
    }
    Ok(Collected {
        pages,
        attempted,
        failures,
        crawl_report,
    })
}

pub struct Collected {
    pub pages: Vec<Context>,
    pub attempted: usize,
    pub failures: usize,
    pub crawl_report: Value,
}
pub fn audit(
    opts: &AuditOptions,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(Value),
) -> Result<Value> {
    let collected = collect_pages(opts, cancel.clone(), &mut progress)?;
    analyze_contexts(opts, collected, cancel, progress)
}
pub fn analyze_contexts(
    opts: &AuditOptions,
    collected: Collected,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(Value),
) -> Result<Value> {
    let Collected {
        mut pages,
        attempted,
        failures,
        crawl_report,
    } = collected;
    if pages.is_empty() {
        bail!("Stored crawl has no pages");
    }
    let url = validate_url(&opts.url)?;
    let site=pages.iter().map(|p|{
        let mut sources=if p.url==url{vec!["entry"]}else{vec!["link"]};
        if pages.iter().any(|source|source.attr("link[rel=canonical]","href").and_then(|h|source.url.join(&h).ok()).is_some_and(|u|u==p.url)){sources.push("canonical");}
        if pages.iter().any(|source|source.sitemap_urls.iter().any(|u|*u==p.url.as_str())){sources.push("sitemap");}
        json!({"url":p.url.as_str(),"title":p.text("title:not(svg title)"),"html":p.html,"statusCode":p.status,"headers":p.headers,"discoverySources":sources})
    }).collect::<Vec<_>>();
    if opts.crawl {
        for p in &mut pages {
            p.site_pages = site.clone();
        }
    }
    let cats = categories()
        .into_iter()
        .filter(|c| opts.categories.is_empty() || opts.categories.iter().any(|s| *s == c["id"]))
        .collect::<Vec<_>>();
    let mut by_cat: HashMap<String, Vec<Value>> = HashMap::new();
    let registry = registry();
    let rule_categories = registry
        .iter()
        .map(|m| (m["id"].as_str().unwrap(), m["category"].as_str().unwrap()))
        .collect::<HashMap<_, _>>();
    for (i, c) in pages.iter().enumerate() {
        aborted(&cancel)?;
        let rs = run_rules(c, opts);
        for r in rs {
            let id = r["ruleId"].as_str().unwrap();
            let category = rule_categories
                .get(id)
                .copied()
                .expect("registered rule category");
            by_cat.entry(category.into()).or_default().push(r);
        }
        let values = cats
            .iter()
            .map(|cat| {
                let mut v = category_result(
                    cat["id"].as_str().unwrap(),
                    by_cat
                        .get(cat["id"].as_str().unwrap())
                        .cloned()
                        .unwrap_or_default(),
                );
                v["categoryName"] = cat["name"].clone();
                v["pages"] = json!(i + 1);
                v.as_object_mut().unwrap().remove("results");
                v
            })
            .collect::<Vec<_>>();
        progress(
            json!({"phase":"auditing","pages":{"completed":i+1,"total":pages.len(),"currentUrl":c.url.as_str()},"categories":values,"lastPageAt":now()}),
        );
    }
    let results = cats
        .iter()
        .map(|cat| {
            category_result(
                cat["id"].as_str().unwrap(),
                by_cat
                    .remove(cat["id"].as_str().unwrap())
                    .unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>();
    let sum = cats
        .iter()
        .zip(&results)
        .map(|(c, r)| c["weight"].as_f64().unwrap() * r["score"].as_f64().unwrap())
        .sum::<f64>();
    let weights = cats
        .iter()
        .map(|c| c["weight"].as_f64().unwrap())
        .sum::<f64>();
    let mut r = json!({"schemaVersion":4,"url":opts.url,"overallScore":if weights>0.{(sum/weights).round()as u64}else{0},"categoryResults":results,"timestamp":now(),"crawledPages":pages.len(),"run":opts.profile(),"coverage":{"pages":pages.iter().map(|p|p.url.as_str()).collect::<Vec<_>>(),"detail":"per-page"},"completionState":if failures>0{"completed-with-gaps"}else{"completed"}});
    if opts.crawl {
        let extras = crate::site::link_score_summary(&pages);
        r["extras"] = if extras["linkScores"]
            .as_object()
            .is_some_and(|m| !m.is_empty())
        {
            extras
        } else {
            json!({})
        };
        r["extras"]["crawl"] = crawl_report.clone();
        r["coverage"]["attempted"] = json!(attempted);
        r["coverage"]["measured"] = json!(pages.len());
        let not_fetched = crawl_report["notFetched"].as_u64().unwrap_or(0);
        let rate_limited = crawl_report["rateLimitedPages"].as_u64().unwrap_or(0);
        r["coverage"]["failed"] =
            json!((failures as u64).saturating_sub(not_fetched + rate_limited));
        if not_fetched > 0 {
            r["coverage"]["notFetched"] = json!(not_fetched);
        }
        if rate_limited > 0 {
            r["coverage"]["rateLimited"] = json!(rate_limited);
        }
    } else {
        r["page"] = snapshot(&pages[0]);
        r.as_object_mut().unwrap().remove("completionState");
    }
    apply_caps(&mut r, &pages[0], opts);
    Ok(r)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weights_and_registry_unique() {
        let rules = registry();
        assert_eq!(rules.len(), 398);
        assert_eq!(
            rules
                .iter()
                .map(|r| r["id"].as_str().unwrap())
                .collect::<HashSet<_>>()
                .len(),
            398
        );
        assert_eq!(
            categories()
                .iter()
                .map(|c| c["weight"].as_u64().unwrap())
                .sum::<u64>(),
            100
        );
    }
    #[test]
    fn score_excludes_advisory_and_unmeasured() {
        let r = category_result(
            "core",
            vec![
                json!({"status":"pass","weight":1}),
                json!({"status":"fail","weight":3}),
                json!({"status":"not-measured","weight":0}),
                json!({"status":"fail","weight":25,"advisory":true}),
            ],
        );
        assert_eq!(r["score"], 25);
        assert_eq!(r["notMeasuredCount"], 1);
        assert_eq!(r["advisoryCount"], 1);
    }
    #[test]
    fn robots_specific_allow() {
        let u = url::Url::parse("https://example.com/private/open").unwrap();
        assert!(robots_allowed(
            "User-agent: *\nDisallow: /private\nAllow: /private/open",
            &u,
            "Googlebot"
        ));
        assert!(!robots_allowed(
            "User-agent: *\nDisallow: /",
            &u,
            "Googlebot"
        ));
    }
    #[test]
    fn crawl_delay_uses_governing_group_and_caps_untrusted_values() {
        let robots="User-agent: *\nCrawl-delay: 1\nUser-agent: OtherBot\nCrawl-delay: 4\nUser-agent: SEOmator\nCrawl-delay: 99\nUser-agent: seomatorbot\nCrawl-delay: 0.025\n";
        assert_eq!(robots_crawl_delay_ms(robots, "SEOmatorBot"), Some(25));
        assert_eq!(robots_crawl_delay_ms(robots, "Googlebot"), Some(1000));
        assert_eq!(
            robots_crawl_delay_ms("User-agent: *\nCrawl-delay: 1000000000", "seomatorbot"),
            Some(10000)
        );
        assert_eq!(
            robots_crawl_delay_ms("User-agent: *\nCrawl-delay: NaN", "seomatorbot"),
            None
        );
        assert_eq!(
            robots_crawl_delay_ms("User-agent: *\nCrawl-delay: -1", "seomatorbot"),
            None
        );
        let mut opts = AuditOptions {
            crawl: true,
            ..AuditOptions::default()
        };
        assert_eq!(crawl_delay_ms(&opts, robots), 25);
        opts.ignore_crawl_delay = true;
        assert_eq!(crawl_delay_ms(&opts, robots), 0);
        opts.ignore_crawl_delay = false;
        opts.staging = true;
        assert_eq!(crawl_delay_ms(&opts, robots), 0);
    }
    #[test]
    fn crawl_pacer_spaces_starts_and_observes_cancellation_and_deadlines() {
        let next = Mutex::new(Instant::now());
        let cancel = AtomicBool::new(false);
        assert!(wait_for_crawl_request(&next, 25, &cancel, None).unwrap());
        let first = Instant::now();
        assert!(wait_for_crawl_request(&next, 25, &cancel, None).unwrap());
        assert!(first.elapsed() >= Duration::from_millis(24));
        assert!(!wait_for_crawl_request(&next, 25, &cancel, Some(Instant::now())).unwrap());
        cancel.store(true, Ordering::Relaxed);
        assert!(wait_for_crawl_request(&next, 25, &cancel, None).is_err());
    }
    #[test]
    fn noindex_caps_ignore_other_bots_but_obey_googlebot_and_staging() {
        let mut c=Context::from_html("https://example.com/","<title>Page</title><p>one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty</p>");
        c.headers
            .insert("x-robots-tag".into(), "bingbot: noindex".into());
        let mut r = json!({"overallScore":95});
        let mut opts = AuditOptions {
            url: c.url.to_string(),
            ..AuditOptions::default()
        };
        apply_caps(&mut r, &c, &opts);
        assert_eq!(r["overallScore"], 95);
        c.headers
            .insert("x-robots-tag".into(), "googlebot: noindex".into());
        let mut r = json!({"overallScore":95});
        apply_caps(&mut r, &c, &opts);
        assert_eq!(r["overallScore"], 20);
        assert_eq!(r["scoreCap"]["caps"][0]["id"], "noindex");
        opts.staging = true;
        let mut r = json!({"overallScore":95});
        apply_caps(&mut r, &c, &opts);
        assert_eq!(r["overallScore"], 95);
        assert_eq!(r["waivedCaps"][0]["id"], "noindex");
    }
    #[test]
    fn sitemap_metadata_keeps_duplicate_entries_and_decodes_xml() {
        let xml="<urlset><url><loc>https://example.com/?a=1&amp;b=2</loc><lastmod>2026-11-20</lastmod><changefreq>weekly</changefreq><priority>0.7</priority></url><url><loc><![CDATA[https://example.com/?a=1&b=2]]></loc></url></urlset>";
        let entries = parse_sitemap_entries(xml, "https://example.com/sitemap.xml");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["loc"], entries[1]["loc"]);
        assert_eq!(entries[0]["lastmod"], "2026-11-20");
        assert_eq!(entries[0]["changefreq"], "weekly");
        assert_eq!(entries[0]["priority"], 0.7);
        assert_eq!(entries[0]["source"], "https://example.com/sitemap.xml");
        assert_eq!(decode_xml("a&#38;b&amp;c&quot;d"), "a&b&c\"d");
    }
    #[test]
    fn run_profile_preserves_staging_and_bounds_duration() {
        let mut opts = AuditOptions {
            url: "https://example.com/".into(),
            ..AuditOptions::default()
        };
        assert!(opts.profile().get("staging").is_none());
        opts.staging = true;
        assert_eq!(opts.profile()["staging"], true);
        opts.max_duration = Some(0);
        assert!(opts.validate().is_err());
        opts.max_duration = Some(86401);
        assert!(opts.validate().is_err());
        opts.max_duration = Some(1);
        assert!(opts.validate().is_ok());
    }
    #[test]
    fn deadline_marks_queued_pages_as_coverage_gaps() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let n = stream.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                let path = request.split_whitespace().nth(1).unwrap();
                let (status, body, content_type) = match path {
                    "/" => {
                        std::thread::sleep(Duration::from_millis(1100));
                        (
                            "200 OK",
                            "<html><body><a href='/next'>Next</a></body></html>",
                            "text/html",
                        )
                    }
                    "/robots.txt" => ("200 OK", "User-agent: *\nDisallow:\n", "text/plain"),
                    _ => ("404 Not Found", "", "text/plain"),
                };
                let response=format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        let opts = AuditOptions {
            url: format!("http://{address}/"),
            crawl: true,
            max_pages: 2,
            max_duration: Some(1),
            ..AuditOptions::default()
        };
        let collected = collect_pages(&opts, Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        server.join().unwrap();
        assert_eq!(collected.pages.len(), 1);
        assert_eq!(collected.attempted, 2);
        assert_eq!(collected.failures, 1);
    }
}
