use crate::{
    context::{validate_url, Context, Fetcher},
    rules,
};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock,
    },
};
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn readable_key(key: &str) -> String {
    key.split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().unwrap().to_uppercase().collect::<String>() + chars.as_str()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) const ADVISORY_SCORING_VERSION: u64 = 7;
pub(crate) const PRIOR_SCORING_VERSION: u64 = 8;
pub(crate) const EVIDENCE_SCORING_VERSION: u64 = 9;
pub(crate) const APPLICABILITY_SCORING_VERSION: u64 = 10;
pub(crate) const SCORING_VERSION: u64 = EVIDENCE_SCORING_VERSION;

pub(crate) fn is_evidence_category(id: &str) -> bool {
    matches!(id, "eeat" | "geo")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuleDefinition {
    pub(crate) id: &'static str,
    pub(crate) category: &'static str,
    weight: u64,
    name: String,
    description: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    requires_render: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    advisory: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) options: Option<serde_json::Map<String, Value>>,
}

impl RuleDefinition {
    pub(crate) fn contributes_to_score(&self) -> bool {
        !self.advisory && self.weight > 0
    }
}

pub(crate) fn rule_definitions() -> &'static [RuleDefinition] {
    static DEFINITIONS: LazyLock<Vec<RuleDefinition>> = LazyLock::new(|| {
        let options: Value = serde_json::from_str(include_str!("../assets/audit/options.json"))
            .expect("valid audit options");
        include_str!("../assets/audit/checks.tsv")
            .lines()
            .map(|line| {
                let mut columns = line.split('\t');
                let id = columns.next().expect("check id");
                let category = columns.next().expect("check category");
                let weight = columns
                    .next()
                    .expect("check weight")
                    .parse()
                    .expect("numeric weight");
                let flags = columns.next().expect("check flags");
                let key = id
                    .strip_prefix(category)
                    .and_then(|key| key.strip_prefix('-'))
                    .unwrap_or(id);
                let (name, description) = if id == "schema-present" {
                    (
                        "Structured data presence".to_owned(),
                        "Check whether the page includes JSON-LD, Microdata, or RDFa.".to_owned(),
                    )
                } else {
                    let name = readable_key(key);
                    let description =
                        format!("Measure {} for the audited page.", name.to_lowercase());
                    (name, description)
                };
                let options =
                    options
                        .get(id)
                        .and_then(Value::as_object)
                        .cloned()
                        .map(|mut specs| {
                            for (key, spec) in &mut specs {
                                spec["description"] = json!(readable_key(key));
                            }
                            specs
                        });
                RuleDefinition {
                    id,
                    category,
                    weight,
                    name,
                    description,
                    requires_render: flags.contains('B'),
                    advisory: flags.contains('A'),
                    options,
                }
            })
            .collect()
    });
    &DEFINITIONS
}

pub fn registry() -> Vec<Value> {
    static REGISTRY_JSON: LazyLock<Vec<Value>> =
        LazyLock::new(|| rule_definitions().iter().map(|rule| json!(rule)).collect());
    REGISTRY_JSON.clone()
}

#[derive(Serialize)]
struct CategoryDefinition {
    id: &'static str,
    name: &'static str,
    description: String,
    weight: u64,
}

fn category_definitions() -> &'static [CategoryDefinition] {
    static DEFINITIONS: LazyLock<Vec<CategoryDefinition>> = LazyLock::new(|| {
        include_str!("../assets/audit/areas.tsv")
            .lines()
            .map(|line| {
                let mut columns = line.split('\t');
                let id = columns.next().expect("category id");
                let name = columns.next().expect("category name");
                let weight = columns
                    .next()
                    .expect("category weight")
                    .parse()
                    .expect("numeric weight");
                CategoryDefinition {
                    id,
                    name,
                    description: format!("Checks for {}.", name.to_lowercase()),
                    weight,
                }
            })
            .collect()
    });
    &DEFINITIONS
}

pub fn categories() -> Vec<Value> {
    category_definitions()
        .iter()
        .map(|category| json!(category))
        .collect()
}
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct AuditOptions {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub seed_urls: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub invalid_seeds: Vec<Value>,
    pub crawl: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discover_sitemaps: Option<bool>,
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
            question: None,
            seed_urls: vec![],
            invalid_seeds: vec![],
            crawl: false,
            discover_sitemaps: None,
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
        if self.discover_sitemaps == Some(true) && (!self.crawl || !self.seed_urls.is_empty()) {
            bail!("Sitemap discovery requires a linked website crawl.");
        }
        if !self.seed_urls.is_empty() {
            if !self.crawl || self.seed_urls.len() > self.max_pages || self.seed_urls.len() > 1000 {
                bail!("List mode needs a crawl with capacity for all seeds (up to 1,000).");
            }
            for url in &self.seed_urls {
                validate_url(url)?;
            }
        }
        if self
            .question
            .as_ref()
            .is_some_and(|q| q.trim().is_empty() || q.chars().count() > 500)
        {
            bail!("question must be between 1 and 500 characters");
        }
        if !(1..=crate::crawler::MAX_CRAWL_PAGES).contains(&self.max_pages) {
            bail!(
                "maxPages must be between 1 and {}",
                crate::crawler::MAX_CRAWL_PAGES
            );
        }
        if !(1..=20).contains(&self.concurrency) {
            bail!("concurrency must be between 1 and 20");
        }
        if !(1000..=300000).contains(&self.timeout) {
            bail!("timeout must be between 1000 and 300000");
        }
        if self
            .max_duration
            .is_some_and(|seconds| !(1..=86400).contains(&seconds))
        {
            bail!("maxDuration must be between 1 and 86400 seconds");
        }
        Ok(())
    }
    pub fn profile(&self) -> Value {
        let mut profile = json!({"crawl":self.crawl,"maxPages":if self.crawl{self.max_pages}else{1},"concurrency":if self.crawl{self.concurrency}else{1},"timeout":self.timeout,"measureCwv":self.measure_cwv,"mobile":self.mobile,"simulateInteraction":self.simulate_interaction,"categories":self.categories,"scoringVersion":SCORING_VERSION,"enableRules":["*"],"disableRules":[]});
        if self.staging {
            profile["staging"] = json!(true);
        }
        if self.ignore_crawl_delay {
            profile["ignoreCrawlDelay"] = json!(true);
        }
        if let Some(question) = &self.question {
            profile["question"] = json!(question);
        }
        if let Some(seconds) = self.max_duration {
            profile["maxDuration"] = json!(seconds);
        }
        profile
    }

    pub(crate) fn sitemap_discovery_enabled(&self, config: &Value) -> bool {
        self.crawl
            && self.seed_urls.is_empty()
            && self.discover_sitemaps.unwrap_or_else(|| {
                config["crawler"]["discover_sitemaps"]
                    .as_bool()
                    .unwrap_or(false)
            })
    }
}
#[cfg(test)]
#[test]
fn sitemap_discovery_is_opt_in_for_linked_crawls_and_overrides_project_defaults() {
    let mut options = AuditOptions {
        url: "https://example.com/".into(),
        crawl: true,
        ..Default::default()
    };
    assert!(!options.sitemap_discovery_enabled(&crate::config::default_config()));
    let config = json!({"crawler":{"discover_sitemaps":true}});
    assert!(options.sitemap_discovery_enabled(&config));
    options.discover_sitemaps = Some(false);
    assert!(!options.sitemap_discovery_enabled(&config));
    options.seed_urls.push(options.url.clone());
    options.discover_sitemaps = Some(true);
    assert!(!options.sitemap_discovery_enabled(&config));
    assert!(options.validate().is_err());
}

fn aborted(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("aborted: Audit cancelled");
    }
    Ok(())
}
pub fn robots_allowed(content: &str, url: &url::Url, agent: &str) -> bool {
    crate::crawler::RobotsMatcher::new(content, agent).is_allowed(url.as_str())
}

#[derive(Clone, Default)]
struct CategoryScore {
    weighted_score: f64,
    total_weight: f64,
    passed: u64,
    warned: u64,
    failed: u64,
    not_measured: u64,
    advisory: u64,
}

impl CategoryScore {
    fn calculate(results: &[Value]) -> Self {
        let mut summary = Self::default();
        for row in results {
            summary.record(row);
        }
        summary
    }

    fn record(&mut self, row: &Value) {
        let status = row["status"].as_str().unwrap_or("not-measured");
        if status == "not-measured" {
            self.not_measured += 1;
            return;
        }
        if row["advisory"] == true {
            self.advisory += 1;
            return;
        }
        if row["weight"] == 0 {
            self.not_measured += 1;
            return;
        }
        let row_weight = row["weight"].as_f64().unwrap_or(1.);
        self.weighted_score += match status {
            "pass" => {
                self.passed += 1;
                100.
            }
            "warn" => {
                self.warned += 1;
                50.
            }
            _ => {
                self.failed += 1;
                0.
            }
        } * row_weight;
        self.total_weight += row_weight;
    }

    fn score(&self) -> u64 {
        if self.total_weight > 0. {
            (self.weighted_score / self.total_weight).round() as u64
        } else {
            0
        }
    }

    fn has_scored_results(&self) -> bool {
        self.passed > 0 || self.warned > 0 || self.failed > 0
    }

    fn into_report(self, id: &str, results: Option<Vec<Value>>) -> Value {
        let score = (!is_evidence_category(id)).then(|| self.score());
        let mut report = json!({
            "categoryId": id, "score": score, "passCount": self.passed,
            "warnCount": self.warned, "failCount": self.failed, "notMeasuredCount": self.not_measured,
        });
        if let Some(results) = results {
            report["results"] = Value::Array(results);
        }
        if self.advisory > 0 {
            report["advisoryCount"] = json!(self.advisory);
        }
        report
    }
}

pub fn category_result(id: &str, results: Vec<Value>) -> Value {
    CategoryScore::calculate(&results).into_report(id, Some(results))
}

pub(crate) fn category_has_scored_results(category: &Value) -> bool {
    ["passCount", "warnCount", "failCount"]
        .iter()
        .any(|key| category[*key].as_u64().is_some_and(|count| count > 0))
}

fn run_rules(
    ctx: &Context,
    opts: &AuditOptions,
    active_rules: &[&'static RuleDefinition],
    cli_progress: bool,
    last_category_update: &mut Option<std::time::Instant>,
    progress: &mut dyn FnMut(Value),
    mut scientific: Option<&mut scoring::PageScore>,
) -> Result<Vec<(&'static RuleDefinition, Value)>> {
    let mut results = vec![];
    for category in category_definitions() {
        if ctx.fetcher.cancelled() {
            bail!("aborted: Audit cancelled");
        }
        let id = category.id;
        if !opts.categories.is_empty() && !opts.categories.iter().any(|selected| selected == id) {
            continue;
        }
        let selected_rules = active_rules
            .iter()
            .copied()
            .filter(|rule| rule.category == id)
            .collect::<Vec<_>>();
        if cli_progress {
            progress(
                json!({"event":"category-start","categoryId":id,"categoryName":category.name}),
            );
        }
        if selected_rules.is_empty() {
            continue;
        }
        let selected = [id.to_owned()];
        let all = rules::group1::run_filtered(ctx, &selected)
            .into_iter()
            .chain(rules::group2::run_filtered(ctx, &selected))
            .chain(rules::group3::run_filtered(ctx, &selected))
            .chain(rules::group4::run_filtered(ctx, &selected));
        let mut raw = HashMap::new();
        for result in all {
            let Some(rule_id) = result["ruleId"].as_str() else {
                bail!("Rule in category {id} returned a result without a rule ID");
            };
            let Some(rule) = selected_rules.iter().find(|rule| rule.id == rule_id) else {
                continue;
            };
            if raw.insert(rule.id, result).is_some() {
                bail!(
                    "Rule {} returned duplicate results for {}",
                    rule.id,
                    ctx.url
                );
            }
        }
        if let Some(bodies) = &ctx.crawl_bodies {
            bodies.check()?;
        }
        ctx.fetcher.check_body_staging()?;
        let mut rows = vec![];
        for rule in &selected_rules {
            let rule_id = rule.id;
            let mut row = if rule.requires_render && ctx.rendered_html.is_none() {
                rules::not_measured(
                    rule_id,
                    if opts.measure_cwv {
                        "The browser render failed for this page"
                    } else {
                        "Needs a browser render: rerun with --render"
                    },
                    json!({"pageUrl":ctx.url.as_str()}),
                    if opts.measure_cwv {
                        "could-not-verify"
                    } else {
                        "needs-render"
                    },
                )
            } else {
                raw.remove(rule_id).unwrap_or_else(|| {
                    rules::not_measured(
                        rule_id,
                        "This rule has not been implemented in the Rust port",
                        Value::Null,
                        "unsupported",
                    )
                })
            };
            if row.get("weight").is_none() {
                row["weight"] = json!(rule.weight);
            }
            if rule.advisory {
                row["advisory"] = json!(true);
            }
            if !row["details"].is_object() {
                row["details"] = json!({});
            }
            row["details"]["pageUrl"] = json!(ctx.url.as_str());
            if let Some(page) = scientific.as_deref_mut() {
                page.record(rule_id, &mut row);
            }
            if cli_progress {
                progress(
                    json!({"event":"rule-complete","ruleId":rule_id,"ruleName":rule.name,"result":row}),
                );
            }
            rows.push(row);
        }
        if cli_progress {
            progress(
                json!({"event":"category-complete","categoryId":id,"categoryName":category.name,"result":category_result(id,rows.clone())}),
            );
        } else if last_category_update
            .is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(1))
        {
            *last_category_update = Some(std::time::Instant::now());
            progress(json!({"lastCheckedCategory":category.name}));
        }
        results.extend(selected_rules.into_iter().zip(rows));
    }
    Ok(results)
}
fn snapshot(c: &Context) -> Value {
    fn clean(value: &str, limit: usize) -> Option<String> {
        let value = crate::context::normalize_whitespace(value);
        if value.is_empty() {
            return None;
        }
        let units = value.encode_utf16().collect::<Vec<_>>();
        Some(if units.len() > limit {
            format!("{}…", String::from_utf16_lossy(&units[..limit - 1]))
        } else {
            value
        })
    }
    let body = c.body_text();
    let mut p = json!({"og":{},"headings":c.select("h1,h2,h3,h4,h5,h6").into_iter().take(60).map(|e|json!({"level":e.value().name()[1..].parse::<u8>().unwrap_or(1),"text":clean(&e.text().collect::<String>(),120).unwrap_or_else(||"(empty)".into())})).collect::<Vec<_>>(),"metrics":{"wordCount":if body.is_empty(){0}else{body.split(' ').count()},"internalLinks":c.links.iter().filter(|l|l.is_internal).count(),"externalLinks":c.links.iter().filter(|l|!l.is_internal).count(),"images":c.images.len(),"textRatio":if c.html.is_empty(){0.}else{(body.encode_utf16().count()as f64/c.html.encode_utf16().count()as f64*1000.).round()/10.}}});
    let ratio = p["metrics"]["textRatio"].as_f64().unwrap();
    if ratio.fract() == 0. {
        p["metrics"]["textRatio"] = json!(ratio as u64);
    }
    let title = c.document_title();
    for (key, value) in [
        ("title", title),
        ("description", c.attr("meta[name=description]", "content")),
        ("canonical", c.attr("link[rel=canonical]", "href")),
        (
            "twitterCard",
            c.attr("meta[name='twitter:card']", "content"),
        ),
    ] {
        if let Some(value) = value.and_then(|v| clean(&v, 300)) {
            p[key] = json!(value);
        }
    }
    for (key, property) in [
        ("title", "og:title"),
        ("description", "og:description"),
        ("image", "og:image"),
        ("siteName", "og:site_name"),
        ("type", "og:type"),
    ] {
        let preferred = format!("meta[property='{property}']");
        let fallback = format!("meta[name='{property}']");
        let node = c
            .select(&preferred)
            .into_iter()
            .next()
            .or_else(|| c.select(&fallback).into_iter().next());
        if let Some(value) = node
            .and_then(|e| e.value().attr("content"))
            .and_then(|v| clean(v, 300))
        {
            p["og"][key] = json!(value);
        }
    }
    p
}
const ROBOTS_ARGUMENTS: [&str; 4] = [
    "max-snippet",
    "max-image-preview",
    "max-video-preview",
    "unavailable_after",
];

pub(crate) fn robots_directive_tokens(content: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for segment in content.split(',') {
        let lower = segment.to_ascii_lowercase();
        let mut words = lower.split_whitespace().peekable();
        while let Some(word) = words.next() {
            let (name, mut value) = word.split_once(':').unwrap_or((word, ""));
            if value.is_empty() && !word.ends_with(':') {
                if let Some(next) = words.peek().and_then(|next| next.strip_prefix(':')) {
                    words.next();
                    value = next;
                } else {
                    tokens.push(word.to_owned());
                    continue;
                }
            }
            if ROBOTS_ARGUMENTS.contains(&name) {
                if name == "unavailable_after" {
                    // Dates can include spaces and commas; standalone flags
                    // after a date need a comma separator.
                    break;
                }
                if value.is_empty() {
                    words.next();
                }
            }
        }
    }
    tokens
}

// A crawler prefix scopes the remaining directives in the same HTTP field.
pub(crate) fn robots_header_values(header: &str) -> impl Iterator<Item = (Option<&str>, &str)> {
    header.lines().flat_map(|field| {
        let mut agent = None;
        field.split(',').map(move |segment| {
            let segment = segment.trim();
            if let Some((name, directive)) = segment.split_once(':') {
                let name = name.trim();
                if !name.is_empty()
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_-*".contains(&byte))
                    && !ROBOTS_ARGUMENTS
                        .iter()
                        .any(|known| name.eq_ignore_ascii_case(known))
                {
                    agent = Some(name);
                    return (agent, directive.trim());
                }
            }
            (agent, segment)
        })
    })
}

pub(crate) fn google_header_directives(header: &str) -> Vec<String> {
    robots_header_values(header)
        .filter(|(agent, _)| agent.is_none_or(|name| name.eq_ignore_ascii_case("googlebot")))
        .flat_map(|(_, directive)| robots_directive_tokens(directive))
        .collect()
}

/// Only unscoped and Google-scoped X-Robots-Tag directives govern indexability.
pub fn google_directives(c: &Context) -> Vec<String> {
    let mut tokens = c
        .select("meta[name=robots i],meta[name=googlebot i]")
        .iter()
        .filter_map(|m| m.value().attr("content"))
        .flat_map(robots_directive_tokens)
        .collect::<Vec<_>>();
    tokens.extend(google_header_directives(
        c.header("x-robots-tag").unwrap_or(""),
    ));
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
        let rendered = c
            .rendered_html
            .as_ref()
            .map(|html| Context::from_html(c.url.as_str(), html));
        let page = rendered.as_ref().unwrap_or(c);
        let words = page
            .main_text_with_block_boundaries()
            .unicode_words()
            .count();
        let title = page.document_title().is_some_and(|title| !title.is_empty());
        let shell = c.rendered_html.is_none()
            && ["#root", "#app", "#__next", "#__nuxt", "#__svelte"]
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
pub(crate) mod pipeline;
mod runtime;
mod scoring;
mod spooled;
pub use pipeline::SpoolCollected;
pub use runtime::{
    analyze_contexts, analyze_contexts_configured, analyze_spooled_contexts, audit,
    audit_configured, audit_spooled, collect_journal_snapshot, collect_pages,
    collect_pages_configured, collect_pages_with_journal, Collected, JournalCollection,
};
pub(crate) use spooled::parse_row as parse_preserved_row;
pub use spooled::{SpooledAudit, SpooledRows};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adding_only_advisory_rules_never_adds_a_scored_category() {
        let html = format!(
            "<title>A useful guide</title><main><p>{}</p></main>",
            "Substantial content helps readers understand an actual topic. ".repeat(80)
        );
        for crawl in [false, true] {
            let opts = AuditOptions {
                url: "https://example.com/".into(),
                crawl,
                ..Default::default()
            };
            let run = |advisory: bool| {
                let mut config = crate::config::default_config();
                config["external_links"]["enabled"] = json!(false);
                config["rules"]["enable"] = if advisory {
                    json!(["content-word-count", "core-canonical-fragment"])
                } else {
                    json!(["content-word-count"])
                };
                let collected = Collected {
                    pages: vec![Context::from_html(&opts.url, &html)],
                    attempted: 1,
                    page_records: if crawl {
                        vec![json!({"url":opts.url,"depth":0,"statusCode":200})]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                };
                analyze_contexts_configured(
                    &opts,
                    &config,
                    collected,
                    Arc::new(AtomicBool::new(false)),
                    |_| {},
                )
                .unwrap()
            };
            let a = run(false);
            let b = run(true);
            assert_eq!(a["overallScore"], b["overallScore"]);
            let category = |audit: &Value, id: &str| {
                audit["categoryResults"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|c| c["categoryId"] == id)
                    .cloned()
                    .unwrap()
            };
            assert_eq!(category(&a, "content"), category(&b, "content"));
            assert_eq!(category(&b, "core")["results"][0]["advisory"], true);
            assert_eq!(b["ruleCoverage"]["selectedRules"], 2);
        }
    }
    #[test]
    fn weights_and_registry_unique() {
        let rs = registry();
        assert_eq!(rs.len(), 398);
        assert_eq!(
            rs.iter()
                .map(|r| r["id"].as_str().unwrap())
                .collect::<HashSet<_>>()
                .len(),
            398
        );
        let evidence_rules = rs
            .iter()
            .filter(|row| row["category"].as_str().is_some_and(is_evidence_category))
            .collect::<Vec<_>>();
        assert_eq!(evidence_rules.len(), 29);
        assert!(evidence_rules
            .iter()
            .all(|row| row["weight"] == 0 && row["advisory"] == true));
        let categories = categories();
        let (evidence, scored): (Vec<_>, Vec<_>) = categories
            .iter()
            .partition(|row| row["id"].as_str().is_some_and(is_evidence_category));
        assert_eq!(evidence.len(), 2);
        assert!(evidence.iter().all(|row| row["weight"] == 0));
        assert_eq!(
            scored
                .iter()
                .map(|row| row["weight"].as_u64().unwrap())
                .sum::<u64>(),
            95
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
    fn evidence_categories_preserve_findings_without_changing_scores() {
        let url = "https://example.com/";
        let html = format!(
            "<title>Field notes</title><main><h1>Field notes</h1><p>{}</p></main>",
            "The field journal follows the seasonal growth of seedlings. ".repeat(80)
        );
        for crawl in [false, true] {
            let run = |categories| {
                let opts = AuditOptions {
                    url: url.into(),
                    crawl,
                    categories,
                    ..Default::default()
                };
                let mut config = crate::config::default_config();
                config["external_links"]["enabled"] = json!(false);
                config["rules"]["enable"] = json!([
                    "content-word-count",
                    "eeat-affiliate-disclosure",
                    "eeat-author-byline",
                    "eeat-trust-signals",
                    "eeat-ymyl-detection",
                    "geo-content-structure",
                    "geo-semantic-html",
                ]);
                let collected = Collected {
                    pages: vec![Context::from_html(url, &html)],
                    attempted: 1,
                    page_records: if crawl {
                        vec![json!({"url":url,"depth":0,"statusCode":200})]
                    } else {
                        Vec::new()
                    },
                    ..Default::default()
                };
                analyze_contexts_configured(&opts, &config, collected, Arc::default(), |_| {})
                    .unwrap()
            };
            let scored = run(vec!["content".into()]);
            let with_evidence = run(vec!["content".into(), "eeat".into(), "geo".into()]);
            assert!(scored["overallScore"].is_number());
            assert_eq!(with_evidence["overallScore"], scored["overallScore"]);
            let evidence = run(vec!["eeat".into(), "geo".into()]);
            assert_eq!(evidence["run"]["scoringVersion"], 9);
            assert_eq!(evidence["overallScore"], Value::Null);
            assert_eq!(evidence["ruleCoverage"]["measuredResults"], 0);
            for category in evidence["categoryResults"].as_array().unwrap() {
                assert_eq!(category["score"], Value::Null);
                assert_eq!(category["passCount"], 0);
                assert_eq!(category["warnCount"], 0);
                assert_eq!(category["failCount"], 0);
                let expected_advisory = if category["categoryId"] == "eeat" {
                    1
                } else {
                    2
                };
                assert_eq!(category["advisoryCount"], expected_advisory);
                for row in category["results"].as_array().unwrap() {
                    assert_eq!(row["advisory"], true);
                    assert_eq!(row["weight"], 0);
                    assert_eq!(row["score"], Value::Null);
                    if row["ruleId"] == "eeat-trust-signals" {
                        assert_eq!(row["status"], "not-measured");
                        assert_eq!(row["reason"], "not-applicable");
                    }
                }
            }
        }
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
    fn noindex_caps_ignore_other_bots_but_obey_googlebot_and_staging() {
        let mut c=Context::from_html("https://example.com/","<title>Page</title><p>one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty</p>");
        let mut opts = AuditOptions {
            url: c.url.to_string(),
            ..Default::default()
        };
        c.headers
            .insert("x-robots-tag".into(), "bingbot: noindex".into());
        let mut r = json!({"overallScore":95});
        apply_caps(&mut r, &c, &opts);
        assert_eq!(r["overallScore"], 95);
        c.headers
            .insert("x-robots-tag".into(), "googlebot: noindex".into());
        let mut r = json!({"overallScore":95});
        apply_caps(&mut r, &c, &opts);
        assert_eq!(r["overallScore"], 20);
        opts.staging = true;
        let mut r = json!({"overallScore":95});
        apply_caps(&mut r, &c, &opts);
        assert_eq!(r["overallScore"], 95);
        assert_eq!(r["waivedCaps"][0]["id"], "noindex");
    }
    #[test]
    fn rendered_dom_governs_thin_content_caps() {
        let mut c = Context::from_html(
            "https://example.com",
            "<title>Raw</title><div id='root'></div>",
        );
        c.rendered_html=Some("<title>Rendered</title><main>one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty</main>".into());
        let mut r = json!({"overallScore":95});
        apply_caps(
            &mut r,
            &c,
            &AuditOptions {
                url: c.url.to_string(),
                measure_cwv: true,
                ..Default::default()
            },
        );
        assert_eq!(r["overallScore"], 95);
    }
    #[test]
    fn run_profile_preserves_staging_and_bounds_duration() {
        let mut opts = AuditOptions {
            url: "https://example.com".into(),
            ..Default::default()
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
    fn page_snapshots_match_actual_source_cleaning_and_bounds() {
        let fixtures: Value =
            serde_json::from_str(include_str!("../tests/fixtures/snapshot-reference.json"))
                .unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            let c = Context::from_html(
                case["url"].as_str().unwrap(),
                case["html"].as_str().unwrap(),
            );
            assert_eq!(snapshot(&c), case["expected"], "{}", case["html"]);
        }
    }
}
