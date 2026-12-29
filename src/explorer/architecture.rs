//! Compact, read-only views of recorded crawl relationships.

use super::{InventoryQuery, measurement, text};
use crate::{
    context::validate_url,
    engine::SpooledAudit,
    rules::group3::is_broken_internal_status,
    url_filter::{UrlFilter, UrlFilterOptions},
};
use anyhow::{Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::de::Error as _;
use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fmt;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::sync::Mutex;

const DEFAULT_NODES: usize = 36;
const MAX_NODES: usize = 80;
const MAX_EDGES: usize = 240;
const MAX_GROUPS: usize = 40;
const DEEP_PAGE: u64 = 4;

pub(crate) struct Query<'a> {
    inventory: InventoryQuery<'a>,
    segment: InventoryQuery<'a>,
    issue: Option<&'a str>,
    group: Option<&'a str>,
    depth: Option<Option<u64>>,
    link_distance: Option<Option<u64>>,
    pub(crate) focus: Option<&'a str>,
    overview: bool,
    cluster: Option<usize>,
    limit: usize,
    offset: usize,
}

impl<'a> Query<'a> {
    pub(crate) fn parse(param: impl Fn(&str) -> Option<&'a str>) -> Result<Self> {
        let get = |key| param(key).filter(|value| !value.is_empty());
        let inventory = InventoryQuery::parse(&param)?;
        let issue = get("issue");
        if issue.is_some_and(|issue| {
            !matches!(
                issue,
                "broken" | "orphan" | "unmeasured" | "deep" | "deep-links" | "weak"
            )
        }) {
            bail!("Choose a supported architecture issue.");
        }
        let group = get("group");
        if group.is_some_and(|group| !group.starts_with('/') || group.len() > 2048) {
            bail!("Choose a valid architecture section.");
        }
        let parse_depth = |key| -> Result<_> {
            Ok(match get(key) {
                Some("unknown") => Some(None),
                Some(depth) => Some(Some(depth.parse::<u64>().map_err(|_| {
                    anyhow::anyhow!("{key} must be a nonnegative integer or unknown.")
                })?)),
                None => None,
            })
        };
        let focus = get("focus");
        if let Some(url) = focus {
            validate_url(url)?;
        }
        let limit = parse_bound(get("limit"), "Limit", DEFAULT_NODES, 1, MAX_NODES)?;
        let offset = parse_bound(get("offset"), "Offset", 0, 0, 1_000_000)?;
        Ok(Self {
            overview: get("overview") == Some("1"),
            cluster: get("cluster")
                .map(|v| parse_bound(Some(v), "Cluster", 0, 0, MAX_GROUPS - 1))
                .transpose()?,
            inventory,
            segment: InventoryQuery::parse(|key| param(&format!("segment.{key}")))?,
            issue,
            group,
            depth: parse_depth("depth")?,
            link_distance: parse_depth("linkDistance")?,
            focus,
            limit,
            offset,
        })
    }

    fn matches(&self, node: &Node) -> bool {
        self.inventory.matches(&node.row)
            && self.segment.matches(&node.row)
            && self.group.is_none_or(|group| group == node.group)
            && self.depth.is_none_or(|depth| depth == node.depth())
            && self
                .link_distance
                .is_none_or(|distance| distance == node.link_distance())
            && match self.issue {
                Some("broken") => node.broken_inlinks > 0,
                Some("orphan") => node.row["orphanCandidate"] == true,
                Some("unmeasured") => measurement(&node.row) != "measured",
                Some("deep") => node.depth().is_some_and(|depth| depth >= DEEP_PAGE),
                Some("deep-links") => node.link_distance().is_some_and(|depth| depth >= DEEP_PAGE),
                Some("weak") => node.weak,
                _ => true,
            }
    }
}

fn parse_bound(
    raw: Option<&str>,
    label: &str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize> {
    raw.map_or(Ok(default), |raw| {
        raw.parse::<usize>()
            .ok()
            .filter(|value| (min..=max).contains(value))
            .ok_or_else(|| anyhow::anyhow!("{label} must be an integer from {min} to {max}."))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Archive<Findings> {
    completion_state: Option<String>,
    crawled_pages: Option<u64>,
    run: Option<RecordedRun>,
    coverage: Option<Coverage>,
    extras: Option<Extras>,
    category_results: Option<Findings>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedRun {
    max_pages: Option<u64>,
    crawl_filters: Option<UrlFilterOptions>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Extras {
    crawl_index: Option<RecordedIndex>,
    link_scores: Option<ScoreMap>,
    link_score_summary: Option<ScoreSummary>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ScoreSummary {
    lowest_indexable: Option<Vec<RankedUrl>>,
}

#[derive(Deserialize)]
struct RankedUrl {
    url: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RecordedIndex {
    rows: Option<Tape<Value>>,
    links: Option<Tape<RecordedLink>>,
    coverage: Option<Coverage>,
    scope: Option<Scope>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Scope {
    entry: Option<String>,
    mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_depth: Option<u64>,
    #[serde(skip_deserializing)]
    display_entry: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Coverage {
    attempted: Option<u64>,
    measured: Option<u64>,
    not_fetched: Option<u64>,
    discovery: Option<DiscoveryCoverage>,
    detail: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct DiscoveryCoverage {
    eligible: Option<u64>,
    unmeasured: Option<u64>,
    depth_limited: Option<u64>,
}

#[derive(Default)]
struct BrokenFindings(Tape<BrokenDetails>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedRule {
    rule_id: Option<String>,
    status: Option<String>,
    details: Option<BrokenDetails>,
    advisory: Option<bool>,
    sample_pages: Option<IgnoredAny>,
    measured_pages: Option<IgnoredAny>,
    affected_pages: Option<IgnoredAny>,
}

impl RecordedRule {
    fn into_broken_details(self) -> Option<BrokenDetails> {
        if self.rule_id.as_deref() == Some("links-broken-internal")
            && self.status.as_deref() == Some("fail")
            && self.advisory != Some(true)
            && self.sample_pages.is_none()
            && self.measured_pages.is_none()
            && self.affected_pages.is_none()
        {
            self.details
        } else {
            None
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrokenDetails {
    page_url: Option<String>,
    broken_links: Option<Vec<BrokenCheck>>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrokenCheck {
    href: Option<String>,
    status_code: Option<u16>,
}

impl<'de> Deserialize<'de> for BrokenFindings {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct Categories;
        struct Category(BrokenFindings);
        struct Rules(BrokenFindings);

        impl<'de> Deserialize<'de> for Category {
            fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
                struct Fields;
                impl<'de> Visitor<'de> for Fields {
                    type Value = Category;

                    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                        formatter.write_str("a recorded audit category")
                    }

                    fn visit_map<A: MapAccess<'de>>(
                        self,
                        mut map: A,
                    ) -> Result<Category, A::Error> {
                        let mut category_id: Option<String> = None;
                        let mut findings = BrokenFindings::default();
                        while let Some(field) = map.next_key::<String>()? {
                            match field.as_str() {
                                "categoryId" => category_id = map.next_value()?,
                                "results"
                                    if category_id.as_deref().is_none_or(|id| id == "links") =>
                                {
                                    findings = map
                                        .next_value::<Option<Rules>>()?
                                        .map(|rules| rules.0)
                                        .unwrap_or_default();
                                }
                                _ => {
                                    map.next_value::<IgnoredAny>()?;
                                }
                            }
                        }
                        Ok(Category(findings))
                    }
                }
                input.deserialize_map(Fields)
            }
        }

        impl<'de> Deserialize<'de> for Rules {
            fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
                struct Rows;
                impl<'de> Visitor<'de> for Rows {
                    type Value = Rules;

                    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                        formatter.write_str("recorded audit results")
                    }

                    fn visit_seq<S: SeqAccess<'de>>(self, mut rows: S) -> Result<Rules, S::Error> {
                        let mut findings = BrokenFindings::default();
                        while let Some(row) = rows.next_element::<RecordedRule>()? {
                            if let Some(details) = row.into_broken_details() {
                                findings.0.push(&details).map_err(S::Error::custom)?;
                            }
                        }
                        Ok(Rules(findings))
                    }
                }
                input.deserialize_seq(Rows)
            }
        }

        impl<'de> Visitor<'de> for Categories {
            type Value = BrokenFindings;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("recorded audit categories")
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut rows: S) -> Result<BrokenFindings, S::Error> {
                let mut findings = BrokenFindings::default();
                while let Some(category) = rows.next_element::<Category>()? {
                    category
                        .0
                        .0
                        .visit(|item| findings.0.push(&item))
                        .map_err(S::Error::custom)?;
                }
                Ok(findings)
            }
        }

        input.deserialize_seq(Categories)
    }
}

// Arbitrary JSON member order means links and scores may precede their nodes.
// Each input is replayed once in dependency order.
struct Tape<T> {
    out: Option<BufWriter<File>>,
    marker: std::marker::PhantomData<T>,
}
impl<T> Default for Tape<T> {
    fn default() -> Self {
        Self {
            out: None,
            marker: Default::default(),
        }
    }
}
impl<T: Serialize + serde::de::DeserializeOwned> Tape<T> {
    fn push(&mut self, value: &T) -> Result<()> {
        if self.out.is_none() {
            self.out = Some(BufWriter::new(tempfile::tempfile()?));
        }
        let file = self.out.as_mut().unwrap();
        serde_json::to_writer(&mut *file, value)?;
        file.write_all(b"\n")?;
        Ok(())
    }
    fn visit(self, mut f: impl FnMut(T) -> Result<()>) -> Result<()> {
        if let Some(mut file) = self.out {
            file.rewind()?;
            for item in serde_json::Deserializer::from_reader(BufReader::new(file.get_ref()))
                .into_iter::<T>()
            {
                f(item?)?;
            }
        }
        Ok(())
    }
}
impl<'de, T: Serialize + serde::de::DeserializeOwned> Deserialize<'de> for Tape<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct Sequence<T>(std::marker::PhantomData<T>);
        impl<'de, T: Serialize + serde::de::DeserializeOwned> Visitor<'de> for Sequence<T> {
            type Value = Tape<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a crawl sequence")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Tape::default();
                while let Some(item) = seq.next_element::<T>()? {
                    out.push(&item).map_err(A::Error::custom)?;
                }
                Ok(out)
            }
        }
        input.deserialize_seq(Sequence(std::marker::PhantomData))
    }
}
struct ScoreMap(Tape<(String, f64)>);
impl<'de> Deserialize<'de> for ScoreMap {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct ScoresVisitor;
        impl<'de> Visitor<'de> for ScoresVisitor {
            type Value = ScoreMap;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("per-URL link scores")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = Tape::default();
                while let Some(item) = map.next_entry::<String, f64>()? {
                    out.push(&item).map_err(A::Error::custom)?;
                }
                Ok(ScoreMap(out))
            }
        }
        input.deserialize_map(ScoresVisitor)
    }
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordedLink {
    source_url: Option<String>,
    target_url: Option<String>,
    link_type: Option<String>,
}
struct Node {
    row: Value,
    group: String,
    host: String,
    final_host: Option<String>,
    display_url: String,
    query_redacted: bool,
    link_score: Option<f64>,
    weak: bool,
    bad_http: bool,
    broken_link_status: Option<u16>,
    broken_inlinks: usize,
    broken_outlinks: usize,
}

impl Node {
    fn new(row: Value) -> Option<Self> {
        let url = validate_url(text(&row, "url")).ok()?;
        let section = url
            .path_segments()
            .and_then(|mut segments| segments.next())
            .unwrap_or_default();
        let group = format!("/{section}");
        let host = url.host_str()?.to_owned();
        let final_host = validate_url(text(&row, "finalUrl"))
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .filter(|final_host| final_host != &host);
        let (display_url, query_redacted) = super::detail::evidence_url(url)?;
        let http = row["finalStatus"]
            .as_u64()
            .or_else(|| row["status"].as_u64())
            .and_then(|status| u16::try_from(status).ok());
        let bad_http =
            measurement(&row) == "measured" && http.is_some_and(is_broken_internal_status);
        Some(Self {
            row,
            group,
            host,
            final_host,
            display_url,
            query_redacted,
            link_score: None,
            weak: false,
            bad_http,
            broken_link_status: None,
            broken_inlinks: 0,
            broken_outlinks: 0,
        })
    }

    fn url(&self) -> &str {
        text(&self.row, "url")
    }

    fn depth(&self) -> Option<u64> {
        self.row["depth"].as_u64()
    }

    fn link_distance(&self) -> Option<u64> {
        self.row["linkDistance"].as_u64()
    }

    fn view(&self) -> Value {
        let mut view = json!({
            "measurement":measurement(&self.row),"linkScore":self.link_score,"depth":self.depth(),
            "displayUrl":self.display_url,"queryRedacted":self.query_redacted,
            "weak":self.weak,"brokenInlinkCount":self.broken_inlinks,"brokenOutlinkCount":self.broken_outlinks,
            "brokenLinkStatus":self.broken_link_status,
        });
        if let Some(fields) = view.as_object_mut() {
            for field in [
                "url",
                "title",
                "status",
                "finalStatus",
                "indexability",
                "inlinkCount",
                "internalOutlinkCount",
                "orphanCandidate",
            ] {
                fields.insert(field.into(), self.row[field].clone());
            }
            for field in [
                "crawlDepth",
                "linkDistance",
                "reachability",
                "firstDiscovery",
            ] {
                if let Some(value) = self.row.get(field) {
                    fields.insert(field.into(), value.clone());
                }
            }
        }
        view
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Totals {
    urls: usize,
    broken_targets: usize,
    broken_pages: usize,
    orphan_candidates: usize,
    unmeasured: usize,
    deep_pages: usize,
    deep_link_pages: usize,
    weak_pages: usize,
}

pub(crate) struct Architecture {
    scope: Scope,
    coverage: Value,
    db: Mutex<Connection>,
    crawl_filters: Option<UrlFilterOptions>,
}

fn layer_counts(db: &Connection, key: &str) -> Result<(Vec<Value>, usize)> {
    let mut stmt = db.prepare(&format!(
        "SELECT {key},count(*) FROM nodes GROUP BY {key} ORDER BY {key}"
    ))?;
    let mut rows = stmt.query([])?;
    let mut layers = Vec::new();
    let mut count = 0;
    let mut unknown = None;
    while let Some(row) = rows.next()? {
        count += 1;
        let n: usize = row.get(1)?;
        if let Some(depth) = row.get_ref(0)?.as_str_or_null()? {
            if layers.len() < MAX_GROUPS - usize::from(unknown.is_some()) {
                layers.push(json!({"depth":depth.parse::<u64>()?,"count":n}));
            }
        } else {
            unknown = Some(n);
        }
    }
    if let Some(n) = unknown {
        layers.push(json!({"depth":null,"count":n}));
    }
    Ok((layers, count))
}

fn node(row: &rusqlite::Row<'_>) -> Result<Node> {
    let mut n = Node::new(serde_json::from_str(row.get_ref("data")?.as_str()?)?)
        .ok_or_else(|| anyhow::anyhow!("Invalid stored graph node"))?;
    n.weak = row.get("weak")?;
    n.link_score = row.get("score")?;
    n.broken_link_status = row.get("broken")?;
    n.broken_inlinks = row.get("inbound")?;
    n.broken_outlinks = row.get("outbound")?;
    Ok(n)
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Cluster {
    section: Option<String>,
    count: usize,
    no_path: usize,
    unknown: usize,
    max_distance: Option<u64>,
}

fn depth_key(depth: Option<u64>) -> Option<String> {
    depth.map(|n| format!("{n:020}"))
}

impl Architecture {
    pub(crate) fn read(input: impl Read) -> Result<Option<Self>> {
        Self::from_archive(serde_json::from_reader(crate::resource::json::input(
            input,
        ))?)
    }
    pub(crate) fn read_indexed(input: impl Read) -> Result<(Option<Self>, bool)> {
        let archive: Archive<IgnoredAny> =
            serde_json::from_reader(crate::resource::json::input(input))?;
        let aggregate =
            archive.coverage.as_ref().and_then(|c| c.detail.as_deref()) == Some("aggregated");
        Ok((Self::build(archive)?, aggregate))
    }
    #[cfg(test)]
    pub(crate) fn from_value(input: &Value) -> Result<Option<Self>> {
        Self::from_archive(Archive::deserialize(input)?)
    }
    pub(crate) fn from_spooled(report: &SpooledAudit) -> Result<Option<Self>> {
        let mut archive = Archive::<IgnoredAny>::deserialize(&report.header)?;
        if let Some(index) = &report.inventory {
            let mut pages = Tape::default();
            let mut links = Tape::default();
            index.visit("rows", |_, raw| pages.push(&serde_json::from_str(raw)?))?;
            index.visit("links", |_, raw| links.push(&serde_json::from_str(raw)?))?;
            let target = archive
                .extras
                .get_or_insert_with(Extras::default)
                .crawl_index
                .get_or_insert_with(RecordedIndex::default);
            target.rows = Some(pages);
            target.links = Some(links);
        }
        let Some(mut graph) = Self::build(archive)? else {
            return Ok(None);
        };
        if let Some(scores) = &report.scores {
            let db = graph
                .db
                .get_mut()
                .map_err(|_| anyhow::anyhow!("Graph lock failed"))?;
            let mut stmt = db.prepare("UPDATE nodes SET score=?2 WHERE url=?1")?;
            let mut available = false;
            scores.visit(|url, score| {
                available |= stmt.execute(params![url, score])? != 0;
                Ok(())
            })?;
            graph.coverage["linkScoresAvailable"] = json!(available);
        }
        if report.header["coverage"]["detail"] != "aggregated" {
            for (index, category) in super::rows(&report.header["categoryResults"])
                .iter()
                .enumerate()
            {
                if category["categoryId"] != "links" {
                    continue;
                }
                let mut rows = report.rows(index)?;
                while let Some(row) = rows.compact_row()? {
                    let row: RecordedRule = serde_json::from_slice(row)?;
                    if let Some(details) = row.into_broken_details() {
                        graph.record_link_checks(details)?;
                    }
                }
            }
        }
        Ok(Some(graph))
    }

    fn apply_scores(
        &mut self,
        scores: Option<ScoreMap>,
        summary: Option<ScoreSummary>,
    ) -> Result<()> {
        let db = self
            .db
            .get_mut()
            .map_err(|_| anyhow::anyhow!("Graph lock failed"))?;
        let ranking = summary.and_then(|s| s.lowest_indexable);
        self.coverage["weakRankingAvailable"] = json!(ranking.is_some());
        for rank in ranking.into_iter().flatten() {
            db.prepare_cached("UPDATE nodes SET weak=1 WHERE url=?1")?
                .execute([rank.url])?;
        }
        if let Some(scores) = scores {
            let mut update = db.prepare("UPDATE nodes SET score=?2 WHERE url=?1")?;
            scores.0.visit(|(url, score)| {
                update.execute(params![
                    url,
                    (0.0..=100.0).contains(&score).then_some(score)
                ])?;
                Ok(())
            })?;
        }
        self.coverage["linkScoresAvailable"] = json!(
            db.prepare("SELECT 1 FROM nodes WHERE score IS NOT NULL LIMIT 1")?
                .exists([])?
        );
        Ok(())
    }
    pub(crate) fn apply_indexed_link_row(&mut self, source: &str, details: &str) -> Result<()> {
        let details: BrokenDetails = serde_json::from_str(details)?;
        if details.page_url.as_deref() == Some(source) {
            self.record_link_checks(details)?;
        }
        Ok(())
    }
    fn from_archive(mut archive: Archive<BrokenFindings>) -> Result<Option<Self>> {
        let findings = archive.category_results.take();
        let aggregate =
            archive.coverage.as_ref().and_then(|c| c.detail.as_deref()) == Some("aggregated");
        let Some(mut graph) = Self::build(archive)? else {
            return Ok(None);
        };
        if !aggregate && let Some(findings) = findings {
            findings
                .0
                .visit(|details| graph.record_link_checks(details))?;
        }
        Ok(Some(graph))
    }
    fn record_link_checks(&mut self, details: BrokenDetails) -> Result<()> {
        let Some(source) = details.page_url else {
            return Ok(());
        };
        let db = self
            .db
            .get_mut()
            .map_err(|_| anyhow::anyhow!("Graph lock failed"))?;
        let mut lookup = db.prepare_cached("SELECT broken FROM edges WHERE src=?1 AND dst=?2")?;
        for check in details.broken_links.into_iter().flatten() {
            let Some(status) = check
                .status_code
                .filter(|&s| s <= 599 && is_broken_internal_status(s))
            else {
                continue;
            };
            let Some(mut target) = check.href else {
                continue;
            };
            let mut find = |url: &str| {
                lookup
                    .query_row([&source, url], |r| r.get::<_, Option<u16>>(0))
                    .optional()
            };
            let previous = if let Some(value) = find(&target)? {
                value
            } else {
                let Some(filters) = &self.crawl_filters else {
                    continue;
                };
                if validate_url(&target).is_err() {
                    continue;
                }
                target = UrlFilter::normalize_with_options(&target, filters);
                let Some(value) = find(&target)? else {
                    continue;
                };
                value
            };
            if previous.is_some_and(|old| old <= status) {
                continue;
            }
            db.prepare_cached("UPDATE edges SET broken=?3 WHERE src=?1 AND dst=?2")?
                .execute(params![source, target, status])?;
            if previous.is_none() {
                let changed = db
                    .prepare_cached("UPDATE nodes SET inbound=inbound+1 WHERE url=?1 AND bad=0")?
                    .execute([&target])?;
                if changed > 0 {
                    db.prepare_cached("UPDATE nodes SET outbound=outbound+1 WHERE url=?1")?
                        .execute([&source])?;
                }
            }
            db.prepare_cached(
                "UPDATE nodes SET broken=?2 WHERE url=?1 AND (broken IS NULL OR broken>?2)",
            )?
            .execute(params![target, status])?;
        }
        Ok(())
    }
    fn build<F>(archive: Archive<F>) -> Result<Option<Self>> {
        let Some(extras) = archive.extras else {
            return Ok(None);
        };
        let Some(index) = extras.crawl_index else {
            return Ok(None);
        };
        let Some(rows) = index.rows else {
            return Ok(None);
        };
        let db = crate::resource::temporary_database()?;
        db.execute_batch("CREATE TABLE nodes(url TEXT PRIMARY KEY,data TEXT,host TEXT,origin TEXT,bad INTEGER,section TEXT,depth TEXT,distance TEXT,
                measured INTEGER,orphan INTEGER,has_distance INTEGER,weak INTEGER DEFAULT 0,score REAL,broken INTEGER,inbound INTEGER DEFAULT 0,outbound INTEGER DEFAULT 0, first_page INTEGER,sort_depth TEXT) WITHOUT ROWID;
            CREATE TABLE edges(src TEXT,dst TEXT,followed INTEGER,nofollow INTEGER,broken INTEGER, PRIMARY KEY(src,dst)) WITHOUT ROWID;
            CREATE INDEX incoming ON edges(dst,src);
            BEGIN;")?;
        let mut unmeasured = false;
        rows.visit(|row|{
            let Some(node)=Node::new(row) else{return Ok(())};
            let measured=measurement(&node.row)=="measured";
            let added=db.prepare_cached("INSERT OR IGNORE INTO nodes(url,data,host,origin,bad,section,depth,distance,measured,orphan,has_distance) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)")?.execute(params![node.url(),serde_json::to_string(&node.row)?,node.host,node.final_host.as_ref().unwrap_or(&node.host),node.bad_http,node.group,depth_key(node.depth()),depth_key(node.link_distance()),measured,node.row["orphanCandidate"]==true,node.row.get("linkDistance").is_some()])?;
            unmeasured|=added!=0&&!measured;
            Ok(())
        })?;
        let links_recorded = index.links.is_some();
        if let Some(links) = index.links {
            let mut insert=db.prepare("INSERT INTO edges(src,dst,followed,nofollow)
                SELECT ?1,?2,?3,?4 FROM nodes a JOIN nodes b ON a.origin=b.host WHERE a.url=?1 AND b.url=?2
                ON CONFLICT(src,dst) DO UPDATE SET followed=min(4294967295,followed+?3),nofollow=min(4294967295,nofollow+?4)")?;
            links.visit(|link| {
                if let (Some(a), Some(b)) = (link.source_url, link.target_url)
                    && a != b
                {
                    insert.execute(params![
                        a,
                        b,
                        link.link_type.as_deref() == Some("follow"),
                        link.link_type.as_deref() == Some("nofollow")
                    ])?;
                }
                Ok(())
            })?;
        }
        db.execute_batch("UPDATE nodes SET inbound=(SELECT count(*) FROM edges WHERE dst=nodes.url) WHERE bad=1;
            UPDATE nodes SET outbound=(SELECT count(*) FROM edges JOIN nodes t ON t.url=edges.dst WHERE src=nodes.url AND t.bad=1);
            CREATE INDEX groups ON nodes(section); CREATE INDEX depths ON nodes(depth); CREATE INDEX distances ON nodes(distance);")?;
        let has_edges = db.prepare("SELECT 1 FROM edges LIMIT 1")?.exists([])?;
        let mut scope = index.scope.unwrap_or_default();
        scope.entry = scope.entry.filter(|url| validate_url(url).is_ok());
        scope.display_entry = scope.entry.as_deref().and_then(|entry| {
            super::detail::evidence_url(validate_url(entry).ok()?).map(|(url, _)| url)
        });
        db.execute(
            "UPDATE nodes SET first_page=(url IS NOT ?1), sort_depth=coalesce(depth,?2)",
            params![scope.entry, depth_key(Some(u64::MAX))],
        )?;
        db.execute_batch("CREATE INDEX ordering ON nodes(first_page,sort_depth,url)")?;
        let coverage = archive.coverage.unwrap_or_default();
        let index_coverage = index.coverage.unwrap_or_default();
        let attempted = coverage.attempted.or(index_coverage.attempted);
        let measured = coverage.measured.or(index_coverage.measured);
        let not_fetched = coverage.not_fetched.or(index_coverage.not_fetched);
        let discovery = coverage
            .discovery
            .or(index_coverage.discovery)
            .unwrap_or_default();
        let graph_available =
            links_recorded && (measured.is_some_and(|count| count > 0) || has_edges);
        let page_limit = archive
            .run
            .as_ref()
            .and_then(|run| run.max_pages)
            .filter(|limit| *limit > 0);
        let at_page_limit = page_limit
            .zip(archive.crawled_pages.or(attempted).or(measured))
            .is_some_and(|(limit, count)| count >= limit);
        let limited = archive.completion_state.as_deref() == Some("completed-with-gaps")
            || at_page_limit
            || disposition_limited(
                scope.mode.as_deref(),
                attempted,
                measured,
                not_fetched,
                &discovery,
                graph_available,
            )
            || unmeasured;
        let mut coverage = json!({"attempted":attempted,"measured":measured,"notFetched":not_fetched,
                "pageLimit":page_limit,"atPageLimit":at_page_limit,
                "eligible":discovery.eligible,"unmeasured":discovery.unmeasured,"graphAvailable":graph_available,"limited":limited});
        if let Some(depth_limited) = discovery.depth_limited {
            coverage["depthLimited"] = json!(depth_limited);
        }
        let mut output = Self {
            scope,
            coverage,
            db: Mutex::new(db),
            crawl_filters: archive.run.and_then(|run| run.crawl_filters),
        };
        output.apply_scores(extras.link_scores, extras.link_score_summary)?;
        Ok(Some(output))
    }

    pub(crate) fn response(&self, query: &Query<'_>) -> Result<Option<Value>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("Graph lock failed"))?;
        let focus = query.focus;
        let mut visible = Vec::with_capacity(query.limit);
        let mut included = HashSet::with_capacity(query.limit);
        let mut include = |url: &str| {
            if visible.len() < query.limit && included.insert(url.to_owned()) {
                visible.push(url.to_owned());
            }
        };
        if let Some(url) = focus {
            if !db
                .prepare("SELECT 1 FROM nodes WHERE url=?1")?
                .exists([url])?
            {
                return Ok(None);
            }
            include(url);
            let mut outgoing =
                db.prepare("SELECT dst FROM edges WHERE src=?1 ORDER BY dst LIMIT ?2")?;
            let mut incoming =
                db.prepare("SELECT src FROM edges WHERE dst=?1 ORDER BY src LIMIT ?2")?;
            let mut out = outgoing.query(params![url, query.limit])?;
            let mut inc = incoming.query(params![url, query.limit])?;
            for _ in 0..query.limit {
                if let Some(row) = out.next()? {
                    include(row.get_ref(0)?.as_str()?);
                }
                if let Some(row) = inc.next()? {
                    include(row.get_ref(0)?.as_str()?);
                }
            }
        }
        let total: usize = db.query_row("SELECT count(*) FROM nodes", [], |r| r.get(0))?;
        let mut matches = 0;
        let unfiltered = query.issue.is_none()
            && query.group.is_none()
            && query.depth.is_none()
            && query.link_distance.is_none()
            && !query.inventory.has_filters()
            && !query.segment.has_filters();
        let mut clusters: Vec<Cluster> = Vec::new();
        if query.overview {
            // The section index keeps equal paths together. All overflow belongs to
            // the last selectable bucket.
            let mut statement = db.prepare("SELECT *,json_extract(data,'$.reachability') AS reach FROM nodes ORDER BY section, url")?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                if !unfiltered && !query.matches(&node(row)?) {
                    continue;
                }
                let section = row.get_ref("section")?.as_str()?;
                if clusters.len() < MAX_GROUPS
                    && clusters.last().and_then(|c| c.section.as_deref()) != Some(section)
                {
                    clusters.push(Cluster {
                        section: Some(section.to_owned()),
                        ..Cluster::default()
                    });
                }
                let index = clusters.len() - 1;
                let cluster = &mut clusters[index];
                if cluster.section.as_deref() != Some(section) {
                    cluster.section = None;
                }
                cluster.count += 1;
                if let Some(distance) = row.get::<_, Option<String>>("distance")? {
                    cluster.max_distance = cluster.max_distance.max(Some(distance.parse()?));
                } else if matches!(
                    row.get_ref("reach")?.as_str().ok(),
                    Some("unreachable-linked" | "orphan-candidate")
                ) {
                    cluster.no_path += 1;
                } else {
                    cluster.unknown += 1;
                }
                if query.cluster.is_none_or(|selected| selected == index) {
                    if focus.is_none() && matches >= query.offset {
                        include(row.get_ref("url")?.as_str()?);
                    }
                    matches += 1;
                }
            }
        } else if unfiltered {
            matches = total;
            if focus.is_none() {
                let mut stmt = db.prepare(
                    "SELECT url FROM nodes ORDER BY first_page,sort_depth,url LIMIT ?1 OFFSET ?2",
                )?;
                let mut rows = stmt.query(params![query.limit, query.offset])?;
                while let Some(row) = rows.next()? {
                    include(row.get_ref(0)?.as_str()?);
                }
            }
        } else {
            let mut stmt = db.prepare("SELECT * FROM nodes ORDER BY first_page,sort_depth,url")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let n = node(row)?;
                if query.matches(&n) {
                    if focus.is_none() && matches >= query.offset {
                        include(n.url());
                    }
                    matches += 1;
                }
            }
        }
        let mut nodes = Vec::new();
        let mut get = db.prepare("SELECT * FROM nodes WHERE url=?1")?;
        for url in &visible {
            let mut rows = get.query([url])?;
            let mut view = node(
                rows.next()?
                    .ok_or_else(|| anyhow::anyhow!("Missing graph node"))?,
            )?
            .view();
            if let Some(first) = view.get_mut("firstDiscovery")
                && first["parent"]
                    .as_str()
                    .is_some_and(|url| !included.contains(url))
            {
                first["parent"] = Value::Null;
                first["outsideWindow"] = json!(true);
            }
            nodes.push(view);
        }
        let mut edges = Vec::new();
        let (mut visible_total, mut shown_incoming, mut shown_outgoing) = (0usize, 0usize, 0usize);
        let mut neighbors=db.prepare("SELECT e.dst,e.followed,e.nofollow,e.broken,n.bad FROM edges e JOIN nodes n ON n.url=e.dst
            WHERE e.src=?1 AND e.dst IN (SELECT value FROM json_each(?2)) ORDER BY e.dst")?;
        let targets = serde_json::to_string(&visible)?;
        for focused_only in [true, false] {
            if focused_only && focus.is_none() {
                continue;
            }
            for src in &visible {
                let mut found = neighbors.query(params![src, targets])?;
                while let Some(row) = found.next()? {
                    let dst = row.get_ref(0)?.as_str()?;
                    let incoming = focus == Some(dst);
                    let outgoing = focus == Some(src.as_str());
                    if (incoming || outgoing) != focused_only {
                        continue;
                    }
                    visible_total += 1;
                    if edges.len() >= MAX_EDGES {
                        continue;
                    }
                    shown_incoming += usize::from(incoming);
                    shown_outgoing += usize::from(outgoing);
                    let status: Option<u16> = row.get(3)?;
                    edges.push(json!({"sourceUrl":src,"targetUrl":dst,"followed":row.get::<_,u32>(1)?,"nofollow":row.get::<_,u32>(2)?,
                       "broken":row.get::<_,bool>(4)?||status.is_some(),"brokenLinkStatus":status}));
                }
            }
        }
        let focused = if let Some(url) = focus {
            let incoming: usize =
                db.query_row("SELECT count(*) FROM edges WHERE dst=?1", [url], |r| {
                    r.get(0)
                })?;
            let outgoing: usize =
                db.query_row("SELECT count(*) FROM edges WHERE src=?1", [url], |r| {
                    r.get(0)
                })?;
            json!({"url":url,"incoming":incoming,"outgoing":outgoing,"shownIncoming":shown_incoming,"shownOutgoing":shown_outgoing})
        } else {
            Value::Null
        };
        let mut groups = Vec::new();
        let mut grouped = db.prepare(
            "SELECT section,count(*),sum(inbound>0),sum(orphan),sum(measured=0) FROM nodes
             GROUP BY section ORDER BY section=?1 DESC,count(*) DESC,section LIMIT ?2",
        )?;
        let mut group_rows = grouped.query(params![query.group, MAX_GROUPS])?;
        while let Some(r) = group_rows.next()? {
            let key = r.get_ref(0)?.as_str()?;
            groups.push(json!({"key":key,"label":key,"count":r.get::<_,usize>(1)?,"brokenTargets":r.get::<_,usize>(2)?,
                "orphanCandidates":r.get::<_,usize>(3)?,"unmeasured":r.get::<_,usize>(4)?}));
        }
        let group_count: usize =
            db.query_row("SELECT count(DISTINCT section) FROM nodes", [], |r| {
                r.get(0)
            })?;
        let edge_count: usize = db.query_row("SELECT count(*) FROM edges", [], |r| r.get(0))?;
        let summary=db.query_row("SELECT count(*) FILTER(WHERE inbound>0),count(*) FILTER(WHERE outbound>0),count(*) FILTER(WHERE orphan),
             count(*) FILTER(WHERE NOT measured),count(*) FILTER(WHERE depth>=?1),count(*) FILTER(WHERE distance>=?1),count(*) FILTER(WHERE weak) FROM nodes",
             [depth_key(Some(DEEP_PAGE))],|r|Ok(Totals{urls:total,broken_targets:r.get(0)?,broken_pages:r.get(1)?,orphan_candidates:r.get(2)?,unmeasured:r.get(3)?,deep_pages:r.get(4)?,deep_link_pages:r.get(5)?,weak_pages:r.get(6)?}))?;
        let (depths, depth_count) = layer_counts(&db, "depth")?;
        let mut view = json!({"scope":self.scope,"coverage":self.coverage,"summary":summary,"matches":matches,"groups":groups,"groupCount":group_count,
            "depths":depths,"depthCount":depth_count,"nodes":nodes,"edges":edges,"focused":focused,
            "links":{"visible":edges.len(),"total":visible_total,"recordedTotal":edge_count,"truncated":edges.len()<visible_total}});
        if db
            .prepare("SELECT 1 FROM nodes WHERE has_distance LIMIT 1")?
            .exists([])?
        {
            let (distances, count) = layer_counts(&db, "distance")?;
            view["linkDistances"] = json!(distances);
            view["linkDistanceCount"] = json!(count);
        }
        if query.overview {
            for section in clusters.iter_mut().filter_map(|c| c.section.as_mut()) {
                if section.len() > 200 {
                    section.truncate(section.floor_char_boundary(200));
                    section.push('…');
                }
            }
            view["clusters"] = json!(clusters);
        }
        Ok(Some(view))
    }
}
fn disposition_limited(
    mode: Option<&str>,
    attempted: Option<u64>,
    measured: Option<u64>,
    not_fetched: Option<u64>,
    discovery: &DiscoveryCoverage,
    graph_available: bool,
) -> bool {
    mode != Some("linked")
        || !graph_available
        || attempted.is_none()
        || measured.is_none()
        || attempted
            .zip(measured)
            .is_some_and(|(attempted, measured)| measured < attempted)
        || not_fetched.is_some_and(|count| count > 0)
        || discovery.unmeasured.is_some_and(|count| count > 0)
        || discovery.depth_limited.is_some_and(|count| count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "https://example.test/?token=private";
    const BROKEN: &str = "https://example.test/shop/removed";
    const MAINTENANCE: &str = "https://example.test/shop/maintenance";
    const UNKNOWN: &str = "https://example.test/blog/unfetched";
    const ORPHAN: &str = "https://example.test/blog/quiet";
    const UNLINKED_404: &str = "https://example.test/unlinked-404";
    const EXTERNAL: &str = "https://other.test/link";

    fn response(graph: &Architecture, fields: &[(&str, &str)]) -> Option<Value> {
        graph
            .response(
                &Query::parse(|key| {
                    fields
                        .iter()
                        .find(|field| field.0 == key)
                        .map(|field| field.1)
                })
                .unwrap(),
            )
            .unwrap()
    }

    fn urls(view: &Value) -> Vec<&str> {
        super::super::rows(&view["nodes"])
            .iter()
            .filter_map(|row| row["url"].as_str())
            .collect()
    }

    #[test]
    fn only_observed_internal_destinations_define_broken_targets() {
        let row = |url, status, depth, measurement, orphan| {
            json!({
                "url":url,"status":status,"finalStatus":status,"depth":depth,"measurement":measurement,"orphanCandidate":orphan,
            })
        };
        let edge = |source, target, link_type| {
            json!({
                "sourceUrl":source,"targetUrl":target,"linkType":link_type,"anchor":"An anchor that should not be exposed",
            })
        };
        let fixture = json!({
            "coverage":{"attempted":7,"measured":6,"discovery":{"eligible":7,"unmeasured":1}},
            "extras":{
                "crawlIndex":{
                    "scope":{"entry":ENTRY,"mode":"linked","seeds":["sensitive-raw-input"]},
                    "rows":[
                        row(ENTRY,Some(200),Some(0),"measured",false),
                        row(BROKEN,Some(404),Some(1),"measured",false),
                        row(MAINTENANCE,Some(503),Some(2),"measured",false),
                        row(UNLINKED_404,Some(404),Some(2),"measured",false),
                        row(UNKNOWN,Some(410),None,"not-fetched",false),
                        row(ORPHAN,Some(200),Some(4),"measured",true),
                        row(EXTERNAL,Some(500),Some(2),"measured",false),
                    ],
                    "links":[edge(ENTRY,BROKEN,"follow"),edge(ENTRY,BROKEN,"nofollow"),
                        edge(ENTRY,MAINTENANCE,"follow"),edge(ENTRY,UNKNOWN,"follow"),
                        edge(ENTRY,EXTERNAL,"follow"),edge(ENTRY,ENTRY,"follow")],
                },
                "linkScores":{ENTRY:100,BROKEN:0,ORPHAN:6.5},
                "linkScoreSummary":{"lowestIndexable":[{"url":ORPHAN,"score":6.5}]},
            }
        });
        let graph = Architecture::from_value(&fixture).unwrap().unwrap();
        let broken = response(&graph, &[("issue", "broken")]).unwrap();
        assert_eq!(urls(&broken), [BROKEN]);
        assert_eq!(broken["matches"], 1);
        assert_eq!(broken["summary"]["brokenTargets"], 1);
        assert_eq!(broken["summary"]["brokenPages"], 1);
        assert_eq!(broken["summary"]["orphanCandidates"], 1);
        assert_eq!(broken["summary"]["weakPages"], 1);
        assert_eq!(broken["summary"]["unmeasured"], 1);
        assert_eq!(broken["coverage"]["limited"], true);
        assert_eq!(broken["nodes"][0]["linkScore"], 0.0);
        assert_eq!(broken["scope"]["displayEntry"], "https://example.test/");
        assert!(broken["scope"]["seeds"].is_null());

        let focus = response(&graph, &[("focus", ENTRY), ("q", "quiet")]).unwrap();
        assert_eq!(focus["matches"], 1);
        assert_eq!(urls(&focus), [ENTRY, UNKNOWN, MAINTENANCE, BROKEN]);
        assert_eq!(focus["nodes"][0]["displayUrl"], "https://example.test/");
        assert_eq!(focus["nodes"][0]["queryRedacted"], true);
        assert_eq!(focus["nodes"][0]["brokenOutlinkCount"], 1);
        assert_eq!(focus["focused"]["outgoing"], 3);
        assert_eq!(focus["focused"]["shownOutgoing"], 3);
        let edge = super::super::rows(&focus["edges"])
            .iter()
            .find(|edge| edge["targetUrl"] == BROKEN)
            .unwrap();
        assert_eq!(edge["followed"], 1);
        assert_eq!(edge["nofollow"], 1);
        assert!(edge["anchor"].is_null());
        assert_eq!(
            urls(&response(&graph, &[("issue", "deep"), ("group", "/blog")]).unwrap()),
            [ORPHAN]
        );
        assert_eq!(
            urls(&response(&graph, &[("issue", "weak")]).unwrap()),
            [ORPHAN]
        );
        assert_eq!(
            urls(&response(&graph, &[("issue", "unmeasured"), ("depth", "unknown")]).unwrap()),
            [UNKNOWN]
        );
        assert!(response(&graph, &[("focus", "https://example.test/not-recorded")]).is_none());
    }

    #[test]
    fn archived_coverage_and_non_supported_filters_are_explicit() {
        let result = json!({
            "coverage":null,
            "extras":{"crawlIndex":{"scope":null,"rows":[{"url":ENTRY}],"links":null}},
        });
        let graph = Architecture::read(result.to_string().as_bytes())
            .unwrap()
            .unwrap();
        let view = response(&graph, &[("statusClass", "none")]).unwrap();
        assert_eq!(view["coverage"]["graphAvailable"], false);
        assert_eq!(view["coverage"]["linkScoresAvailable"], false);
        assert_eq!(view["coverage"]["weakRankingAvailable"], false);
        assert_eq!(view["coverage"]["limited"], true);
        assert!(view["nodes"][0]["linkScore"].is_null());
        assert!(view["nodes"][0]["depth"].is_null());
        assert!(
            Architecture::read(r#"{"extras":{"crawlIndex":null}}"#.as_bytes())
                .unwrap()
                .is_none()
        );
        for (key, value) in [
            ("focus", "javascript:alert(1)"),
            ("focus", "https://user:pass@example.test/"),
            ("limit", "81"),
            ("depth", "-1"),
            ("offset", "1000001"),
            ("issue", "unsupported"),
        ] {
            assert!(
                Query::parse(|requested| (requested == key).then_some(value)).is_err(),
                "{key}"
            );
        }
    }

    #[test]
    fn clusters_keep_disconnected_and_unknown_paths_separate() {
        let graph = Architecture::from_value(&json!({"extras":{"crawlIndex":{"rows":[
            {"url":"https://example.test/a/a","linkDistance":3},
            {"url":"https://example.test/a/b","linkDistance":null,"reachability":"unreachable-linked"},
            {"url":"https://example.test/a/c"}
        ]}}})).unwrap().unwrap();
        let data = response(&graph, &[("overview", "1")]).unwrap();
        assert_eq!(
            data["clusters"],
            json!([{"section":"/a","count":3,"maxDistance":3,"noPath":1,"unknown":1}])
        );
    }

    #[test]
    fn observed_distance_filters_do_not_change_recorded_scheduling_depth() {
        let result = json!({
            "extras":{"crawlIndex":{"scope":{"entry":ENTRY,"mode":"linked"},"rows":[
                {"url":ENTRY,"depth":0,"crawlDepth":0,"linkDistance":0},
                {"url":ORPHAN,"depth":0,"crawlDepth":0,"linkDistance":null,"reachability":"orphan-candidate"},
                {"url":UNKNOWN,"depth":6,"crawlDepth":6,"linkDistance":2}
            ],"links":[]}}
        });
        let graph = Architecture::from_value(&result).unwrap().unwrap();
        assert_eq!(
            urls(&response(&graph, &[("linkDistance", "unknown")]).unwrap()),
            [ORPHAN]
        );
        assert_eq!(
            urls(&response(&graph, &[("depth", "6")]).unwrap()),
            [UNKNOWN]
        );
        let observed = response(&graph, &[("linkDistance", "2")]).unwrap();
        assert_eq!(urls(&observed), [UNKNOWN]);
        assert_eq!(observed["nodes"][0]["depth"], 6);
        assert_eq!(observed["nodes"][0]["linkDistance"], 2);
        assert_eq!(observed["summary"]["deepPages"], 1);
        assert_eq!(observed["summary"]["deepLinkPages"], 0);
    }

    #[test]
    fn link_probes_confirm_only_the_recorded_referrer_and_leave_page_measurement_unknown() {
        let other_source = "https://example.test/other";
        let unlinked = "https://example.test/unlinked";
        let mut fixture = json!({
            "run":{"maxPages":2,"crawlFilters":{"allowQueryParams":["lang"]}},
            "coverage":{"attempted":3,"measured":2,"detail":"per-page"},
            "categoryResults":[{"categoryId":"links","results":[
                {"ruleId":"links-broken-internal","status":"fail","details":{"pageUrl":ENTRY,"brokenLinks":[
                    {"href":format!("{UNKNOWN}?tracking=1"),"statusCode":410},
                    {"href":unlinked,"statusCode":404},
                    {"href":UNKNOWN,"statusCode":503},
                ]}},
                {"ruleId":"links-broken-internal","status":"fail","affectedPages":3,"details":{"pageUrl":other_source,"brokenLinks":[
                    {"href":UNKNOWN,"statusCode":404},
                ]}},
            ]}],
            "extras":{"crawlIndex":{
                "scope":{"entry":ENTRY,"mode":"linked"},
                "rows":[{"url":ENTRY,"status":200},{"url":other_source,"status":200},{"url":UNKNOWN},{"url":unlinked}],
                "links":[{"sourceUrl":ENTRY,"targetUrl":UNKNOWN},{"sourceUrl":other_source,"targetUrl":UNKNOWN}],
            }},
        });
        let graph = Architecture::read(fixture.to_string().as_bytes())
            .unwrap()
            .unwrap();
        let filtered = response(&graph, &[("issue", "broken")]).unwrap();
        assert_eq!(urls(&filtered), [UNKNOWN]);
        assert_eq!(filtered["nodes"][0]["measurement"], "not-fetched");
        assert!(filtered["nodes"][0]["status"].is_null());
        assert!(filtered["nodes"][0]["finalStatus"].is_null());
        assert_eq!(filtered["nodes"][0]["brokenLinkStatus"], 410);
        assert_eq!(filtered["nodes"][0]["brokenInlinkCount"], 1);
        let focused = response(&graph, &[("focus", UNKNOWN)]).unwrap();
        for edge in super::super::rows(&focused["edges"]) {
            let checked = edge["sourceUrl"] == ENTRY;
            assert_eq!(edge["broken"], checked);
            assert_eq!(edge["brokenLinkStatus"].as_u64(), checked.then_some(410));
        }
        fixture["coverage"]["detail"] = json!("aggregated");
        let graph = Architecture::from_value(&fixture).unwrap().unwrap();
        assert_eq!(
            response(&graph, &[("issue", "broken")]).unwrap()["matches"],
            0
        );
    }

    #[test]
    fn large_crawls_preserve_search_and_bound_the_visible_graph() {
        let address = |i| format!("https://example.test/section-{i}/");
        let fixture = json!({
            "run":{"maxPages":10_000},"crawledPages":10_000,
            "coverage":{"attempted":10_000,"measured":9_999,"detail":"per-page"},
            "categoryResults":[{"categoryId":"links","results":[{
                "ruleId":"links-broken-internal","status":"fail",
                "details":{"pageUrl":address(0),"brokenLinks":[{"href":address(9_999),"statusCode":410}]},
            }]}],
            "extras":{"crawlIndex":{
                "scope":{"mode":"linked","entry":address(0)},
                "rows":(0..10_000).map(|i|json!({"url":address(i),"status":(i != 9_999).then_some(200),"depth":if i == 0 {0} else {1}})).collect::<Vec<_>>(),
                "links":(1..10_000).map(|i|json!({"sourceUrl":address(0),"targetUrl":address(i),"linkType":"follow"}))
                    .chain((1..80).flat_map(|i| (1..80).filter(move |&j| i != j).map(move |j|
                        json!({"sourceUrl":address(i),"targetUrl":address(j),"linkType":"follow"}))))
                    .collect::<Vec<_>>(),
            }},
        });
        let graph = Architecture::read(fixture.to_string().as_bytes())
            .unwrap()
            .unwrap();
        let view = response(&graph, &[("limit", "80"), ("focus", &address(0))]).unwrap();
        assert_eq!(view["matches"], 10_000);
        assert_eq!(view["coverage"]["atPageLimit"], true);
        assert_eq!(view["coverage"]["limited"], true);
        assert_eq!(view["focused"]["outgoing"], 9_999);
        assert_eq!(view["focused"]["shownOutgoing"], 79);
        assert_eq!(view["nodes"].as_array().unwrap().len(), MAX_NODES);
        assert!(view["edges"].as_array().unwrap().len() <= MAX_EDGES);
        assert_eq!(view["groupCount"], 10_000);
        let all = response(&graph, &[("overview", "1")]).unwrap();
        let groups = all["clusters"].as_array().unwrap();
        assert_eq!(groups.len(), MAX_GROUPS);
        assert_eq!(
            groups
                .iter()
                .map(|r| r["count"].as_u64().unwrap())
                .sum::<u64>(),
            10_000
        );
        assert!(groups.last().unwrap()["section"].is_null());
        let tail = response(&graph, &[("overview", "1"), ("cluster", "39")]).unwrap();
        assert_eq!(tail["matches"], 10_000 - (MAX_GROUPS - 1));
        assert_eq!(tail["clusters"], all["clusters"]);
        assert_eq!(urls(&tail).len(), DEFAULT_NODES);
        let filtered = response(
            &graph,
            &[("overview", "1"), ("q", "/section-9999/"), ("cluster", "0")],
        )
        .unwrap();
        assert_eq!(filtered["clusters"][0]["count"], 1);
        assert_eq!(urls(&filtered), [address(9_999)]);
        assert_eq!(view["groups"].as_array().unwrap().len(), MAX_GROUPS);
        let page = response(
            &graph,
            &[
                ("q", "/section-9999/"),
                ("group", "/section-9999"),
                ("issue", "broken"),
            ],
        )
        .unwrap();
        assert_eq!(urls(&page), [address(9_999)]);
        assert_eq!(page["groups"][0]["key"], "/section-9999");
        assert_eq!(page["nodes"][0]["brokenLinkStatus"], 410);
        assert_eq!(page["nodes"][0]["measurement"], "not-fetched");
    }

    #[test]
    fn dense_graph_caps_edges_after_preserving_visible_focus_relationships() {
        let address = |i| format!("https://example.test/dense/{i}/");
        let fixture = json!({
            "coverage":{"attempted":40,"measured":40},
            "extras":{"crawlIndex":{
                "scope":{"mode":"linked","entry":address(0)},
                "rows":(0..40).map(|i|json!({"url":address(i),"status":200,"depth":i})).collect::<Vec<_>>(),
                "links":(0..40).flat_map(|i| (0..40).filter(move |&j| i != j).map(move |j|
                    json!({"sourceUrl":address(i),"targetUrl":address(j),"linkType":"follow"})))
                    .collect::<Vec<_>>(),
            }},
        });
        let graph = Architecture::from_value(&fixture).unwrap().unwrap();
        let view = response(&graph, &[("focus", &address(0))]).unwrap();
        assert_eq!(view["nodes"].as_array().unwrap().len(), DEFAULT_NODES);
        assert_eq!(view["links"]["total"], DEFAULT_NODES * (DEFAULT_NODES - 1));
        assert_eq!(view["links"]["visible"], MAX_EDGES);
        assert_eq!(view["links"]["truncated"], true);
        assert_eq!(view["focused"]["shownIncoming"], DEFAULT_NODES - 1);
        assert_eq!(view["focused"]["shownOutgoing"], DEFAULT_NODES - 1);
    }
}

#[cfg(test)]
mod adjacency_tests {
    use super::*;

    #[test]
    fn disk_adjacency_preserves_source_and_target_edge_order() -> Result<()> {
        let pairs = [
            (0, 0),
            (0, 2),
            (0, 4),
            (2, 0),
            (2, 2),
            (4, 2),
            (4, 4),
            (3, 2),
            (2, 1),
        ];
        let url = |i| format!("https://example.test/{i}");
        let rows = (0..6).map(|i| json!({"url":url(i)})).collect::<Vec<_>>();
        let links = pairs
            .iter()
            .rev()
            .map(|&(s, t)| json!({"sourceUrl":url(s),"targetUrl":url(t),"linkType":"follow"}))
            .collect::<Vec<_>>();
        let graph = Architecture::from_value(
            &json!({"extras":{"crawlIndex":{"links":links,"rows":rows}}}),
        )?
        .unwrap();
        let db = graph.db.lock().unwrap();
        for id in 0..6 {
            for (key, other) in [("src", "dst"), ("dst", "src")] {
                let mut expected = pairs
                    .iter()
                    .filter(|(s, t)| s != t)
                    .filter_map(|&(s, t)| {
                        let (a, b) = if key == "src" { (s, t) } else { (t, s) };
                        (a == id).then(|| url(b))
                    })
                    .collect::<Vec<_>>();
                expected.sort();
                let mut stmt = db.prepare(&format!(
                    "SELECT {other} FROM edges WHERE {key}=?1 ORDER BY {other}"
                ))?;
                let actual = stmt
                    .query_map([url(id)], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                assert_eq!(actual, expected);
            }
        }
        Ok(())
    }
}
