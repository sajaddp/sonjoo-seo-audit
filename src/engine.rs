use crate::{
    config,
    context::{Context, Fetcher, validate_url},
    rules,
};
use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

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

pub(crate) const SCORING_VERSION: u64 = 11;

pub(crate) fn is_evidence_category(id: &str) -> bool {
    matches!(id, "eeat" | "geo")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuleDefinition {
    pub(crate) id: &'static str,
    pub(crate) category: &'static str,
    weight: u64,
    #[serde(skip)]
    scoring: Option<scoring_policy::Policy>,
    pub(crate) name: String,
    pub(crate) description: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    requires_render: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    advisory: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) options: Option<serde_json::Map<String, Value>>,
}

impl RuleDefinition {
    pub(crate) fn registry_entry(&self) -> Value {
        let mut row = json!(self);
        if self.contributes_to_score() && self.advisory {
            row.as_object_mut()
                .expect("rule definition")
                .remove("advisory");
        }
        row
    }

    pub(crate) fn contributes_to_score(&self) -> bool {
        self.scoring.is_some_and(|policy| policy.weight > 0)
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
                let flags = columns.next().expect("check flags");
                let scoring = scoring_policy::policy(id);
                let weight = scoring.map_or(0, |policy| policy.weight);
                let key = id
                    .strip_prefix(category)
                    .and_then(|key| key.strip_prefix('-'))
                    .unwrap_or(id);
                let (name, description) = if id == "schema-present" {
                    (
                        "Structured data presence".to_owned(),
                        "Check whether the page includes JSON-LD, Microdata, or RDFa.".to_owned(),
                    )
                } else if id == rules::security_txt::ID {
                    (
                        "Security.txt".to_owned(),
                        "Observe RFC 9116 disclosure file evidence for the audited origin."
                            .to_owned(),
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
                    scoring,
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

pub(crate) fn rule_definition(id: &str) -> Option<&'static RuleDefinition> {
    static BY_ID: LazyLock<HashMap<&str, &RuleDefinition>> = LazyLock::new(|| {
        rule_definitions()
            .iter()
            .map(|rule| (rule.id, rule))
            .collect()
    });
    BY_ID.get(id).copied()
}

pub fn rule_count() -> usize {
    rule_definitions().len()
}

pub fn registry() -> Vec<Value> {
    rule_definitions()
        .iter()
        .map(RuleDefinition::registry_entry)
        .collect()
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
                let weight = scoring_policy::category_weight(id);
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
fn has_html_markup(html: &str) -> bool {
    crate::rules::compiled_regex(r"(?i)<[\t\n\r\x0B\x0C \x{00A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]*(!doctype|html|head|body)(?-u:\b)").is_match(html)
}

pub fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

/// Unix milliseconds containing this instant, including times before 1970.
pub fn timestamp_millis(raw: &str) -> Option<i64> {
    let ns = parse_timestamp(raw)?.as_nanosecond();
    i64::try_from(ns.div_euclid(1_000_000)).ok()
}

/// Require an explicit offset. Reject leap seconds rather than silently
/// interpreting :60 as :59 on Jiff's Unix timeline.
pub(crate) fn parse_timestamp(raw: &str) -> Option<jiff::Timestamp> {
    static SYNTAX: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"^[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt ][0-9]{2}:[0-9]{2}:[0-5][0-9]",
            r"(?:\.[0-9]+)?(?:[Zz]|[+-](?:[01][0-9]|2[0-3]):[0-5][0-9])$"
        ))
        .unwrap()
    });
    if !SYNTAX.is_match(raw) {
        return None;
    }
    // RFC 3339 permits arbitrary fractional precision. Keep the first nine digits.
    if raw.len() > 29 && raw.as_bytes()[19] == b'.' {
        let zone = if raw.ends_with(['Z', 'z']) { 1 } else { 6 };
        if raw.len() > 29 + zone {
            return format!("{}{}", &raw[..29], &raw[raw.len() - zone..])
                .parse()
                .ok();
        }
    }
    raw.parse().ok()
}

/// Mobile rendering stays opt-in. The budget limits attempts, including failed ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Value")]
pub enum MobileBudget {
    #[serde(rename = "all")]
    All,
    #[serde(untagged)]
    Attempts(std::num::NonZeroU32),
}

impl Default for MobileBudget {
    fn default() -> Self {
        Self::Attempts(std::num::NonZeroU32::new(25).unwrap())
    }
}

impl MobileBudget {
    const INVALID: &str = "mobileBudget must be a positive integer up to 4294967295 or 'all'";

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl std::str::FromStr for MobileBudget {
    type Err = &'static str;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        if raw == "all" {
            return Ok(Self::All);
        }
        raw.parse().map(Self::Attempts).map_err(|_| Self::INVALID)
    }
}

impl TryFrom<Value> for MobileBudget {
    type Error = &'static str;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        if value == "all" {
            return Ok(Self::All);
        }
        value
            .as_u64()
            .and_then(|n| n.try_into().ok())
            .and_then(std::num::NonZeroU32::new)
            .map(Self::Attempts)
            .ok_or(Self::INVALID)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct AuditOptions {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub seed_urls: Vec<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub landing_pages: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub invalid_seeds: Vec<Value>,
    pub crawl: bool,
    /// Treat the input URL as the only sitemap root. Do not follow page links.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sitemap_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discover_sitemaps: Option<bool>,
    pub max_pages: usize,
    pub concurrency: usize,
    pub timeout: u64,
    #[serde(default)]
    pub measure_cwv: bool,
    pub mobile: bool,
    #[serde(skip_serializing_if = "MobileBudget::is_default")]
    pub mobile_budget: MobileBudget,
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
            landing_pages: Default::default(),
            invalid_seeds: vec![],
            crawl: false,
            sitemap_only: false,
            discover_sitemaps: None,
            max_pages: crate::config::DEFAULT_AUDIT_MAX_PAGES,
            concurrency: 3,
            timeout: 30000,
            measure_cwv: crate::config::DEFAULT_AUDIT_RENDER,
            mobile: false,
            mobile_budget: MobileBudget::default(),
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
    /// Build fresh audit options using the effective project configuration.
    pub fn from_config(url: String, config: &Value) -> Result<Self> {
        Ok(Self {
            url,
            max_pages: config::audit_page_budget(config)?,
            concurrency: config["crawler"]["concurrency"]
                .as_f64()
                .unwrap_or(3.)
                .ceil() as usize,
            timeout: config["crawler"]["timeout_ms"].as_f64().unwrap_or(30000.) as u64,
            save: config["output"]["save"] != false,
            measure_cwv: config::audit_render(config),
            ..Default::default()
        })
    }
    pub fn validate(&self) -> Result<()> {
        let entry = validate_url(&self.url)?;
        if !self.landing_pages.is_empty() {
            if !self.crawl || self.sitemap_only || !self.seed_urls.is_empty() || self.staging {
                bail!("Landing pages require a linked website crawl with robots checks.");
            }
            if self.landing_pages.len() > 1000 {
                bail!("Select at most 1,000 landing pages.");
            }
            for (url, sources) in &self.landing_pages {
                if url.len() > 2048 || validate_url(url)?.origin() != entry.origin() {
                    bail!("Landing pages must belong to the starting origin.");
                }
                if !(1..=2).contains(&sources.len())
                    || !sources.iter().all(|s| matches!(s.as_str(), "gsc" | "ga4"))
                {
                    bail!("Choose Search Console or GA4 as the landing page source.");
                }
            }
        }
        if self.sitemap_only
            && (!self.crawl
                || !self.seed_urls.is_empty()
                || self.discover_sitemaps == Some(false)
                || crate::sitemap::sitemap_location(&self.url).is_none())
        {
            bail!(
                "A sitemap audit requires a crawl with one absolute sitemap URL, without a fragment or URL list."
            );
        }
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
        if self.max_pages == 0 {
            bail!("maxPages must be at least 1");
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
        if self.mobile && self.crawl {
            profile["mobileBudget"] = json!(self.mobile_budget);
        }
        if self.sitemap_only {
            profile["sitemapOnly"] = json!(true);
        }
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

    pub(crate) fn crawl_depth_limit(&self, config: &Value) -> Option<usize> {
        if self.crawl && self.seed_urls.is_empty() && !self.sitemap_only {
            config["crawler"]["max_depth"].as_u64().map(|n| n as usize)
        } else {
            None
        }
    }

    pub(crate) fn sitemap_discovery_enabled(&self, config: &Value) -> bool {
        if self.sitemap_only {
            return true;
        }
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
fn sitemap_discovery_defaults_on_for_linked_crawls_and_respects_overrides() {
    let mut options = AuditOptions {
        url: "https://example.com/".into(),
        crawl: true,
        ..Default::default()
    };
    assert!(options.sitemap_discovery_enabled(&crate::config::default_config()));
    assert!(!options.sitemap_discovery_enabled(&json!({"crawler":{"discover_sitemaps":false}})));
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

#[cfg(test)]
pub(crate) fn category_result(id: &str, results: Vec<Value>) -> Value {
    scoring::fixture_category(id, results)
}

pub(crate) fn category_has_scored_results(category: &Value) -> bool {
    ["passCount", "warnCount", "failCount"]
        .iter()
        .any(|key| category[*key].as_u64().is_some_and(|count| count > 0))
}

// An error template is evidence about delivery, not the requested document.
fn requires_intended_page(category: &str, rule: &str) -> bool {
    match category {
        "technical" => matches!(
            rule,
            "technical-form-get-method"
                | "technical-duplicate-gtm"
                | "technical-duplicate-ga"
                | "technical-consent-mode"
                | "technical-amp-pairing"
        ),
        "security" | "url" | "redirect" | "perf" | "a11y" => false,
        "js" => {
            rule.starts_with("js-rendered-")
                || matches!(rule, "js-ssr-check" | "js-noindex-mismatch")
        }
        "crawl" => {
            rule == "crawl-sitemap-date-drift"
                || !(rule.starts_with("crawl-sitemap-") || rule == "crawl-crawl-delay")
        }
        "geo" => matches!(
            rule,
            "geo-semantic-html"
                | "geo-content-structure"
                | "geo-schema-drift"
                | "geo-markdown-page"
        ),
        "links" => !matches!(
            rule,
            "links-broken-internal"
                | "links-external-valid"
                | "links-redirect-chains"
                | "links-broken-fragment"
        ),
        _ => true,
    }
}

fn run_rules(
    ctx: &Context,
    opts: &AuditOptions,
    active_rules: &[&'static RuleDefinition],
    mut security_txt: Option<Value>,
    cli_progress: bool,
    last_category_update: &mut Option<std::time::Instant>,
    progress: &mut dyn FnMut(Value),
) -> Result<Vec<(&'static RuleDefinition, Value)>> {
    let mut results = Vec::with_capacity(active_rules.len());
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
            .chain(rules::group3::run_for_site(ctx, &selected, opts.staging))
            .chain(rules::group4::run_filtered(ctx, &selected));
        ctx.check_parser_memory()?;
        let mut raw = HashMap::with_capacity(selected_rules.len());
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
        // Attach search diagnostics separately from the scored presence check.
        if let Some(row) = raw.get_mut("schema-present")
            && row["details"]["formats"].is_array()
        {
            row["details"]["structuredData"] = rules::group2::structured_data(ctx, &row["details"]);
        }
        if id == "security"
            && let Some(result) = security_txt.take()
        {
            raw.insert(rules::security_txt::ID, result);
        }
        if let Some(rows) = &ctx.sitemap_rows {
            rows.check()?;
        }
        if let Some(graph) = &ctx.crawl_links {
            graph.check()?;
        }
        if let Some(peers) = &ctx.peers {
            peers.check()?;
        }
        if let Some(bodies) = &ctx.crawl_bodies {
            bodies.check()?;
        }
        ctx.fetcher.check_body_staging()?;
        for rule in selected_rules {
            let rule_id = rule.id;
            let mut row = if (400..600).contains(&ctx.status) && requires_intended_page(id, rule_id)
            {
                rules::not_measured(
                    rule_id,
                    format!("HTTP {} replaced the requested page", ctx.status),
                    json!({"statusCode":ctx.status}),
                    "not-applicable",
                )
            } else if rule.requires_render && ctx.rendered_html.is_none() {
                let details = if opts.measure_cwv
                    && matches!(
                        rule_id,
                        "js-rendered-content" | "js-console-errors" | "js-failed-requests"
                    ) {
                    raw.remove(rule_id)
                        .and_then(|mut result| result.as_object_mut()?.remove("details"))
                        .unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
                rules::not_measured(
                    rule_id,
                    if opts.measure_cwv {
                        "The browser render failed for this page"
                    } else {
                        "Needs a browser render: rerun with --render"
                    },
                    details,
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
            if cli_progress {
                progress(
                    json!({"event":"rule-complete","ruleId":rule_id,"ruleName":rule.name,"result":row}),
                );
            }
            results.push((rule, row));
        }
        if !cli_progress
            && last_category_update
                .is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(1))
        {
            *last_category_update = Some(std::time::Instant::now());
            progress(json!({"lastCheckedCategory":category.name}));
        }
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
        if let Some(value) = c.open_graph(property).and_then(|(v, _)| clean(&v, 300)) {
            p["og"][key] = json!(value);
        }
    }
    p
}
const ROBOTS_ARGUMENTS: [&str; 6] = [
    "ai-training",
    "ai-grounding",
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
pub(crate) mod pipeline;
mod runtime;
pub(crate) use runtime::audit_observed;
mod scoring;
mod scoring_policy;
mod sections;
pub(crate) use sections::Lists;
pub(crate) mod spooled;
pub use pipeline::SpoolCollected;
pub use runtime::{
    Collected, JournalCollection, analyze_contexts, analyze_contexts_configured,
    analyze_spooled_contexts, audit, audit_configured, audit_for_store, audit_spooled,
    collect_journal_snapshot, collect_pages, collect_pages_configured, collect_pages_with_journal,
    collect_spooled_audit,
};
pub(crate) use spooled::parse_row as parse_preserved_row;
pub use spooled::{SpooledAudit, SpooledRows};
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_preserve_offsets_precision_and_explicit_zones() {
        let expected = parse_timestamp("2026-01-01T00:00:00.123456789Z").unwrap();
        assert_eq!(
            parse_timestamp("2025-12-31t23:00:00.1234567899-01:00"),
            Some(expected)
        );
        assert_eq!(
            parse_timestamp("2026-01-01 00:00:00.1234567890z"),
            Some(expected)
        );
        assert_eq!(parse_timestamp("2026-01-01T00:00:00+24:00"), None);
        assert_eq!(parse_timestamp("2026-01-01T00:00:00"), None);
        assert_eq!(parse_timestamp("2016-12-31T23:59:60Z"), None);
        assert_eq!(timestamp_millis("1969-12-31T23:59:59.999999Z"), Some(-1));
        assert_eq!(timestamp_millis("1970-01-01T03:30:00+03:30"), Some(0));
        let stamp = now();
        assert_eq!(stamp.len(), 24);
        assert_eq!(format!("{:.3}", parse_timestamp(&stamp).unwrap()), stamp);
    }

    #[test]
    fn adding_only_advisory_rules_never_adds_a_scored_category() {
        let html = format!(
            "<html lang=fa><title>A useful guide</title><main><p>{}</p></main>",
            "This is a guide to the services we provide for our readers. ".repeat(80)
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
                    json!([
                        "core-title-present",
                        "geo-semantic-html",
                        "i18n-content-language"
                    ])
                } else {
                    json!(["core-title-present"])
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
            assert_eq!(category(&a, "core"), category(&b, "core"));
            assert_eq!(category(&b, "geo")["results"][0]["advisory"], true);
            let language = &category(&b, "i18n")["results"][0];
            assert_eq!(language["status"], "warn");
            assert_eq!(language["advisory"], true);
            assert_eq!(language["weight"], 0);
            assert_eq!(b["ruleCoverage"]["selectedRules"], 3);
        }
    }
    #[test]
    fn weights_and_registry_unique() {
        let rs = registry();
        assert_eq!(rs.len(), 402);
        assert_eq!(rule_count(), rs.len());
        assert!(rule_definition("unknown-rule").is_none());
        for entry in &rs {
            let rule = rule_definition(entry["id"].as_str().unwrap()).unwrap();
            assert_eq!(rule.name, entry["name"]);
            assert_eq!(rule.description, entry["description"]);
            assert_eq!(rule.category, entry["category"]);
        }
        assert_eq!(
            rs.iter()
                .map(|r| r["id"].as_str().unwrap())
                .collect::<HashSet<_>>()
                .len(),
            402
        );
        let evidence_rules = rs
            .iter()
            .filter(|row| row["category"].as_str().is_some_and(is_evidence_category))
            .collect::<Vec<_>>();
        assert_eq!(evidence_rules.len(), 30);
        for id in ["eeat", "geo"] {
            assert!(evidence_rules.iter().any(|row| {
                row["category"] == id
                    && row["weight"].as_u64().is_some_and(|weight| weight > 0)
                    && row["advisory"] != true
            }));
            assert!(evidence_rules.iter().any(|row| {
                row["category"] == id && row["weight"] == 0 && row["advisory"] == true
            }));
        }
        let categories = categories();
        let weights = categories
            .iter()
            .map(|row| (row["id"].as_str().unwrap(), row["weight"].as_u64().unwrap()))
            .collect::<HashMap<_, _>>();
        assert_eq!(categories.len(), 20);
        assert_eq!(weights.values().sum::<u64>(), 100);
        assert_eq!(
            weights,
            HashMap::from([
                ("core", 14),
                ("technical", 9),
                ("perf", 12),
                ("links", 9),
                ("images", 2),
                ("security", 3),
                ("crawl", 14),
                ("schema", 4),
                ("a11y", 5),
                ("content", 8),
                ("social", 1),
                ("url", 1),
                ("mobile", 7),
                ("i18n", 1),
                ("legal", 1),
                ("js", 4),
                ("redirect", 2),
                ("htmlval", 1),
                ("eeat", 1),
                ("geo", 1),
            ])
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
    fn advisory_rules_preserve_findings_without_changing_scores() {
        let url = "https://example.com/";
        let html = format!(
            "<html lang=en><title>Field notes</title><main><h1>Field notes</h1><p>{}</p></main>",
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
                    "core-title-present",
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
            let scored = run(vec!["core".into()]);
            let with_evidence = run(vec!["core".into(), "eeat".into(), "geo".into()]);
            assert!(scored["overallScore"].is_number());
            assert_eq!(with_evidence["overallScore"], scored["overallScore"]);
            let evidence = run(vec!["eeat".into(), "geo".into()]);
            assert_eq!(evidence["run"]["scoringVersion"], SCORING_VERSION);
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
