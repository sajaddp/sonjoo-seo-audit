//! Compact, read-only views of recorded crawl relationships.

use super::{measurement, text, InventoryQuery};
use crate::{
    context::validate_url,
    engine::SpooledAudit,
    rules::group3::is_broken_internal_status,
    url_filter::{UrlFilter, UrlFilterOptions},
};
use anyhow::{bail, Result};
use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::io::Read;
use std::ops::Range;
use std::sync::OnceLock;

const DEFAULT_NODES: usize = 36;
const MAX_NODES: usize = 80;
const MAX_EDGES: usize = 240;
const MAX_GROUPS: usize = 40;
const DEEP_PAGE: u64 = 4;

pub(crate) struct Query<'a> {
    inventory: InventoryQuery<'a>,
    issue: Option<&'a str>,
    group: Option<&'a str>,
    depth: Option<Option<u64>>,
    link_distance: Option<Option<u64>>,
    pub(crate) focus: Option<&'a str>,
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
            inventory,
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
    link_scores: Option<HashMap<String, f64>>,
    link_score_summary: Option<ScoreSummary>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Scores {
    link_scores: Option<HashMap<String, f64>>,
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
    rows: Option<Vec<Value>>,
    links: Option<RecordedLinks>,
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
struct BrokenFindings(Vec<BrokenDetails>);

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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrokenDetails {
    page_url: Option<String>,
    broken_links: Option<Vec<BrokenCheck>>,
}

#[derive(Deserialize)]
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
                            findings.0.extend(row.into_broken_details());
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
                    findings.0.extend(category.0 .0);
                }
                Ok(findings)
            }
        }

        input.deserialize_seq(Categories)
    }
}

#[derive(Default)]
struct RecordedLinks {
    urls: HashMap<String, usize>,
    pairs: HashMap<(usize, usize), EdgeCounts>,
}

#[derive(Clone, Copy, Default, Serialize)]
struct EdgeCounts {
    followed: u32,
    nofollow: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedLink {
    source_url: Option<String>,
    target_url: Option<String>,
    link_type: Option<String>,
}

impl<'de> Deserialize<'de> for RecordedLinks {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct LinksVisitor;

        impl<'de> Visitor<'de> for LinksVisitor {
            type Value = RecordedLinks;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("the recorded crawl links")
            }

            fn visit_seq<S: SeqAccess<'de>>(
                self,
                mut sequence: S,
            ) -> Result<RecordedLinks, S::Error> {
                let mut links = RecordedLinks::default();
                while let Some(link) = sequence.next_element::<RecordedLink>()? {
                    let (Some(source), Some(target)) = (link.source_url, link.target_url) else {
                        continue;
                    };
                    if source == target {
                        continue;
                    }
                    let mut intern = |url| {
                        let next = links.urls.len();
                        *links.urls.entry(url).or_insert(next)
                    };
                    let pair = (intern(source), intern(target));
                    let counts = links.pairs.entry(pair).or_default();
                    match link.link_type.as_deref() {
                        Some("follow") => counts.followed = counts.followed.saturating_add(1),
                        Some("nofollow") => counts.nofollow = counts.nofollow.saturating_add(1),
                        _ => {}
                    }
                }
                Ok(links)
            }
        }

        input.deserialize_seq(LinksVisitor)
    }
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
            for field in ["crawlDepth", "linkDistance", "reachability"] {
                if let Some(value) = self.row.get(field) {
                    fields.insert(field.into(), value.clone());
                }
            }
        }
        view
    }
}

#[derive(Clone, Copy)]
struct Edge {
    source: usize,
    target: usize,
    counts: EdgeCounts,
    broken_link_status: Option<u16>,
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

impl Totals {
    fn record(&mut self, node: &Node) {
        self.urls += 1;
        self.broken_targets += usize::from(node.broken_inlinks > 0);
        self.broken_pages += usize::from(node.broken_outlinks > 0);
        self.orphan_candidates += usize::from(node.row["orphanCandidate"] == true);
        self.unmeasured += usize::from(measurement(&node.row) != "measured");
        self.deep_pages += usize::from(node.depth().is_some_and(|depth| depth >= DEEP_PAGE));
        self.deep_link_pages +=
            usize::from(node.link_distance().is_some_and(|depth| depth >= DEEP_PAGE));
        self.weak_pages += usize::from(node.weak);
    }
}

// Outgoing adjacency is already sorted in the edge array. Incoming
// adjacency uses one stable permutation of those same edges.
struct Adjacency {
    outgoing: Vec<usize>,
    incoming: Vec<usize>,
    incoming_edges: Vec<usize>,
}

impl Adjacency {
    fn new(nodes: usize, edges: &[Edge]) -> Self {
        let mut outgoing = vec![0; nodes + 1];
        let mut incoming = vec![0; nodes + 1];
        for edge in edges {
            outgoing[edge.source + 1] += 1;
            incoming[edge.target + 1] += 1;
        }
        for node in 1..=nodes {
            outgoing[node] += outgoing[node - 1];
            incoming[node] += incoming[node - 1];
        }
        let mut incoming_edges = vec![0; edges.len()];
        // Fill backward to keep the original (source, target) edge order
        // inside each target. The end offsets double as insertion cursors.
        for (index, edge) in edges.iter().enumerate().rev() {
            incoming[edge.target + 1] -= 1;
            incoming_edges[incoming[edge.target + 1]] = index;
        }
        incoming.copy_within(1.., 0);
        incoming[nodes] = edges.len();
        Self {
            outgoing,
            incoming,
            incoming_edges,
        }
    }

    fn outward(&self, node: usize) -> Range<usize> {
        self.outgoing[node]..self.outgoing[node + 1]
    }

    fn inward(&self, node: usize) -> &[usize] {
        &self.incoming_edges[self.incoming[node]..self.incoming[node + 1]]
    }
}

struct Summary {
    totals: Totals,
    groups: BTreeMap<String, Totals>,
    leading_groups: Vec<String>,
    depths: Vec<Value>,
    depth_count: usize,
    link_distances: Vec<Value>,
    link_distance_count: Option<usize>,
}

#[derive(Default)]
struct DepthCounts {
    known: BTreeMap<u64, usize>,
    unknown: usize,
}

impl DepthCounts {
    fn record(&mut self, depth: Option<u64>) {
        if let Some(depth) = depth {
            *self.known.entry(depth).or_default() += 1;
        } else {
            self.unknown += 1;
        }
    }

    fn finish(self) -> (Vec<Value>, usize) {
        let unknown_bucket = usize::from(self.unknown > 0);
        let count = self.known.len() + unknown_bucket;
        let mut rows: Vec<_> = self
            .known
            .into_iter()
            .take(MAX_GROUPS - unknown_bucket)
            .map(|(depth, count)| json!({"depth":depth,"count":count}))
            .collect();
        if self.unknown > 0 {
            rows.push(json!({"depth":null,"count":self.unknown}));
        }
        (rows, count)
    }
}

impl Summary {
    fn new(nodes: &[Node]) -> Self {
        let mut totals = Totals::default();
        let mut by_group = BTreeMap::<&str, Totals>::new();
        let mut by_depth = DepthCounts::default();
        let mut by_link_distance = DepthCounts::default();
        let mut observed_distances = false;
        for node in nodes {
            totals.record(node);
            by_group.entry(&node.group).or_default().record(node);
            by_depth.record(node.depth());
            by_link_distance.record(node.link_distance());
            observed_distances |= node.row.get("linkDistance").is_some();
        }
        let mut ranked = by_group.iter().collect::<Vec<_>>();
        let rank = |(left, a): &(&&str, &Totals), (right, b): &(&&str, &Totals)| {
            b.urls.cmp(&a.urls).then_with(|| left.cmp(right))
        };
        if ranked.len() > MAX_GROUPS {
            ranked.select_nth_unstable_by(MAX_GROUPS, rank);
            ranked.truncate(MAX_GROUPS);
        }
        ranked.sort_unstable_by(rank);
        let leading_groups = ranked
            .into_iter()
            .map(|(key, _)| (*key).to_owned())
            .collect();
        let groups = by_group
            .into_iter()
            .map(|(group, totals)| (group.to_owned(), totals))
            .collect();
        let (depths, depth_count) = by_depth.finish();
        let (link_distances, link_distance_count) = by_link_distance.finish();
        Self {
            totals,
            groups,
            leading_groups,
            depths,
            depth_count,
            link_distances,
            link_distance_count: observed_distances.then_some(link_distance_count),
        }
    }

    fn groups(&self, selected: Option<&str>) -> Vec<Value> {
        let leading = selected.and_then(|key| self.groups.get_key_value(key));
        leading
            .map(|(key, _)| key)
            .into_iter()
            .chain(self.leading_groups.iter().filter(|key| Some(key.as_str()) != selected))
            .take(MAX_GROUPS)
            .map(|key| {
                let totals = &self.groups[key];
                json!({"key":key,"label":key,"count":totals.urls,"brokenTargets":totals.broken_targets,
                    "orphanCandidates":totals.orphan_candidates,"unmeasured":totals.unmeasured})
            })
            .collect()
    }
}

pub(crate) struct Architecture {
    scope: Scope,
    coverage: Value,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    adjacency: Adjacency,
    summary: OnceLock<Summary>,
    ordered: Vec<usize>,
    scores_recorded: bool,
    crawl_filters: Option<UrlFilterOptions>,
}

impl Architecture {
    pub(crate) fn read(input: impl Read) -> Result<Option<Self>> {
        Ok(Self::from_archive(serde_json::from_reader(input)?))
    }

    pub(crate) fn from_json(input: &str) -> Result<Option<Self>> {
        Ok(Self::from_archive(serde_json::from_str(input)?))
    }

    pub(crate) fn from_indexed_json(input: &str) -> Result<Option<Self>> {
        Ok(Self::build(serde_json::from_str::<Archive<IgnoredAny>>(
            input,
        )?))
    }

    pub(crate) fn from_value(input: &Value) -> Result<Option<Self>> {
        Ok(Self::from_archive(Archive::deserialize(input)?))
    }

    pub(crate) fn from_spooled(report: &SpooledAudit) -> Result<Option<Self>> {
        let mut archive = Archive::<IgnoredAny>::deserialize(&report.header)?;
        if let Some(scores) = archive
            .extras
            .as_mut()
            .and_then(|extras| extras.link_scores.as_mut())
        {
            // Link scores keep the same float decoding as the archived graph view.
            let mut decimal = Vec::with_capacity(32);
            for score in scores.values_mut() {
                decimal.clear();
                serde_json::to_writer(&mut decimal, score)?;
                *score = serde_json::from_slice(&decimal)?;
            }
        }
        let Some(mut graph) = Self::build(archive) else {
            return Ok(None);
        };
        if let Some(scores) = &report.scores {
            let mut available = false;
            for node in &mut graph.nodes {
                node.link_score = scores.score(node.url())?;
                available |= node.link_score.is_some();
            }
            graph.scores_recorded = true;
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
                while let Some(row) = rows.raw_row()? {
                    let row: RecordedRule = serde_json::from_slice(row)?;
                    if let Some(details) = row.into_broken_details() {
                        graph.record_link_checks(details);
                    }
                }
            }
        }
        Ok(Some(graph))
    }

    pub(crate) fn apply_archived_metadata(
        &mut self,
        input: impl Read,
        include_findings: bool,
    ) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Metadata<Findings> {
            extras: Option<Scores>,
            coverage: Option<Coverage>,
            run: Option<RecordedRun>,
            category_results: Option<Findings>,
        }
        let scores = if include_findings {
            let metadata: Metadata<BrokenFindings> = serde_json::from_reader(input)?;
            if self.crawl_filters.is_none() {
                self.crawl_filters = metadata.run.and_then(|run| run.crawl_filters);
            }
            self.apply_findings(metadata.coverage.as_ref(), metadata.category_results);
            metadata.extras
        } else {
            serde_json::from_reader::<_, Metadata<IgnoredAny>>(input)?.extras
        };
        if !self.scores_recorded {
            self.apply_scores(scores.unwrap_or_default());
        }
        Ok(())
    }

    pub(crate) fn scores_recorded(&self) -> bool {
        self.scores_recorded
    }

    fn apply_scores(&mut self, scores: Scores) {
        self.summary.take();
        let ranking = scores
            .link_score_summary
            .as_ref()
            .and_then(|summary| summary.lowest_indexable.as_ref());
        let weak: HashSet<_> = ranking
            .into_iter()
            .flatten()
            .map(|rank| rank.url.as_str())
            .collect();
        self.scores_recorded = scores.link_scores.is_some();
        let mut available = false;
        for node in &mut self.nodes {
            node.link_score = scores
                .link_scores
                .as_ref()
                .and_then(|scores| scores.get(node.url()))
                .copied()
                .filter(|score| (0.0..=100.0).contains(score));
            node.weak = weak.contains(node.url());
            available |= node.link_score.is_some();
        }
        self.coverage["linkScoresAvailable"] = json!(available);
        self.coverage["weakRankingAvailable"] = json!(ranking.is_some());
    }

    pub(crate) fn apply_indexed_link_row(&mut self, source: &str, details: &str) -> Result<()> {
        let details: BrokenDetails = serde_json::from_str(details)?;
        if details.page_url.as_deref() == Some(source) {
            self.record_link_checks(details);
        }
        Ok(())
    }

    fn from_archive(mut archive: Archive<BrokenFindings>) -> Option<Self> {
        let findings = archive.category_results.take();
        let aggregated = archive
            .coverage
            .as_ref()
            .and_then(|coverage| coverage.detail.as_deref())
            == Some("aggregated");
        let mut graph = Self::build(archive)?;
        if !aggregated {
            graph.apply_findings(None, findings);
        }
        Some(graph)
    }

    fn apply_findings(&mut self, coverage: Option<&Coverage>, findings: Option<BrokenFindings>) {
        if coverage.and_then(|coverage| coverage.detail.as_deref()) == Some("aggregated") {
            return;
        }
        for details in findings.into_iter().flat_map(|findings| findings.0) {
            self.record_link_checks(details);
        }
    }

    fn record_link_checks(&mut self, details: BrokenDetails) {
        self.summary.take();
        let Some(source) = details
            .page_url
            .as_deref()
            .and_then(|source| node_id(&self.nodes, source))
        else {
            return;
        };
        for check in details.broken_links.into_iter().flatten() {
            let Some(status) = check
                .status_code
                .filter(|&code| code <= 599 && is_broken_internal_status(code))
            else {
                continue;
            };
            let Some(href) = check.href.as_deref() else {
                continue;
            };
            let find = |url: &str| {
                let target = node_id(&self.nodes, url)?;
                let outgoing = self.adjacency.outward(source);
                let position = self.edges[outgoing.clone()]
                    .binary_search_by_key(&target, |edge| edge.target)
                    .ok()?;
                Some((target, outgoing.start + position))
            };
            // Link checks retain the anchor href. The inventory can use a
            // tracking-free or otherwise normalized identity for that anchor.
            let Some((target, edge)) = find(href).or_else(|| {
                let filters = self.crawl_filters.as_ref()?;
                validate_url(href).ok()?;
                find(&UrlFilter::normalize_with_options(href, filters))
            }) else {
                continue;
            };
            let edge = &mut self.edges[edge];
            if !self.nodes[target].bad_http && edge.broken_link_status.is_none() {
                self.nodes[target].broken_inlinks += 1;
                self.nodes[source].broken_outlinks += 1;
            }
            edge.broken_link_status = Some(
                edge.broken_link_status
                    .map_or(status, |previous| previous.min(status)),
            );
            let previous = self.nodes[target].broken_link_status;
            self.nodes[target].broken_link_status =
                Some(previous.map_or(status, |previous| previous.min(status)));
        }
    }

    fn build<F>(archive: Archive<F>) -> Option<Self> {
        let extras = archive.extras?;
        let index = extras.crawl_index?;
        let mut nodes: Vec<_> = index.rows?.into_iter().filter_map(Node::new).collect();
        nodes.sort_by(|left, right| left.url().cmp(right.url()));
        nodes.dedup_by(|left, right| left.url() == right.url());
        let links_recorded = index.links.is_some();
        let mut edges = Vec::new();
        if let Some(links) = index.links {
            let mut ids = vec![None; links.urls.len()];
            for (url, id) in links.urls {
                ids[id] = node_id(&nodes, &url);
            }
            edges = links
                .pairs
                .into_iter()
                .filter_map(|((from, to), counts)| {
                    let (source, target) = (ids[from]?, ids[to]?);
                    // Captured anchors are internal to the measured document, even
                    // when its request URL originally redirected from another host.
                    let source_host = nodes[source]
                        .final_host
                        .as_deref()
                        .unwrap_or(&nodes[source].host);
                    if source_host != nodes[target].host {
                        return None;
                    }
                    Some(Edge {
                        source,
                        target,
                        counts,
                        broken_link_status: None,
                    })
                })
                .collect();
            edges.sort_unstable_by_key(|edge| (edge.source, edge.target));
        }
        let adjacency = Adjacency::new(nodes.len(), &edges);
        for edge in &edges {
            if nodes[edge.target].bad_http {
                nodes[edge.target].broken_inlinks += 1;
                nodes[edge.source].broken_outlinks += 1;
            }
        }
        let mut scope = index.scope.unwrap_or_default();
        scope.entry = scope.entry.filter(|url| validate_url(url).is_ok());
        scope.display_entry = scope.entry.as_deref().and_then(|entry| {
            super::detail::evidence_url(validate_url(entry).ok()?).map(|(url, _)| url)
        });
        let entry = scope.entry.as_deref();
        let mut ordered: Vec<_> = (0..nodes.len()).collect();
        // Unmeasured paths without depth belong after the recorded depth lanes.
        ordered.sort_unstable_by_key(|&id| {
            let node = &nodes[id];
            (
                Some(node.url()) != entry,
                node.depth().unwrap_or(u64::MAX),
                id,
            )
        });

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
            links_recorded && (measured.is_some_and(|count| count > 0) || !edges.is_empty());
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
            || nodes
                .iter()
                .any(|node| measurement(&node.row) != "measured");
        let mut coverage = json!({"attempted":attempted,"measured":measured,"notFetched":not_fetched,
                "pageLimit":page_limit,"atPageLimit":at_page_limit,
                "eligible":discovery.eligible,"unmeasured":discovery.unmeasured,"graphAvailable":graph_available,"limited":limited});
        if let Some(depth_limited) = discovery.depth_limited {
            coverage["depthLimited"] = json!(depth_limited);
        }
        let mut output = Self {
            scope,
            coverage,
            nodes,
            edges,
            adjacency,
            summary: OnceLock::new(),
            ordered,
            scores_recorded: false,
            crawl_filters: archive.run.and_then(|run| run.crawl_filters),
        };
        output.apply_scores(Scores {
            link_scores: extras.link_scores,
            link_score_summary: extras.link_score_summary,
        });
        Some(output)
    }

    pub(crate) fn response(&self, query: &Query<'_>) -> Option<Value> {
        let focus = match query.focus {
            Some(url) => Some(node_id(&self.nodes, url)?),
            None => None,
        };
        let summary = self.summary.get_or_init(|| Summary::new(&self.nodes));
        let groups = summary.groups(query.group);

        let mut visible = Vec::with_capacity(query.limit);
        let mut included = HashSet::with_capacity(query.limit);
        let mut include = |id| {
            if visible.len() < query.limit && included.insert(id) {
                visible.push(id);
            }
        };
        if let Some(id) = focus {
            include(id);
            // Balance incoming and outgoing neighbors. Filter matches remain
            // separate from the neighborhood around the selected URL.
            let outgoing = self.adjacency.outward(id);
            let incoming = self.adjacency.inward(id);
            for index in 0..query.limit.min(outgoing.len().max(incoming.len())) {
                if let Some(edge) = self.edges[outgoing.clone()].get(index) {
                    include(edge.target);
                }
                if let Some(&edge) = incoming.get(index) {
                    include(self.edges[edge].source);
                }
            }
        }
        let matches = if query.issue.is_none()
            && query.group.is_none()
            && query.depth.is_none()
            && query.link_distance.is_none()
            && !query.inventory.has_filters()
        {
            if focus.is_none() {
                for &id in self.ordered.iter().skip(query.offset).take(query.limit) {
                    include(id);
                }
            }
            self.nodes.len()
        } else {
            let mut matches = 0;
            for &id in &self.ordered {
                if query.matches(&self.nodes[id]) {
                    if focus.is_none() && matches >= query.offset {
                        include(id);
                    }
                    matches += 1;
                }
            }
            matches
        };

        let mut edges = Vec::new();
        let mut visible_total = 0;
        let mut shown_incoming = 0;
        let mut shown_outgoing = 0;
        // Put focus edges ahead of the other visible pairs so the diagram
        // and inspector both retain relationships around the selected URL.
        for focused_only in [true, false] {
            if focused_only && focus.is_none() {
                continue;
            }
            for &id in &visible {
                for edge in &self.edges[self.adjacency.outward(id)] {
                    let touches_focus = focus == Some(edge.source) || focus == Some(edge.target);
                    if touches_focus != focused_only || !included.contains(&edge.target) {
                        continue;
                    }
                    visible_total += 1;
                    if edges.len() < MAX_EDGES {
                        shown_incoming += usize::from(focus == Some(edge.target));
                        shown_outgoing += usize::from(focus == Some(edge.source));
                        edges.push(json!({"sourceUrl":self.nodes[edge.source].url(),"targetUrl":self.nodes[edge.target].url(),
                            "followed":edge.counts.followed,"nofollow":edge.counts.nofollow,
                            "broken":self.nodes[edge.target].bad_http || edge.broken_link_status.is_some(),
                            "brokenLinkStatus":edge.broken_link_status}));
                    }
                }
            }
        }
        let focused = focus.map(|id| json!({"url":self.nodes[id].url(),"incoming":self.adjacency.inward(id).len(),
            "outgoing":self.adjacency.outward(id).len(),"shownIncoming":shown_incoming,"shownOutgoing":shown_outgoing}));
        let edge_count = edges.len();
        let nodes: Vec<_> = visible
            .into_iter()
            .map(|id| self.nodes[id].view())
            .collect();
        let mut view = json!({
            "scope":self.scope,"coverage":self.coverage,"summary":summary.totals,"matches":matches,"groups":groups,
            "groupCount":summary.groups.len(),"depths":summary.depths,"depthCount":summary.depth_count,"nodes":nodes,"edges":edges,"focused":focused,
            "links":{"visible":edge_count,"total":visible_total,"recordedTotal":self.edges.len(),"truncated":edge_count < visible_total},
        });
        if let Some(count) = summary.link_distance_count {
            view["linkDistances"] = json!(summary.link_distances);
            view["linkDistanceCount"] = json!(count);
        }
        Some(view)
    }
}

fn node_id(nodes: &[Node], url: &str) -> Option<usize> {
    nodes.binary_search_by(|node| node.url().cmp(url)).ok()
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
        graph.response(
            &Query::parse(|key| {
                fields
                    .iter()
                    .find(|field| field.0 == key)
                    .map(|field| field.1)
            })
            .unwrap(),
        )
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
        let graph = Architecture::from_json(&result.to_string())
            .unwrap()
            .unwrap();
        let view = response(&graph, &[("statusClass", "none")]).unwrap();
        assert_eq!(view["coverage"]["graphAvailable"], false);
        assert_eq!(view["coverage"]["linkScoresAvailable"], false);
        assert_eq!(view["coverage"]["weakRankingAvailable"], false);
        assert_eq!(view["coverage"]["limited"], true);
        assert!(view["nodes"][0]["linkScore"].is_null());
        assert!(view["nodes"][0]["depth"].is_null());
        assert!(Architecture::from_json(r#"{"extras":{"crawlIndex":null}}"#)
            .unwrap()
            .is_none());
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
    fn compressed_adjacency_preserves_source_and_target_edge_order() {
        let edges =
            [(0, 0), (0, 2), (0, 4), (2, 0), (2, 2), (4, 2), (4, 4)].map(|(source, target)| Edge {
                source,
                target,
                counts: Default::default(),
                broken_link_status: None,
            });
        let adjacency = Adjacency::new(6, &edges);
        for id in 0..6 {
            let matching = |incoming| {
                edges
                    .iter()
                    .enumerate()
                    .filter_map(|(index, edge)| {
                        (if incoming { edge.target } else { edge.source } == id).then_some(index)
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(adjacency.outward(id).collect::<Vec<_>>(), matching(false));
            assert_eq!(adjacency.inward(id), matching(true));
        }
    }
}
