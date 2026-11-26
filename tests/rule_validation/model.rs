use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Context,
    Http,
    Crawl,
    Browser,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Context => "context",
            Self::Http => "http",
            Self::Crawl => "crawl",
            Self::Browser => "browser",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Intent {
    Healthy,
    Defect,
    Boundary,
    NotApplicable,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Pass,
    Warn,
    Fail,
    NotMeasured,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Objective,
    Heuristic,
    Advisory,
    Conditional,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Basis {
    Requirement,
    Recommendation,
    Observation,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub url: String,
    pub section: String,
    pub reviewed: String,
    pub basis: Basis,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub reviewer: String,
    pub date: String,
    pub note: String,
    pub case_ids: Vec<String>,
    pub content_digest: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, untagged)]
pub enum IntentDecision {
    Required { outcomes: Vec<Status> },
    Exempt { exemption: String },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub rule_id: String,
    pub behavior: String,
    pub page_types: String,
    pub prerequisites: String,
    pub kinds: Vec<Kind>,
    pub sources: Vec<Source>,
    pub policy: Option<String>,
    pub evidence: String,
    pub required_modes: Vec<Mode>,
    pub intents: BTreeMap<Intent, IntentDecision>,
    #[serde(default)]
    pub binary_defect_statuses: Vec<Status>,
    #[serde(default)]
    pub known_gaps: Vec<String>,
    pub review: Option<Review>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Variant {
    Baseline,
    Mutated,
    Restored,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub group: String,
    pub variant: Variant,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub max_pages: Option<usize>,
    pub mobile: bool,
    pub simulate_interaction: bool,
    pub staging: bool,
    pub seed_routes: Vec<String>,
    pub render_requested: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds<T> {
    pub min: Option<T>,
    pub max: Option<T>,
}

impl<T: PartialOrd> Bounds<T> {
    pub fn includes(&self, value: &T) -> bool {
        self.min.as_ref().is_none_or(|min| value >= min)
            && self.max.as_ref().is_none_or(|max| value <= max)
    }

    pub fn valid(&self) -> bool {
        match (&self.min, &self.max) {
            (Some(min), Some(max)) => min <= max,
            (None, None) => false,
            _ => true,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    pub status: Status,
    pub reason: Option<String>,
    pub advisory: bool,
    #[serde(default)]
    pub evidence: BTreeMap<String, Value>,
    #[serde(default)]
    pub numeric_evidence: BTreeMap<String, Bounds<f64>>,
    #[serde(default)]
    pub report: BTreeMap<String, Value>,
    #[serde(default)]
    pub requests: BTreeMap<String, Bounds<usize>>,
    pub message_contains: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub case_id: String,
    pub rule_id: String,
    pub intent: Intent,
    pub scenario: String,
    pub mode: Mode,
    pub prerequisites: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub config: Value,
    #[serde(default)]
    pub options: Options,
    pub fixture: Option<String>,
    pub input: Option<Input>,
    pub expected: Expected,
    pub control: Option<Control>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub url: Option<String>,
    pub html: Option<String>,
    pub append_html: Option<AppendHtml>,
    pub headers: HashMap<String, String>,
    pub status: Option<u16>,
    pub response_time_ms: Option<f64>,
    pub redirect_chain: Vec<Value>,
    pub robots_txt: Option<String>,
    pub sitemap_content: Option<String>,
    pub sitemap_urls: Vec<String>,
    pub sitemap_entries: Vec<Value>,
    pub sitemap_documents: Vec<Value>,
    pub sitemap_inventory: Option<Value>,
    pub site_pages: Vec<Value>,
    pub now: Option<i64>,
    pub assets: Option<Vec<Value>>,
    pub rendered_html: Option<String>,
    pub mobile_html: Option<String>,
    pub cwv: Option<Value>,
    pub tls_observation: Option<sonjoo::context::TlsObservation>,
    pub probes: Option<Value>,
    pub coverage: Option<Value>,
    pub render_diagnostics: Option<Value>,
    pub cookies: Option<Vec<Value>>,
    pub cookies_unavailable: bool,
    pub external_link_check: Option<Value>,
    pub route: Option<String>,
    pub target_route: Option<String>,
    pub routes: BTreeMap<String, Route>,
    pub www_routes: BTreeMap<String, Route>,
    pub tls: Option<TlsFixture>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TlsFixture {
    Tls12Http1,
    Tls13Http1,
    Tls13Http2,
    Tls13NoAlpn,
}

pub const TLS_ROOT: &str = "tls/root.der";
pub const TLS_LEAF: &str = "tls/leaf.der";
pub const TLS_KEY: &str = "tls/leaf-key.der";
pub const TLS_UTC_LEAF: &str = "tls/leaf-utc.der";
pub const TLS_OTHER_IP_LEAF: &str = "tls/leaf-other-ip.der";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AppendHtml {
    pub text: String,
    pub count: usize,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Route {
    pub status: Option<u16>,
    pub head_status: Option<u16>,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub body_file: Option<String>,
    pub accept_markdown_body: Option<String>,
    pub delay_ms: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub version: u32,
    pub category: String,
    pub contracts: Vec<Contract>,
    #[serde(default)]
    pub fixtures: BTreeMap<String, Input>,
    pub cases: Vec<Case>,
}
