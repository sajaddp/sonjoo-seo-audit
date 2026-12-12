//! Bounded URL detail projections over evidence already recorded in an audit.
use anyhow::Result;
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::{json, value::RawValue, Map, Value};
use std::{collections::HashSet, fmt, io::Read};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Overview,
    Findings,
    Inlinks,
    Outlinks,
}

#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    pub url: &'a str,
    pub section: Section,
    pub offset: usize,
    pub limit: usize,
}

impl Request<'_> {
    pub fn wants(self, section: Section) -> bool {
        matches!(self.section, Section::Overview) || self.section == section
    }
}

#[derive(Default)]
pub(crate) struct Links {
    pub total: usize,
    pub items: Vec<Value>,
}

impl Links {
    fn add(&mut self, edge: &Value, request: Request<'_>) {
        if self.total >= request.offset && self.items.len() < request.limit {
            self.items.push(edge.clone());
        }
        self.total += 1;
    }

    fn response(mut self, state: &str, known: &HashSet<String>) -> Value {
        for edge in &mut self.items {
            let known_endpoint =
                |field| edge[field].as_str().is_some_and(|url| known.contains(url));
            let source_known = known_endpoint("sourceUrl");
            let target_known = known_endpoint("targetUrl");
            edge["sourceKnown"] = json!(source_known);
            edge["targetKnown"] = json!(target_known);
        }
        json!({"state":state,"total":self.total,"items":self.items})
    }
}

#[derive(Default)]
pub(crate) struct Inventory {
    pub available: bool,
    pub row: Option<Value>,
    pub evidence: Value,
    pub graph: bool,
    pub graph_measured: bool,
    pub known: HashSet<String>,
    pub inlinks: Links,
    pub outlinks: Links,
}

impl Inventory {
    pub fn record_url(&mut self, row: &Value, request: Request<'_>) {
        let Some(url) = row["url"].as_str() else {
            return;
        };
        if url == request.url {
            self.row = Some(crate::explorer::inventory_row(row));
        }
        if request.wants(Section::Inlinks) || request.wants(Section::Outlinks) {
            self.known.insert(url.to_owned());
        }
    }

    pub fn record_edge(&mut self, edge: &Value, request: Request<'_>) {
        if request.wants(Section::Inlinks) && edge["targetUrl"] == request.url {
            self.inlinks.add(edge, request);
        }
        if request.wants(Section::Outlinks) && edge["sourceUrl"] == request.url {
            self.outlinks.add(edge, request);
        }
    }

    pub fn from_value(index: &Value, request: Request<'_>) -> Self {
        let mut inventory = Self {
            available: index["rows"].is_array(),
            evidence: if request.section == Section::Overview {
                index["details"][request.url].clone()
            } else {
                Value::Null
            },
            graph: index["links"].is_array(),
            graph_measured: index["coverage"]["measured"].as_u64().unwrap_or(0) > 0,
            ..Default::default()
        };
        for row in super::array(index, "rows") {
            inventory.record_url(row, request);
        }
        if request.wants(Section::Inlinks) || request.wants(Section::Outlinks) {
            for edge in super::array(index, "links") {
                inventory.record_edge(edge, request);
            }
        }
        inventory
    }

    pub fn response(self, findings: Findings, section: Section) -> Option<Value> {
        let row = self.row?;
        let observed = row["measurement"] == "measured";
        let inlink_state = if self.inlinks.total > 0 || self.graph_measured && self.graph {
            "measured"
        } else if self.graph && !observed {
            "unmeasured"
        } else {
            "unavailable"
        };
        let outlink_state =
            if self.outlinks.total > 0 || self.graph && row["internalOutlinkCount"].is_number() {
                "measured"
            } else if self.graph && !observed {
                "unmeasured"
            } else {
                "unavailable"
            };
        Some(match section {
            Section::Findings => findings.response(observed),
            Section::Inlinks => self.inlinks.response(inlink_state, &self.known),
            Section::Outlinks => self.outlinks.response(outlink_state, &self.known),
            Section::Overview => json!({
                "row":row,"evidence":self.evidence,"findings":findings.response(observed),
                "inlinks":self.inlinks.response(inlink_state,&self.known),
                "outlinks":self.outlinks.response(outlink_state,&self.known),
            }),
        })
    }
}

#[derive(Default)]
pub(crate) struct Findings {
    pub passed: usize,
    pub failed: usize,
    pub warnings: usize,
    pub advisory: usize,
    pub unmeasured: usize,
    pub total: usize,
    pub items: Vec<Value>,
    ranked: [RankedIssues; 3],
    window: Window,
    aggregate: bool,
}

#[derive(Default)]
struct RankedIssues {
    total: usize,
    items: Vec<Value>,
}

#[derive(Clone, Copy, Default)]
struct Span {
    offset: usize,
    limit: usize,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Window([Span; 3]);

impl Window {
    fn initial(request: Request<'_>) -> Self {
        // The first page may need up to one page of each rank. Later pages establish the
        // rank totals first, then collect only the ranges that overlap the requested page.
        if request.offset == 0 {
            Self(
                [Span {
                    offset: 0,
                    limit: request.limit,
                }; 3],
            )
        } else {
            Self::default()
        }
    }
}

fn rank(status: &str, advisory: bool) -> usize {
    if advisory {
        2
    } else if status == "fail" {
        0
    } else {
        1
    }
}

impl Findings {
    #[cfg(test)]
    pub fn from_value(result: &Value, request: Request<'_>) -> Self {
        let scan = |window| {
            let mut findings = Self {
                window,
                aggregate: result["coverage"]["detail"] == "aggregated",
                ..Self::default()
            };
            if !findings.aggregate {
                for category in super::array(result, "categoryResults") {
                    for row in super::array(category, "results") {
                        findings.record(row, category["categoryId"].as_str(), request);
                    }
                }
            }
            findings.finish(request.limit)
        };
        let first = scan(Window::initial(request));
        first.next_page(request).map_or(first, scan)
    }

    pub(crate) fn from_spooled(
        report: &crate::engine::SpooledAudit,
        request: Request<'_>,
    ) -> Result<Self> {
        let url_token = serde_json::to_string(request.url)?;
        let scan = |window| -> Result<_> {
            let mut findings = Self {
                window,
                aggregate: report.header["coverage"]["detail"] == "aggregated",
                ..Self::default()
            };
            if !findings.aggregate {
                for (index, category) in super::array(&report.header, "categoryResults")
                    .iter()
                    .enumerate()
                {
                    let mut rows = report.rows(index)?;
                    while let Some(row) = rows.compact_row()? {
                        if std::str::from_utf8(row)?.contains(&url_token) {
                            let mut row = serde_json::from_slice(row)?;
                            if let Some(peers) = &report.peers {
                                peers.preview_details(&mut row, 6)?;
                            }
                            findings.record(&row, category["categoryId"].as_str(), request);
                        }
                    }
                }
            }
            Ok(findings.finish(request.limit))
        };
        let first = scan(Window::initial(request))?;
        first.next_page(request).map_or(Ok(first), scan)
    }

    pub fn next_page(&self, request: Request<'_>) -> Option<Window> {
        if request.offset == 0 || request.offset >= self.total {
            return None;
        }
        let mut before = 0;
        let end = request.offset + request.limit;
        let spans = std::array::from_fn(|rank| {
            let total = self.ranked[rank].total;
            let offset = request.offset.saturating_sub(before).min(total);
            let limit = end.saturating_sub(before).min(total).saturating_sub(offset);
            before += total;
            Span { offset, limit }
        });
        Some(Window(spans))
    }

    fn finish(mut self, limit: usize) -> Self {
        self.items = self
            .ranked
            .iter_mut()
            .flat_map(|bucket| std::mem::take(&mut bucket.items))
            .take(limit)
            .collect();
        self
    }

    fn record(&mut self, row: &Value, category: Option<&str>, request: Request<'_>) {
        // Sample pages are aggregate illustrations, not audited rows for a URL.
        if row["details"]["pageUrl"] != request.url || row.get("samplePages").is_some() {
            return;
        }
        let status = super::status(row);
        let advisory = row["advisory"] == true;
        if matches!(status, "fail" | "warn") {
            let rank = rank(status, advisory);
            let bucket = &mut self.ranked[rank];
            let span = self.window.0[rank];
            if bucket.total >= span.offset && bucket.items.len() < span.limit {
                bucket.items.push(issue_row(row, category));
            }
        }
        self.add_count(status, advisory, 1);
    }

    pub fn add_count(&mut self, status: &str, advisory: bool, count: usize) {
        match (status, advisory) {
            ("not-measured", _) => self.unmeasured += count,
            ("pass" | "warn" | "fail", true) => self.advisory += count,
            ("pass", false) => self.passed += count,
            ("fail", false) => self.failed += count,
            ("warn", false) => self.warnings += count,
            _ => {}
        }
        if matches!(status, "fail" | "warn") {
            self.total += count;
            self.ranked[rank(status, advisory)].total += count;
        }
    }

    fn response(self, observed: bool) -> Value {
        let measured = self.passed + self.failed + self.warnings + self.advisory;
        let state = if self.aggregate {
            "unavailable"
        } else if measured > 0 {
            "measured"
        } else if self.unmeasured > 0 || !observed {
            "unmeasured"
        } else {
            "unavailable"
        };
        json!({"state":state,"counts":{"passed":self.passed,"failed":self.failed,
            "warnings":self.warnings,"advisory":self.advisory,"unmeasured":self.unmeasured},
            "total":self.total,"items":self.items})
    }
}

fn is_display_control(ch: char) -> bool {
    ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn text(value: &Value, limit: usize) -> Option<String> {
    value
        .as_str()
        .map(|value| {
            value
                .chars()
                .filter(|ch| !is_display_control(*ch))
                .take(limit)
                .collect()
        })
        .filter(|value: &String| !value.trim().is_empty())
}

pub(crate) fn issue_row(row: &Value, category: Option<&str>) -> Value {
    let rule_id = text(&row["ruleId"], 128).unwrap_or_default();
    let rule_name = text(&row["ruleName"], 160).unwrap_or_else(|| {
        let name = super::rule_metadata(&rule_id, "name");
        if name.is_empty() {
            rule_id.clone()
        } else {
            name.to_owned()
        }
    });
    let recommendation = super::suggested_fix(row, &rule_id, &rule_name);
    let recommendation = text(&Value::String(recommendation), 800);
    let mut budget = EvidenceBudget {
        nodes: 32,
        address_bytes: 3_072,
        background_samples: rule_id == "images-background-seo",
    };
    let details = compact_details(&row["details"], 0, false, &mut budget);
    let mut issue = json!({"ruleId":rule_id,"ruleName":rule_name,
        "categoryId":category,"status":row["status"],"message":text(&row["message"],650),
        "recommendation":recommendation,"details":details,"advisory":row["advisory"] == true});
    if let Some(role) = row["scoringRole"].as_str() {
        issue["scoringRole"] = json!(role);
    }
    issue
}

struct EvidenceBudget {
    nodes: usize,
    address_bytes: usize,
    background_samples: bool,
}

fn evidence_address(value: &str, budget: &mut EvidenceBudget) -> Value {
    // Keep an address intact or omit it, so it remains safe for the dashboard to open.
    use std::sync::LazyLock;
    static BASE: LazyLock<url::Url> =
        LazyLock::new(|| url::Url::parse("https://example.invalid/").unwrap());
    if value.is_empty()
        || value.len() > 1_024
        || value.len() > budget.address_bytes
        || value.contains('\\')
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || is_display_control(ch))
        || budget.background_samples && value.ends_with("...") && value.chars().count() == 80
    {
        return Value::Null;
    }
    if !BASE.join(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
    }) {
        return Value::Null;
    }
    budget.address_bytes -= value.len();
    Value::String(value.to_owned())
}

fn compact_details(
    value: &Value,
    depth: usize,
    address: bool,
    budget: &mut EvidenceBudget,
) -> Value {
    if budget.nodes == 0 || depth > 3 {
        return Value::Null;
    }
    budget.nodes -= 1;
    match value {
        Value::String(value) if address => evidence_address(value, budget),
        Value::String(_) => text(value, 220).map(Value::String).unwrap_or(Value::Null),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .take(6)
                .map(|child| compact_details(child, depth + 1, address, budget))
                .filter(|value| !value.is_null())
                .collect(),
        ),
        Value::Object(object) => {
            let mut selected = Map::new();
            for (key, value) in object {
                if budget.nodes == 0 {
                    break;
                }
                let normalized = key.to_ascii_lowercase();
                if key.len() > 56
                    || key.chars().any(is_display_control)
                    || matches!(
                        normalized.as_str(),
                        "pageurl"
                            | "recommendation"
                            | "suggestion"
                            | "set-cookie"
                            | "cookie"
                            | "cookies"
                            | "authorization"
                            | "proxy-authorization"
                            | "headers"
                            | "password"
                            | "token"
                            | "apikey"
                            | "api_key"
                            | "rawhtml"
                            | "html"
                            | "body"
                    )
                {
                    continue;
                }
                let address = matches!(normalized.as_str(), "href" | "src" | "link")
                    || normalized.ends_with("url")
                    || normalized.ends_with("urls")
                    || normalized.ends_with("links");
                let value = compact_details(value, depth + 1, address, budget);
                if !value.is_null() {
                    selected.insert(key.clone(), value);
                }
            }
            Value::Object(selected)
        }
        _ => value.clone(),
    }
}

#[derive(Default)]
pub(crate) struct Projection {
    pub inventory: Inventory,
    pub findings: Findings,
}

pub(crate) fn read(reader: impl Read, request: Request<'_>, inventory: bool) -> Result<Projection> {
    read_projected(reader, request, inventory, Window::initial(request))
}

pub(crate) fn read_page(
    reader: impl Read,
    request: Request<'_>,
    window: Window,
) -> Result<Findings> {
    Ok(read_projected(reader, request, false, window)?.findings)
}

fn read_projected(
    reader: impl Read,
    request: Request<'_>,
    inventory: bool,
    window: Window,
) -> Result<Projection> {
    let mut projection = Projection {
        findings: Findings {
            window,
            ..Findings::default()
        },
        ..Projection::default()
    };
    // Both native payloads and retained reports use the same JSON writer as this probe.
    // Reject unrelated rows cheaply, then verify exact fields on the decoded match.
    let url_token = serde_json::to_string(request.url)?;
    let mut de = serde_json::Deserializer::from_reader(reader);
    Scan {
        stage: Stage::Report,
        request,
        projection: &mut projection,
        inventory,
        url_token: &url_token,
    }
    .deserialize(&mut de)?;
    de.end()?;
    projection.findings = projection.findings.finish(request.limit);
    Ok(projection)
}

#[derive(Clone, Copy)]
enum Stage {
    Report,
    Extras,
    Inventory,
    Evidence,
    Rows,
    Links,
    Categories,
    Category,
    Rules,
}

struct Scan<'a, 'b> {
    stage: Stage,
    request: Request<'a>,
    projection: &'b mut Projection,
    inventory: bool,
    url_token: &'b str,
}

impl Scan<'_, '_> {
    fn stage(&mut self, stage: Stage) -> Scan<'_, '_> {
        Scan {
            stage,
            request: self.request,
            projection: self.projection,
            inventory: self.inventory,
            url_token: self.url_token,
        }
    }
}

impl<'de> DeserializeSeed<'de> for Scan<'_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Scan<'_, '_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a Sonjoo audit report record")
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_map<M: MapAccess<'de>>(mut self, mut map: M) -> Result<(), M::Error> {
        let first = self
            .projection
            .findings
            .ranked
            .each_ref()
            .map(|rank| rank.items.len());
        let mut category: Option<String> = None;
        while let Some(key) = map.next_key::<String>()? {
            match (self.stage, key.as_str()) {
                (Stage::Report, "extras") if self.inventory => {
                    map.next_value_seed(self.stage(Stage::Extras))?
                }
                (Stage::Report, "categoryResults") if self.request.wants(Section::Findings) => {
                    map.next_value_seed(self.stage(Stage::Categories))?
                }
                (Stage::Report, "coverage") if self.request.wants(Section::Findings) => {
                    let coverage: Value = map.next_value()?;
                    if coverage["detail"] == "aggregated" {
                        self.projection.findings = Findings {
                            aggregate: true,
                            ..Default::default()
                        };
                    }
                }
                (Stage::Extras, "crawlIndex") => {
                    map.next_value_seed(self.stage(Stage::Inventory))?
                }
                (Stage::Inventory, "rows") => map.next_value_seed(self.stage(Stage::Rows))?,
                (Stage::Inventory, "links")
                    if self.request.wants(Section::Inlinks)
                        || self.request.wants(Section::Outlinks) =>
                {
                    map.next_value_seed(self.stage(Stage::Links))?
                }
                (Stage::Inventory, "details") if self.request.section == Section::Overview => {
                    map.next_value_seed(self.stage(Stage::Evidence))?
                }
                (Stage::Inventory, "coverage") => {
                    let coverage: Value = map.next_value()?;
                    self.projection.inventory.graph_measured =
                        coverage["measured"].as_u64().unwrap_or(0) > 0;
                }
                (Stage::Evidence, _) if key == self.request.url => {
                    self.projection.inventory.evidence = map.next_value()?
                }
                (Stage::Category, "categoryId") => category = map.next_value()?,
                (Stage::Category, "results") if !self.projection.findings.aggregate => {
                    map.next_value_seed(self.stage(Stage::Rules))?
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        if matches!(self.stage, Stage::Category) {
            for (bucket, first) in self.projection.findings.ranked.iter_mut().zip(first) {
                for row in bucket.items.iter_mut().skip(first) {
                    row["categoryId"] = json!(category);
                }
            }
        }
        Ok(())
    }

    fn visit_seq<S: SeqAccess<'de>>(mut self, mut seq: S) -> Result<(), S::Error> {
        match self.stage {
            Stage::Categories => {
                while seq
                    .next_element_seed(self.stage(Stage::Category))?
                    .is_some()
                {}
            }
            Stage::Rows => {
                self.projection.inventory.available = true;
                while let Some(row) = seq.next_element::<Value>()? {
                    self.projection.inventory.record_url(&row, self.request);
                }
            }
            Stage::Rules => {
                // The dashboard shows at most six members per evidence array.
                // Reuse the longer text preview and validate the remaining tokens.
                while let Some(row) = super::download::projected_row(&mut seq, true)? {
                    self.projection.findings.record(&row, None, self.request);
                }
            }
            Stage::Links => {
                self.projection.inventory.graph = true;
                while let Some(raw) = seq.next_element::<Box<RawValue>>()? {
                    if !raw.get().contains(self.url_token) {
                        continue;
                    }
                    let row = serde_json::from_str(raw.get()).map_err(serde::de::Error::custom)?;
                    self.projection.inventory.record_edge(&row, self.request);
                }
            }
            _ => while seq.next_element::<IgnoredAny>()?.is_some() {},
        }
        Ok(())
    }
}
