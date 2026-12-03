//! Weighted audit scoring over independent, applicable constructs.
use super::scoring_policy::{policy, Observation, Policy};
use super::{google_directives, robots_allowed, AuditOptions, RuleDefinition};
use crate::context::Context;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const PASS: u64 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Blocker {
    Noindex,
    Robots,
    Http,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Observed,
    Blocked(Blocker),
    Unmeasured,
    Unknown,
    Excluded,
}

#[derive(Default)]
struct Vote {
    value: Option<u64>,
    unresolved: bool,
}

struct Construct {
    policy: Policy,
    votes: Vec<(&'static str, Vote)>,
}

type Constructs = HashMap<&'static str, Construct>;

fn vote(groups: &mut Constructs, policy: Policy, rule: &'static str, observation: Observation) {
    let group = groups.entry(policy.component).or_insert_with(|| Construct {
        policy,
        votes: Vec::new(),
    });
    let outcome = match group.votes.iter_mut().find(|(id, _)| *id == rule) {
        Some((_, outcome)) => outcome,
        None => {
            group.votes.push((rule, Vote::default()));
            &mut group.votes.last_mut().expect("inserted vote").1
        }
    };
    match observation {
        Observation::Neutral => {
            outcome.value.get_or_insert(PASS);
        }
        Observation::Measured(value) => {
            outcome.value = Some(outcome.value.map_or(value, |previous| previous.min(value)));
        }
        Observation::Unmeasured | Observation::UnknownApplicability => outcome.unresolved = true,
        Observation::NotApplicable => {}
    }
}

#[derive(Default, Clone, Copy)]
struct Weighted {
    known: u64,
    possible: u64,
    measured_weight: u64,
    assessed_weight: u64,
    unresolved: u64,
}

impl Weighted {
    fn record(&mut self, weight: u64, observation: Option<u64>, unresolved: bool) {
        self.assessed_weight += weight;
        let upper = observation.unwrap_or(PASS);
        self.possible += weight * upper;
        if unresolved && upper != 0 {
            self.unresolved += 1;
        } else {
            self.measured_weight += weight;
            self.known += weight * upper;
        }
    }

    fn score(self) -> Option<f64> {
        points(self.known, self.measured_weight)
    }

    fn bounds(self) -> (f64, f64) {
        (
            points(self.known, self.assessed_weight).unwrap_or(0.),
            points(self.possible, self.assessed_weight).unwrap_or(100.),
        )
    }
}

fn points(units: u64, weight: u64) -> Option<f64> {
    (weight != 0).then(|| (100. / PASS as f64) * units as f64 / weight as f64)
}

fn established(status: &Value) -> Option<u64> {
    match status.as_str()? {
        "pass" => Some(PASS),
        "warn" => Some(1),
        "fail" => Some(0),
        _ => None,
    }
}

#[derive(Default, Clone)]
struct Counts {
    passed: u64,
    warned: u64,
    failed: u64,
    unmeasured: u64,
    advisory: u64,
    diagnostic: u64,
}

impl Counts {
    fn record(&mut self, row: &Value) {
        if row["status"] == "not-measured" {
            self.unmeasured += 1;
        } else if row["advisory"] == true {
            self.advisory += 1;
        } else if row["weight"].as_u64().unwrap_or(0) == 0 {
            self.diagnostic += 1;
        } else {
            match established(&row["status"]) {
                Some(PASS) => self.passed += 1,
                Some(1) => self.warned += 1,
                Some(0) => self.failed += 1,
                _ => self.unmeasured += 1,
            }
        }
    }

    fn report(&self, id: &str, weighted: Weighted, rows: Option<Vec<Value>>) -> Value {
        let mut result = json!({
            "categoryId":id, "score": weighted.score().map(|value| value.round() as u64),
            "passCount":self.passed,"warnCount":self.warned,"failCount":self.failed,
            "notMeasuredCount":self.unmeasured,
        });
        if self.advisory != 0 {
            result["advisoryCount"] = json!(self.advisory);
        }
        if self.diagnostic != 0 {
            result["diagnosticCount"] = json!(self.diagnostic);
        }
        if weighted.assessed_weight != 0 {
            result["scoreCoverage"] = json!({
                "measuredWeight":weighted.measured_weight,
                "applicableWeight":weighted.assessed_weight,
            });
        }
        if let Some(rows) = rows {
            result["results"] = Value::Array(rows);
        }
        result
    }
}

#[derive(Default)]
struct Category {
    counts: Counts,
    weighted: Weighted,
    marginal_units: HashMap<&'static str, u64>,
}

#[derive(Default)]
struct AccessCounts {
    observed: u64,
    blocked: [u64; 3],
    unmeasured: u64,
    unknown: u64,
    excluded: u64,
}

impl AccessCounts {
    fn record(&mut self, access: Access) {
        match access {
            Access::Observed => self.observed += 1,
            Access::Blocked(blocker) => self.blocked[blocker as usize] += 1,
            Access::Unmeasured => self.unmeasured += 1,
            Access::Unknown => self.unknown += 1,
            Access::Excluded => self.excluded += 1,
        }
    }
}

pub(super) struct AuditScore {
    categories: BTreeMap<&'static str, Category>,
    page: Constructs,
    site: Constructs,
    access: AccessCounts,
    foundation: bool,
    scoring_selected: bool,
    rendered_title_selected: bool,
    measured_a_construct: bool,
}

impl AuditScore {
    pub(super) fn new(rules: &[&RuleDefinition], options: &AuditOptions) -> Self {
        let selected = |id| rules.iter().any(|rule| rule.id == id);
        let foundation = [
            "technical-server-error",
            "technical-4xx-non-404",
            "technical-empty-html",
            "core-robots-meta",
        ]
        .into_iter()
        .any(selected);
        Self {
            categories: BTreeMap::new(),
            page: Constructs::new(),
            site: Constructs::new(),
            access: AccessCounts::default(),
            foundation,
            scoring_selected: foundation || rules.iter().any(|rule| rule.contributes_to_score()),
            rendered_title_selected: options.measure_cwv && selected("js-rendered-title"),
            measured_a_construct: false,
        }
    }

    pub(super) fn page(
        &mut self,
        context: &Context,
        options: &AuditOptions,
        rendered_block: bool,
    ) -> bool {
        let access = eligibility(context, options, self.foundation, rendered_block);
        self.access.record(access);
        matches!(access, Access::Observed | Access::Unmeasured)
            && context.status == 200
            && !context.html.trim().is_empty()
    }

    pub(super) fn record(&mut self, rule: &RuleDefinition, row: &mut Value, page_applicable: bool) {
        let mut weight = 0;
        let mut score = None;
        let role = if let Some(policy) = policy(rule.id).filter(|_| row["advisory"] != true) {
            let observation = if page_applicable || policy.site_wide {
                policy.observation(row, self.rendered_title_selected)
            } else {
                Observation::NotApplicable
            };
            if !matches!(observation, Observation::NotApplicable) {
                let groups = if policy.site_wide {
                    &mut self.site
                } else {
                    &mut self.page
                };
                vote(groups, policy, rule.id, observation);
            }
            match observation {
                Observation::Measured(_) => {
                    self.measured_a_construct = true;
                    // A conditional declaration can be absent while the enclosing
                    // construct is established. That observation has no row score.
                    if let Some(raw) = established(&row["status"]) {
                        weight = policy.weight;
                        score = Some(50 * raw);
                        "measured"
                    } else {
                        "not-applicable"
                    }
                }
                Observation::Unmeasured => "unmeasured",
                Observation::UnknownApplicability => "unknown-applicability",
                Observation::NotApplicable | Observation::Neutral => "not-applicable",
            }
        } else if row["advisory"] == true {
            "advisory"
        } else {
            "diagnostic"
        };
        if row["status"] == "pass" && matches!(role, "unmeasured" | "unknown-applicability") {
            row["status"] = json!("not-measured");
            row["reason"] = json!(if role == "unknown-applicability" {
                "unknown-applicability"
            } else {
                "could-not-verify"
            });
            row["message"] = json!("The captured evidence does not establish a conclusive result");
        }
        row["weight"] = json!(weight);
        row["score"] = json!(score);
        row["scoringRole"] = json!(role);
        self.categories
            .entry(rule.category)
            .or_default()
            .counts
            .record(row);
    }

    pub(super) fn end_page(&mut self) {
        for (_, group) in self.page.drain() {
            Self::merge(&mut self.categories, group);
        }
    }

    fn merge(categories: &mut BTreeMap<&'static str, Category>, group: Construct) {
        let category = categories.entry(group.policy.category).or_default();
        let lower = group.votes.iter().filter_map(|(_, vote)| vote.value).min();
        let unresolved = group.votes.iter().any(|(_, vote)| vote.unresolved);
        category
            .weighted
            .record(group.policy.weight, lower, unresolved);
        if unresolved {
            return;
        }
        if let Some(before) = lower.filter(|&value| value < PASS) {
            for (id, vote) in group
                .votes
                .iter()
                .filter(|(_, vote)| vote.value == Some(before))
            {
                let repaired = group
                    .votes
                    .iter()
                    .filter(|(other, _)| other != id)
                    .filter_map(|(_, vote)| vote.value)
                    .min()
                    .unwrap_or(PASS);
                let gain = group.policy.weight * (repaired - vote.value.unwrap_or(repaired));
                if gain != 0 {
                    *category.marginal_units.entry(id).or_default() += gain;
                }
            }
        }
    }

    pub(super) fn category_report(&self, id: &str, rows: Option<Vec<Value>>) -> Value {
        match self.categories.get(id) {
            Some(category) => category.counts.report(id, category.weighted, rows),
            None => Counts::default().report(id, Weighted::default(), rows),
        }
    }

    pub(super) fn finish(
        &mut self,
        options: &AuditOptions,
        captured: &HashSet<&str>,
        records: &[Value],
        uncaptured: usize,
        robots: Option<(&url::Url, &str)>,
    ) {
        let mut accounted = 0;
        for record in records {
            if record["url"]
                .as_str()
                .is_none_or(|url| captured.contains(url))
            {
                continue;
            }
            accounted += 1;
            let status = record["statusCode"].as_u64().unwrap_or(0);
            let intended = !options.staging
                && record["discoverySources"]
                    .as_array()
                    .is_some_and(|sources| sources.iter().any(|source| source == "sitemap"));
            let access = match status {
                400..=599
                    if self.foundation
                        && intended
                        && status != 429
                        && record["rateLimited"] != true =>
                {
                    Access::Blocked(Blocker::Http)
                }
                _ if self.foundation
                    && intended
                    && record["blocked"] == true
                    && robots.is_some_and(|(source, text)| {
                        record["url"]
                            .as_str()
                            .and_then(|url| url::Url::parse(url).ok())
                            .is_some_and(|url| {
                                url.origin() == source.origin()
                                    && !robots_allowed(text, &url, "googlebot")
                            })
                    }) =>
                {
                    Access::Blocked(Blocker::Robots)
                }
                _ if record["blocked"] == true => Access::Unknown,
                _ => Access::Unmeasured,
            };
            self.access.record(access);
        }
        self.access.unmeasured += uncaptured.saturating_sub(accounted) as u64;
        for (_, group) in self.site.drain() {
            Self::merge(&mut self.categories, group);
        }
    }

    pub(super) fn publish(self, report: &mut Value) {
        let mut weights = BTreeMap::new();
        let mut measured_categories = 0_u64;
        let mut quality = 0.;
        let mut lower = 0.;
        let mut upper = 0.;
        let mut unresolved = 0_u64;
        for (id, category) in &self.categories {
            let weighted = category.weighted;
            if weighted.assessed_weight == 0 {
                continue;
            }
            weights.insert(*id, 1);
            unresolved += weighted.unresolved;
            if let Some(score) = weighted.score() {
                measured_categories += 1;
                quality += score;
            }
            let (lo, hi) = weighted.bounds();
            lower += lo;
            upper += hi;
        }
        let blocked = self.access.blocked.iter().sum::<u64>();
        let access_gaps = self.access.unmeasured + self.access.unknown;
        let measured_access = self.access.observed + blocked;
        let scoped_access = measured_access + access_gaps;
        let access = if self.foundation && measured_access != 0 {
            self.access.observed as f64 / measured_access as f64
        } else {
            1.
        };
        let (access_lower, access_upper) = if self.foundation && scoped_access != 0 {
            (
                self.access.observed as f64 / scoped_access as f64,
                (self.access.observed + access_gaps) as f64 / scoped_access as f64,
            )
        } else {
            (1., 1.)
        };
        let eligible_without_other_constructs =
            self.foundation && weights.is_empty() && measured_access != 0;
        let established = self.measured_a_construct || (self.foundation && measured_access != 0);
        let measured_score = if !established {
            None
        } else if measured_categories != 0 {
            Some(quality / measured_categories as f64 * access)
        } else if eligible_without_other_constructs || (blocked != 0 && access == 0.) {
            Some(100. * access)
        } else {
            None
        };
        let (lower, upper) = if weights.is_empty() {
            (
                if eligible_without_other_constructs {
                    100.
                } else {
                    0.
                },
                100.,
            )
        } else {
            (lower / weights.len() as f64, upper / weights.len() as f64)
        };
        let (lower, upper) = (lower * access_lower, upper * access_upper);
        // A measured subset can be unrepresentative even of the possible
        // interval for its full scope. In that case present the bounds alone.
        let score = measured_score.filter(|score| *score >= lower - 1e-9 && *score <= upper + 1e-9);
        let state = match score {
            None => "unavailable",
            Some(_) if unresolved != 0 || access_gaps != 0 => "incomplete",
            Some(_) => "measured",
        };
        let mut impacts = BTreeMap::new();
        if state == "measured" && measured_categories != 0 {
            for category in self.categories.values() {
                for (id, units) in &category.marginal_units {
                    if let Some(gain) = points(*units, category.weighted.measured_weight) {
                        impacts.insert(*id, gain * access / measured_categories as f64);
                    }
                }
            }
        }
        let bounds_available = !weights.is_empty() || (self.foundation && scoped_access != 0);
        if !established {
            for category in report["categoryResults"]
                .as_array_mut()
                .into_iter()
                .flatten()
            {
                category["score"] = Value::Null;
            }
        }
        report["overallScore"] = json!(score.map(|value| value.round() as u64));
        report["run"]["scoringRulesSelected"] = json!(self.scoring_selected);
        report["scoringCategoryWeights"] = json!(weights);
        report["scoringImpact"] = json!(impacts);
        report["scoreReliability"] = json!({
            "state":state,
            "measuredPages":self.access.observed,"blockedPages":blocked,
            "blockedBy":{"noindex":self.access.blocked[0],"robots":self.access.blocked[1],"httpStatus":self.access.blocked[2]},
            "unmeasuredPages":self.access.unmeasured,"unknownApplicabilityPages":self.access.unknown,
            "notApplicablePages":self.access.excluded,"unresolvedConstructs":unresolved,
            "lowerBound":bounds_available.then_some(lower),
            "upperBound":bounds_available.then_some(upper),
        });
    }
}

fn eligibility(
    context: &Context,
    options: &AuditOptions,
    foundation: bool,
    rendered_block: bool,
) -> Access {
    let intent = || !options.staging && crate::rules::group1::sitemap_contains_page(context);
    if context.status != 200 {
        return match context.status {
            429 | 0 => Access::Unmeasured,
            400..=599 if foundation && intent() => Access::Blocked(Blocker::Http),
            401 | 403 | 404 | 410 => Access::Unknown,
            _ => Access::Unmeasured,
        };
    }
    if context.header("content-type").is_some_and(|header| {
        let mime = header.split(';').next().unwrap_or("").trim();
        !mime.is_empty()
            && !mime.eq_ignore_ascii_case("text/html")
            && !mime.eq_ignore_ascii_case("application/xhtml+xml")
    }) {
        return Access::Excluded;
    }
    if rendered_block
        || google_directives(context)
            .iter()
            .any(|d| d == "noindex" || d == "none")
    {
        return if foundation && intent() {
            Access::Blocked(Blocker::Noindex)
        } else {
            Access::Excluded
        };
    }
    if context.html.trim().is_empty() {
        return Access::Unmeasured;
    }
    if foundation {
        let robots = match (context.robots_response_status, &context.robots_txt) {
            (Some(status), _) if (400..500).contains(&status) && status != 429 => Some(true),
            (None | Some(200), Some(text)) => Some(robots_allowed(text, &context.url, "googlebot")),
            _ => None,
        };
        match robots {
            Some(false) if options.staging => return Access::Excluded,
            Some(false) if intent() => return Access::Blocked(Blocker::Robots),
            Some(false) => return Access::Unknown,
            None => return Access::Unmeasured,
            Some(true) => {}
        }
    }
    Access::Observed
}

#[cfg(test)]
pub(super) fn fixture_category(id: &str, rows: Vec<Value>) -> Value {
    let mut counts = Counts::default();
    let mut weighted = Weighted::default();
    for row in &rows {
        counts.record(row);
        if row["advisory"] != true {
            if let Some(value) = established(&row["status"]) {
                weighted.record(row["weight"].as_u64().unwrap_or(1), Some(value), false);
            }
        }
    }
    counts.report(id, weighted, Some(rows))
}
