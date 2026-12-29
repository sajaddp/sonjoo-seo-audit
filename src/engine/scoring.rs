//! Model 11 scores applicable, measured audit-health evidence by category.
use super::scoring_policy::{Observation, Policy};
use super::{AuditOptions, RuleDefinition, google_directives, robots_allowed};
use crate::context::Context;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

const PASS: u64 = 10_000;
const ENTRY_CEILING: u64 = 49;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Blocker {
    Noindex,
    Robots,
    Http,
    EmptyHtml,
}

impl Blocker {
    fn name(self) -> &'static str {
        match self {
            Self::Noindex => "noindex",
            Self::Robots => "robots",
            Self::Http => "httpStatus",
            Self::EmptyHtml => "emptyHtml",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Access {
    Excluded,
    Unmeasured,
    Unknown,
    // A linked 404/410 has no document to assess. Public intent is still unknown.
    NotFound,
    Observed,
    Blocked(Blocker),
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
        Observation::Measured(value) => {
            outcome.value = Some(outcome.value.map_or(value, |previous| previous.min(value)));
        }
        Observation::Unmeasured | Observation::UnknownApplicability => outcome.unresolved = true,
        Observation::NotApplicable | Observation::Diagnostic => {}
    }
}

#[derive(Default, Clone, Copy)]
struct Weighted {
    units: u64,
    lower: u64,
    upper: u64,
    measured_weight: u64,
    assessed_weight: u64,
    unresolved: u64,
}

impl Weighted {
    fn record(&mut self, weight: u64, observation: Option<u64>, unresolved: bool) {
        self.assessed_weight += weight;
        let upper = observation.unwrap_or(PASS);
        self.upper += weight * upper;
        if unresolved {
            self.unresolved += 1;
        } else {
            self.lower += weight * upper;
        }
        if let Some(value) = observation {
            self.measured_weight += weight;
            self.units += weight * value;
        }
    }

    fn score(self) -> Option<f64> {
        points(self.units, self.measured_weight)
    }

    fn bounds(self) -> (f64, f64) {
        (
            points(self.lower, self.assessed_weight).unwrap_or(0.),
            points(self.upper, self.assessed_weight).unwrap_or(100.),
        )
    }
}

fn points(units: u64, weight: u64) -> Option<f64> {
    if weight == 0 {
        return None;
    }
    Some(units as f64 / (100. * weight as f64))
}

fn display_score(score: f64) -> u64 {
    // Reserve a displayed 100 for an exact 100; rounding must not erase a defect.
    if score < 100. {
        (score.round() as u64).min(99)
    } else {
        100
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Measured,
    Diagnostic,
    Advisory,
    Unmeasured,
    NotApplicable,
    UnknownApplicability,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Diagnostic => "diagnostic",
            Self::Advisory => "advisory",
            Self::Unmeasured => "unmeasured",
            Self::NotApplicable => "not-applicable",
            Self::UnknownApplicability => "unknown-applicability",
        }
    }
}

#[derive(Default, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    pass: u64,
    warn: u64,
    fail: u64,
    not_measured: u64,
}

impl Counts {
    fn record(&mut self, row: &Value) {
        match row["status"].as_str() {
            Some("pass") => self.pass += 1,
            Some("warn") => self.warn += 1,
            Some("fail") => self.fail += 1,
            _ => self.not_measured += 1,
        }
    }

    fn outcomes(self) -> u64 {
        self.pass + self.warn + self.fail
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Outcomes {
    measured: Counts,
    diagnostic: Counts,
    advisory: Counts,
    unmeasured: Counts,
    not_applicable: Counts,
    unknown_applicability: Counts,
}

impl Outcomes {
    fn record(&mut self, role: Role, row: &Value) {
        let counts = match role {
            Role::Measured => &mut self.measured,
            Role::Diagnostic => &mut self.diagnostic,
            Role::Advisory => &mut self.advisory,
            Role::Unmeasured => &mut self.unmeasured,
            Role::NotApplicable => &mut self.not_applicable,
            Role::UnknownApplicability => &mut self.unknown_applicability,
        };
        counts.record(row);
    }

    fn report(&self, id: &str, weighted: CategoryScore, rows: Option<Vec<Value>>) -> Value {
        let exact = weighted.score();
        let mut result = json!({
            "categoryId": id, "score": exact.map(display_score), "scoreExact": exact,
            "scoreState": match exact {
                None => "unavailable",
                Some(_) if weighted.unresolved > 0 => "incomplete",
                Some(_) => "measured",
            },
            "passCount":self.measured.pass, "warnCount":self.measured.warn, "failCount":self.measured.fail,
            "notMeasuredCount":self.measured.not_measured + self.advisory.not_measured
                + self.diagnostic.not_measured + self.not_applicable.not_measured
                + self.unknown_applicability.not_measured + self.unmeasured.not_measured,
            "outcomes": self,
        });
        if self.advisory.outcomes() != 0 {
            result["advisoryCount"] = json!(self.advisory.outcomes());
        }
        if self.diagnostic.outcomes() != 0 {
            result["diagnosticCount"] = json!(self.diagnostic.outcomes());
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
struct Criterion {
    weight: u64,
    population: Weighted,
    marginal_units: HashMap<&'static str, u64>,
}

#[derive(Default, Clone, Copy)]
struct CategoryScore {
    mean_sum: f64,
    lower_sum: f64,
    upper_sum: f64,
    measured_weight: u64,
    assessed_weight: u64,
    unresolved: u64,
    measured_observations: u64,
    applicable_observations: u64,
}

impl CategoryScore {
    fn score(self) -> Option<f64> {
        if self.measured_weight == 0 {
            return None;
        }
        Some(self.mean_sum / self.measured_weight as f64)
    }

    fn bounds(self) -> (f64, f64) {
        (
            self.lower_sum / self.assessed_weight as f64,
            self.upper_sum / self.assessed_weight as f64,
        )
    }
}

#[derive(Default)]
struct Category {
    outcomes: Outcomes,
    criteria: BTreeMap<&'static str, Criterion>,
}

impl Category {
    fn score(&self) -> CategoryScore {
        let mut result = CategoryScore::default();
        for criterion in self.criteria.values() {
            let population = criterion.population;
            let weight = criterion.weight;
            result.assessed_weight += weight;
            result.unresolved += population.unresolved;
            result.measured_observations += population.measured_weight;
            result.applicable_observations += population.assessed_weight;
            if let Some(score) = population.score() {
                result.measured_weight += weight;
                result.mean_sum += weight as f64 * score;
            }
            let (low, high) = population.bounds();
            result.lower_sum += weight as f64 * low;
            result.upper_sum += weight as f64 * high;
        }
        result
    }
}

fn nominal_criterion_weight(id: &str) -> u64 {
    static WEIGHTS: LazyLock<BTreeMap<&'static str, u64>> = LazyLock::new(|| {
        let mut distinct = HashSet::new();
        let mut weights = BTreeMap::new();
        for rule in super::rule_definitions() {
            if let Some(policy) = rule.scoring
                && distinct.insert((policy.category, policy.component))
            {
                *weights.entry(policy.category).or_default() += policy.weight;
            }
        }
        weights
    });
    WEIGHTS.get(id).copied().unwrap_or_default()
}

#[derive(Default)]
struct AccessCounts {
    observed: u64,
    blocked: [u64; 4],
    unmeasured: u64,
    unknown: u64,
    excluded: u64,
    entry_blocker: Option<Blocker>,
    entry_unresolved: bool,
    rendered_access_unmeasured: u64,
}

impl AccessCounts {
    fn record(&mut self, access: Access, entry: bool) {
        self.entry_unresolved |= entry && matches!(access, Access::Unknown | Access::Unmeasured);
        match access {
            Access::Observed => self.observed += 1,
            Access::Blocked(blocker) => {
                self.blocked[blocker as usize] += 1;
                if entry {
                    self.entry_blocker = Some(blocker);
                }
            }
            Access::Unmeasured => self.unmeasured += 1,
            Access::Unknown | Access::NotFound => self.unknown += 1,
            Access::Excluded => self.excluded += 1,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct PageScope {
    document: bool,
    search_representation: bool,
    access: Access,
    source_noindex: bool,
    rendered: bool,
    render_blocked: bool,
    mobile_rendered: bool,
}

pub(super) struct AuditScore {
    categories: BTreeMap<&'static str, Category>,
    page: Constructs,
    origin: String,
    site: Constructs,
    sites: Option<rusqlite::Connection>,
    access: AccessCounts,
    entry_url: String,
    scoring_selected: bool,
    restricted_selection: bool,
    restricted_categories: HashSet<&'static str>,
    crawl_scope_limited: bool,
    collection_incomplete: bool,
    missing_documents: bool,
    browser_requested: bool,
    mobile_requested: bool,
    crawl_requested: bool,
    multi_page_requested: bool,
    rendered_title_selected: bool,
    rendered_description_selected: bool,
    rendered_heading_selected: bool,
}

const ACCESS_RULES: [&str; 4] = [
    "technical-server-error",
    "technical-4xx-non-404",
    "technical-empty-html",
    "core-robots-meta",
];

impl AuditScore {
    pub(super) fn new(
        rules: &[&RuleDefinition],
        options: &AuditOptions,
        entry_url: String,
    ) -> Self {
        let selected = rules.iter().map(|rule| rule.id).collect::<HashSet<_>>();
        let foundation = ACCESS_RULES.into_iter().any(|rule| selected.contains(rule));
        let scoring_selected = foundation || rules.iter().any(|rule| rule.contributes_to_score());
        let mut omitted = super::rule_definitions().iter().filter(|rule| {
            (!rule.requires_render || options.measure_cwv) && !selected.contains(rule.id)
        });
        let restricted_categories = omitted
            .clone()
            .filter(|rule| rule.contributes_to_score())
            .filter_map(|rule| rule.scoring.map(|policy| policy.category))
            .collect::<HashSet<_>>();
        let restricted_selection = !restricted_categories.is_empty()
            || omitted.any(|rule| ACCESS_RULES.contains(&rule.id));
        Self {
            categories: BTreeMap::new(),
            page: Constructs::new(),
            origin: String::new(),
            site: Constructs::new(),
            sites: None,
            access: AccessCounts::default(),
            entry_url,
            scoring_selected,
            restricted_selection,
            restricted_categories,
            crawl_scope_limited: false,
            collection_incomplete: false,
            missing_documents: false,
            browser_requested: options.measure_cwv,
            mobile_requested: options.measure_cwv && options.mobile,
            crawl_requested: options.crawl,
            multi_page_requested: options.crawl && options.max_pages != 1,
            rendered_title_selected: options.measure_cwv && selected.contains("js-rendered-title"),
            rendered_description_selected: options.measure_cwv
                && selected.contains("js-rendered-description"),
            rendered_heading_selected: options.measure_cwv && selected.contains("js-rendered-h1"),
        }
    }

    pub(super) fn page(
        &mut self,
        context: &Context,
        options: &AuditOptions,
        trusted_render: bool,
        rendered_block: bool,
    ) -> PageScope {
        let render_blocked = context
            .render_diagnostics
            .as_ref()
            .and_then(|d| d["blockedRequestCount"].as_u64())
            .is_some_and(|count| count > 0);
        let rendered_access_known = trusted_render && !render_blocked;
        let entry = options.seed_urls.is_empty() && context.url.as_str() == self.entry_url;
        let access = eligibility(
            context,
            options,
            entry,
            trusted_render,
            rendered_access_known && rendered_block,
        );
        self.access.record(access, entry && !options.staging);
        if self.browser_requested
            && !rendered_access_known
            && access == Access::Observed
            && !options.staging
        {
            self.access.rendered_access_unmeasured += 1;
            self.access.entry_unresolved |= entry;
        }
        self.origin = context.document_url().origin().ascii_serialization();
        let document = (200..300).contains(&context.status)
            && !context.html.trim().is_empty()
            && is_html_representation(context);
        self.missing_documents |=
            !document && matches!(access, Access::Unknown | Access::Unmeasured);
        PageScope {
            document,
            // A confirmed blocker is scored via access. Keeping independent
            // representation checks here prevents that blocker diluting defects.
            search_representation: document && access != Access::Excluded,
            access,
            source_noindex: access == Access::Blocked(Blocker::Noindex)
                && (!rendered_block
                    || google_directives(context)
                        .iter()
                        .any(|d| d == "noindex" || d == "none")),
            rendered: trusted_render,
            render_blocked,
            mobile_rendered: self.mobile_requested
                && context.trusted_mobile_layout().is_some()
                && !context
                    .render_diagnostics
                    .as_ref()
                    .and_then(|d| d["mobileBlockedRequestCount"].as_u64())
                    .is_some_and(|count| count > 0),
        }
    }

    pub(super) fn record(&mut self, rule: &RuleDefinition, row: &mut Value, page: PageScope) {
        let mut weight = 0;
        let mut score = None;
        let role = if let Some(policy) = rule.scoring {
            let delivery_blocked = page.access == Access::Blocked(Blocker::Http);
            let observation = if delivery_blocked && rule.id == "redirect-broken" {
                // The same terminal response already contributes to the public
                // delivery blocker prevalence. Keep its exact redirect evidence.
                Observation::Diagnostic
            } else if !page.document && !(policy.site_wide || policy.redirect()) {
                Observation::NotApplicable
            } else if (rule.requires_render && self.browser_requested && !page.rendered)
                || (self.mobile_requested
                    && (rule.id.starts_with("mobile-parity-")
                        || rule.id == "mobile-horizontal-scroll")
                    && !page.mobile_rendered)
                || (page.render_blocked
                    && (rule.requires_render
                        || row["details"]["renderedEvidence"].is_string()
                        || row["details"]["observedCaptionAvailability"].is_string())
                    // These policies verify independently observed network failures.
                    && !matches!(
                        rule.id,
                        "js-console-errors"
                            | "js-failed-requests"
                            | "redirect-resource-broken"
                            | "redirect-resource-loop"
                            | "redirect-resource-chain"
                    )
                    && !(matches!(rule.id, "perf-asset-cache-policy" | "perf-asset-compression")
                        && matches!(row["status"].as_str(), Some("warn" | "fail"))))
            {
                if row["reason"].is_null() {
                    row["reason"] = json!(if page.render_blocked {
                        "resources-blocked"
                    } else {
                        "render-unverified"
                    });
                }
                Observation::Unmeasured
            } else {
                policy.observation(
                    row,
                    super::scoring_policy::Scope {
                        search_representation: page.search_representation,
                        browser_requested: self.browser_requested,
                        mobile_requested: self.mobile_requested,
                        crawl_requested: self.multi_page_requested,
                        rendered_title_selected: page.rendered
                            && !page.render_blocked
                            && self.rendered_title_selected,
                        rendered_description_selected: page.rendered
                            && !page.render_blocked
                            && self.rendered_description_selected,
                        rendered_heading_selected: page.rendered
                            && !page.render_blocked
                            && self.rendered_heading_selected,
                    },
                )
            };
            if !matches!(
                observation,
                Observation::NotApplicable | Observation::Diagnostic
            ) {
                let groups = if policy.site_wide {
                    &mut self.site
                } else {
                    &mut self.page
                };
                vote(groups, policy, rule.id, observation);
            }
            match observation {
                Observation::Measured(value) => {
                    debug_assert!(value <= PASS, "scored observation outside [0, 100]");
                    weight = policy.weight;
                    let exact = points(value, 1).expect("one observation");
                    score = Some(display_score(exact));
                    if value % 100 != 0 {
                        row["details"]["scoreExact"] = json!(exact);
                    }
                    if row["advisory"] == true {
                        row["details"]["originalAdvisory"] = json!(true);
                        row.as_object_mut().expect("rule result").remove("advisory");
                    }
                    Role::Measured
                }
                Observation::Unmeasured => Role::Unmeasured,
                Observation::UnknownApplicability => Role::UnknownApplicability,
                Observation::NotApplicable => Role::NotApplicable,
                Observation::Diagnostic => Role::Diagnostic,
            }
        } else if row["advisory"] == true {
            Role::Advisory
        } else if row["status"] == "not-measured" {
            match row["reason"].as_str() {
                Some("not-applicable" | "needs-crawl" | "needs-render") => Role::NotApplicable,
                Some("unknown-applicability") => Role::UnknownApplicability,
                // These lab lanes are diagnostic even when a sample is invalid,
                // missing or synthetic. Raw status still records its availability.
                Some("could-not-verify" | "synthetic-only") if rule.id.starts_with("cwv-") => {
                    Role::Diagnostic
                }
                _ => Role::Unmeasured,
            }
        } else {
            Role::Diagnostic
        };
        // Reuse the same public-page decision for repair ordering. Only attach
        // it to findings that actually describe this page's access barrier.
        if matches!(row["status"].as_str(), Some("warn" | "fail"))
            && let Access::Blocked(blocker) = page.access
            && match blocker {
                Blocker::Noindex => {
                    (rule.id == "core-robots-meta" && page.source_noindex)
                        || (rule.id == "js-noindex-mismatch"
                            && row["details"]["renderedHasNoindex"] == true)
                }
                Blocker::Robots => rule.id == "crawl-indexability-conflict",
                Blocker::EmptyHtml => rule.id == "technical-empty-html",
                Blocker::Http => matches!(
                    rule.id,
                    "technical-server-error" | "technical-4xx-non-404" | "redirect-broken"
                ),
            }
        {
            row["accessBlocker"] = json!(blocker.name());
        }
        row["weight"] = json!(weight);
        row["score"] = json!(score);
        row["scoringRole"] = json!(role.name());
        self.categories
            .entry(rule.category)
            .or_default()
            .outcomes
            .record(role, row);
    }

    pub(super) fn record_redirect(&mut self, rule: &RuleDefinition, row: &mut Value) {
        self.record(
            rule,
            row,
            PageScope {
                document: false,
                search_representation: false,
                access: Access::Unmeasured,
                source_noindex: false,
                rendered: false,
                render_blocked: false,
                mobile_rendered: false,
            },
        );
    }

    pub(super) fn end_page(&mut self) -> anyhow::Result<()> {
        // Repeated site observations vote once per origin and rule. Retain
        // the lowest measured value and unresolved flag independently.
        if !self.site.is_empty() {
            if self.sites.is_none() {
                let db = crate::resource::scratch()?;
                db.execute_batch(
                    "CREATE TABLE votes(origin TEXT,rule TEXT,value INTEGER,unresolved INTEGER,
                    PRIMARY KEY(origin,rule)) WITHOUT ROWID",
                )?;
                self.sites = Some(db);
            }
            let mut store = self.sites.as_ref().unwrap().prepare_cached(
                "INSERT INTO votes VALUES(?1,?2,?3,?4) ON CONFLICT(origin,rule) DO UPDATE SET
                 value=coalesce(min(value,excluded.value),value,excluded.value),
                 unresolved=unresolved OR excluded.unresolved",
            )?;
            for group in self.site.values_mut() {
                for (id, v) in group.votes.drain(..) {
                    store.execute(rusqlite::params![self.origin, id, v.value, v.unresolved])?;
                }
            }
        }
        for group in self
            .page
            .values_mut()
            .filter(|group| !group.votes.is_empty())
        {
            Self::merge(&mut self.categories, group);
            group.votes.clear();
        }
        Ok(())
    }

    fn merge(categories: &mut BTreeMap<&'static str, Category>, group: &Construct) {
        let criterion = categories
            .entry(group.policy.category)
            .or_default()
            .criteria
            .entry(group.policy.component)
            .or_insert_with(|| Criterion {
                weight: group.policy.weight,
                ..Criterion::default()
            });
        let observed = group.votes.iter().filter_map(|(_, vote)| vote.value).min();
        let unresolved = group.votes.iter().any(|(_, vote)| vote.unresolved);
        criterion.population.record(1, observed, unresolved);
        if let Some(before) = observed.filter(|&value| value < PASS) {
            for (id, _) in group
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
                let gain = repaired - before;
                if gain != 0 {
                    *criterion.marginal_units.entry(id).or_default() += gain;
                }
            }
        }
    }

    pub(super) fn note_crawl_limit(
        &mut self,
        snapshot: Option<&Value>,
        crawl_report: &Value,
        reached_page_limit: bool,
    ) -> bool {
        if !self.crawl_requested {
            return false;
        }
        let frontier = snapshot.and_then(|snapshot| {
            snapshot["_frontierPending"].as_bool().or_else(|| {
                snapshot["_frontier"]
                    .as_array()
                    .map(|urls| !urls.is_empty())
            })
        });
        let deadline = crawl_report["stoppedByDeadline"] == true;
        let abandoned = crawl_report["abandonedHosts"]
            .as_array()
            .is_some_and(|hosts| !hosts.is_empty());
        let sitemap = &crawl_report["discovery"]["sitemap"];
        // A deadline can be observed just as the last in-scope request finishes.
        // An older stored crawl may only have the stop reason.
        self.collection_incomplete = (!reached_page_limit
            && frontier.unwrap_or(deadline || abandoned))
            || (deadline && sitemap["enabled"] == true && sitemap["complete"] == false);
        self.crawl_scope_limited = frontier.unwrap_or(snapshot.is_some() && reached_page_limit)
            || crawl_report["discovery"]["depthLimited"]
                .as_u64()
                .unwrap_or(0)
                > 0;
        self.collection_incomplete
    }

    pub(super) fn category_report(&self, id: &str, rows: Option<Vec<Value>>) -> Value {
        let category = self.categories.get(id);
        let weighted = category.map(Category::score).unwrap_or_default();
        let complete_report = rows.is_some();
        let empty = Outcomes::default();
        let outcomes = category.map_or(&empty, |category| &category.outcomes);
        let mut report = outcomes.report(id, weighted, rows);
        let scope_incomplete = self.restricted_categories.contains(id)
            || self.collection_incomplete
            || self.missing_documents;
        if report["scoreState"] == "measured" && scope_incomplete {
            report["scoreState"] = json!("incomplete");
        }
        if complete_report {
            let nominal = nominal_criterion_weight(id);
            if weighted.assessed_weight == 0 && !scope_incomplete && nominal != 0 {
                report["scoreState"] = json!("not-applicable");
            }
            let bounds = if scope_incomplete && nominal != 0 {
                Some((0., 100.))
            } else {
                (weighted.assessed_weight != 0).then(|| weighted.bounds())
            };
            report["scoreCoverage"] = json!({
                "categoryWeight":super::scoring_policy::category_weight(id),
                "nominalWeight":nominal,
                "applicableWeight":weighted.assessed_weight,
                "measuredWeight":weighted.measured_weight,
                "applicableObservations":weighted.applicable_observations,
                "measuredObservations":weighted.measured_observations,
                "unresolvedObservations":weighted.unresolved,
                "lowerBound":bounds.map(|(lower, _)| lower),
                "upperBound":bounds.map(|(_, upper)| upper),
            });
        }
        report
    }

    fn note_missing(&mut self, options: &AuditOptions, url: &str, access: Access) {
        self.missing_documents |= matches!(access, Access::Unknown | Access::Unmeasured);
        self.access.record(
            access,
            !options.staging && options.seed_urls.is_empty() && url == self.entry_url,
        );
    }

    pub(super) fn finish(
        &mut self,
        options: &AuditOptions,
        records: &crate::crawl_inventory::Inventory,
        uncaptured: usize,
        robots: Option<(&url::Url, &str)>,
    ) -> anyhow::Result<()> {
        let mut last: Option<(String, Access)> = None;
        let mut accounted = 0;
        records.visit_missing(|url, record| {
            accounted += 1;
            let entry = options.seed_urls.is_empty() && url == self.entry_url;
            let intended = !options.staging
                && (entry
                    || record["discoverySources"]
                        .as_array()
                        .is_some_and(|sources| sources.iter().any(|source| source == "sitemap")));
            let status = record["statusCode"].as_u64().unwrap_or(0);
            let access = match status {
                401 | 403 | 404 | 410 | 451 | 500..=599
                    if intended && record["rateLimited"] != true =>
                {
                    Access::Blocked(Blocker::Http)
                }
                _ if intended
                    && record["blocked"] == true
                    && robots.is_some_and(|(source, text)| {
                        url::Url::parse(url).is_ok_and(|url| {
                            url.origin() == source.origin()
                                && !robots_allowed(text, &url, "googlebot")
                        })
                    }) =>
                {
                    Access::Blocked(Blocker::Robots)
                }
                _ if record["blocked"] == true && options.staging => Access::Excluded,
                _ if record["blocked"] == true => Access::Unknown,
                404 | 410 if !entry && record["rateLimited"] != true => Access::NotFound,
                _ => Access::Unmeasured,
            };
            // Count a URL once even if independent records describe multiple blockers.
            if let Some((previous, verdict)) = &mut last {
                if previous == url {
                    *verdict = access.max(*verdict);
                    return Ok(());
                }
                self.note_missing(options, previous, *verdict);
            }
            last = Some((url.to_owned(), access));
            Ok(())
        })?;
        if let Some((url, access)) = last {
            self.note_missing(options, &url, access);
        }
        let missing = uncaptured.saturating_sub(accounted) as u64;
        self.missing_documents |= missing != 0;
        self.access.unmeasured += missing;
        if let Some(db) = self.sites.take() {
            let rules: HashMap<_, _> = super::rule_definitions()
                .iter()
                .filter_map(|r| r.scoring.map(|p| (r.id, p)))
                .collect();
            let mut query =
                db.prepare("SELECT origin,rule,value,unresolved FROM votes ORDER BY origin,rule")?;
            let mut votes = query.query([])?;
            let mut previous = String::new();
            let mut site = Constructs::new();
            while let Some(row) = votes.next()? {
                let origin = row.get_ref(0)?.as_str()?;
                if origin != previous {
                    for (_, group) in site.drain() {
                        Self::merge(&mut self.categories, &group);
                    }
                    previous.clear();
                    previous.push_str(origin);
                }
                let (id, policy) = rules
                    .get_key_value(row.get_ref(1)?.as_str()?)
                    .ok_or_else(|| anyhow::anyhow!("Unknown site scoring rule"))?;
                if let Some(value) = row.get(2)? {
                    vote(&mut site, *policy, id, Observation::Measured(value));
                }
                if row.get(3)? {
                    vote(&mut site, *policy, id, Observation::Unmeasured);
                }
            }
            for group in site.values() {
                Self::merge(&mut self.categories, group);
            }
        }
        Ok(())
    }

    pub(super) fn publish(self, report: &mut Value) {
        let mut weights = BTreeMap::new();
        let mut measured_weights = 0_u64;
        let mut applicable_weights = 0_u64;
        let mut quality = 0.;
        let mut lower = 0.;
        let mut upper = 0.;
        let mut unresolved = 0_u64;
        for (&id, category) in &self.categories {
            let weighted = category.score();
            let weight = super::scoring_policy::category_weight(id);
            if weighted.assessed_weight == 0 || weight == 0 {
                continue;
            }
            weights.insert(id, weight);
            applicable_weights += weight;
            unresolved += weighted.unresolved;
            if let Some(score) = weighted.score() {
                measured_weights += weight;
                quality += weight as f64 * score;
            }
            let (lo, hi) = weighted.bounds();
            lower += weight as f64 * lo;
            upper += weight as f64 * hi;
        }
        let blocked = self.access.blocked.iter().sum::<u64>();
        let access_gaps = self.access.unmeasured + self.access.unknown;
        let measured_access = self.access.observed + blocked;
        let access = if measured_access != 0 {
            self.access.observed as f64 / measured_access as f64
        } else {
            1.
        };
        let entry_limit = if self.access.entry_blocker.is_some() {
            ENTRY_CEILING as f64
        } else {
            100.
        };
        let prevalence_limit = 100. * access;
        let ceiling = entry_limit.min(prevalence_limit);
        let uncapped = if measured_weights == 0 {
            None
        } else {
            Some(quality / measured_weights as f64)
        };
        let score = uncapped.map(|score| score.min(ceiling));
        let bounds_available = applicable_weights != 0 || blocked != 0;
        let possible_public = measured_access + access_gaps;
        // Resolve every unknown in the least and most favorable ways. A missing
        // render can add a blocker to a page that passed the static access check.
        let (access_lower, access_upper) = if possible_public != 0 {
            (
                100. * ((self.access.observed - self.access.rendered_access_unmeasured) as f64
                    / possible_public as f64),
                100. * ((self.access.observed + access_gaps) as f64 / possible_public as f64),
            )
        } else {
            (100., 100.)
        };
        let lower_entry = if self.access.entry_unresolved {
            ENTRY_CEILING as f64
        } else {
            entry_limit
        };
        // Missing documents or selected criteria can change the quality
        // population. Access uncertainty on a captured document only changes the cap.
        let (lower, upper) = if applicable_weights == 0
            || self.restricted_selection
            || self.collection_incomplete
            || self.missing_documents
        {
            (
                0.,
                entry_limit.min(if self.collection_incomplete {
                    100.
                } else {
                    access_upper
                }),
            )
        } else {
            (
                (lower / applicable_weights as f64).min(lower_entry.min(access_lower)),
                (upper / applicable_weights as f64).min(entry_limit.min(access_upper)),
            )
        };
        let state = match score {
            None => "unavailable",
            Some(_)
                if unresolved != 0
                    || access_gaps != 0
                    || self.access.rendered_access_unmeasured != 0
                    || self.restricted_selection
                    || self.collection_incomplete
                    || self.missing_documents =>
            {
                "incomplete"
            }
            Some(_) => "measured",
        };
        let mut impacts = BTreeMap::new();
        if state == "measured" {
            let before = score.expect("measured score");
            for (id, category) in &self.categories {
                let weight = super::scoring_policy::category_weight(id);
                let category_weight = category.score().measured_weight as f64;
                for criterion in category.criteria.values() {
                    for (id, units) in &criterion.marginal_units {
                        if let Some(gain) = points(*units, criterion.population.measured_weight) {
                            let repaired = quality / measured_weights as f64
                                + gain * criterion.weight as f64 * weight as f64
                                    / category_weight
                                    / measured_weights as f64;
                            let delta = repaired.min(ceiling) - before;
                            if delta > 0. {
                                impacts.insert(*id, delta);
                            }
                        }
                    }
                }
            }
        }
        report["overallScore"] = json!(score.map(display_score));
        report["overallScoreExact"] = json!(score);
        if score.is_some() && state == "incomplete" && upper - lower >= 50. {
            report["scoreHeadlineAvailable"] = json!(false);
        }
        let mut caps = Vec::new();
        if let Some(blocker) = self.access.entry_blocker {
            let reason = match blocker {
                Blocker::Noindex => "The intended public entry page declares noindex.",
                Blocker::Robots => {
                    "Robots policy blocks crawler access to the intended public entry page."
                }
                Blocker::Http => {
                    "The intended public entry page returned a blocking HTTP response."
                }
                Blocker::EmptyHtml => "The intended public entry page returned empty HTML.",
            };
            caps.push(json!({
                "id":"entry-eligibility","ceiling":ENTRY_CEILING,"reason":reason,
                "url":self.entry_url,"blocker":blocker.name(),
            }));
        }
        if blocked != 0 {
            caps.push(json!({
                "id":"public-prevalence","ceiling":prevalence_limit,
                "reason":"A verified indexing or delivery blocker affects intended public URLs.",
                "blockedPages":blocked,"observedPublicPages":measured_access,
            }));
        }
        if !caps.is_empty() {
            report["scoreCap"] = json!({"uncappedScore":uncapped,"caps":caps});
        }
        report["run"]["scoringRulesSelected"] = json!(self.scoring_selected);
        report["scoringCategoryWeights"] = json!(weights);
        report["scoringImpact"] = json!(impacts);
        report["scoreReliability"] = json!({
            "state":state,
            "restrictedRuleSelection":self.restricted_selection,
            "crawlScopeLimited":self.crawl_scope_limited,
            "browserMeasurementsRequested":self.browser_requested,
            "staging":report["run"]["staging"] == true,
            "measuredPages":self.access.observed,"blockedPages":blocked,
            "blockedBy":{"noindex":self.access.blocked[0],"robots":self.access.blocked[1],"httpStatus":self.access.blocked[2]},
            "entryBlocker":self.access.entry_blocker.map(Blocker::name),
            "accessFactor":access,
            "unmeasuredPages":self.access.unmeasured,"unknownApplicabilityPages":self.access.unknown,
            "notApplicablePages":self.access.excluded,"unresolvedConstructs":unresolved,
            "nominalCategoryWeight":super::category_definitions().iter().map(|cat| cat.weight).sum::<u64>(),
            "applicableCategoryWeight":applicable_weights,"measuredCategoryWeight":measured_weights,
            "lowerBound":bounds_available.then_some(lower),
            "upperBound":bounds_available.then_some(upper),
        });
        let empty_html = self.access.blocked[Blocker::EmptyHtml as usize];
        if empty_html != 0 {
            report["scoreReliability"]["blockedBy"]["emptyHtml"] = json!(empty_html);
        }
    }
}

fn is_html_representation(context: &Context) -> bool {
    // A real HTML response with an erroneous type remains observable evidence.
    let mime = context
        .header("content-type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    mime.is_empty()
        || mime.eq_ignore_ascii_case("text/html")
        || mime.eq_ignore_ascii_case("application/xhtml+xml")
        || super::has_html_markup(&context.html)
}

fn login_page(context: &Context) -> bool {
    context.url.path_segments().is_some_and(|mut parts| {
        parts.any(|part| {
            matches!(
                part.to_ascii_lowercase().as_str(),
                "login"
                    | "log-in"
                    | "signin"
                    | "sign-in"
                    | "signup"
                    | "sign-up"
                    | "register"
                    | "reset-password"
                    | "password-reset"
                    | "wp-login.php"
            )
        })
    }) && context
        .attr("form input[type=password i]", "type")
        .is_some()
}

fn eligibility(
    context: &Context,
    options: &AuditOptions,
    entry: bool,
    trusted_render: bool,
    rendered_block: bool,
) -> Access {
    let in_sitemap = || crate::rules::group1::sitemap_contains_page(context);
    if !(200..300).contains(&context.status) {
        return match context.status {
            401 | 403 | 404 | 410 | 451 | 500..=599
                if !options.staging && (entry || in_sitemap()) =>
            {
                Access::Blocked(Blocker::Http)
            }
            404 | 410 if !entry => Access::NotFound,
            401 | 403 | 404 | 410 | 451 => Access::Unknown,
            _ => Access::Unmeasured,
        };
    }
    if !is_html_representation(context) {
        return Access::Excluded;
    }
    if rendered_block
        || google_directives(context)
            .iter()
            .any(|d| d == "noindex" || d == "none")
    {
        return if options.staging || (!in_sitemap() && login_page(context)) {
            Access::Excluded
        } else if entry || in_sitemap() {
            Access::Blocked(Blocker::Noindex)
        } else {
            Access::Unknown
        };
    }
    if context.html.trim().is_empty() {
        if context.html.is_empty()
            && context.status == 200
            && !trusted_render
            && !options.staging
            && (entry || in_sitemap())
            && context.header("content-type").is_some_and(|media| {
                let mime = media.split(';').next().unwrap_or_default().trim();
                mime.eq_ignore_ascii_case("text/html")
                    || mime.eq_ignore_ascii_case("application/xhtml+xml")
            })
        {
            return Access::Blocked(Blocker::EmptyHtml);
        }
        return Access::Unmeasured;
    }
    let robots = match (context.robots_response_status, &context.robots_txt) {
        (Some(status), _) if (400..500).contains(&status) && status != 429 => Some(true),
        (None | Some(200), Some(text)) => {
            Some(robots_allowed(text, &context.document_url(), "googlebot"))
        }
        _ => None,
    };
    match robots {
        Some(false) if options.staging => return Access::Excluded,
        Some(false) if entry || in_sitemap() => return Access::Blocked(Blocker::Robots),
        Some(false) => return Access::Unknown,
        None => return Access::Unmeasured,
        Some(true) => {}
    }
    Access::Observed
}

#[cfg(test)]
pub(super) fn fixture_category(id: &str, rows: Vec<Value>) -> Value {
    let mut outcomes = Outcomes::default();
    let mut weighted = CategoryScore::default();
    for row in &rows {
        let role = if row["advisory"] == true {
            Role::Advisory
        } else {
            Role::Measured
        };
        outcomes.record(role, row);
        if role == Role::Measured {
            let value = match row["status"].as_str() {
                Some("pass") => PASS,
                Some("warn") => PASS / 2,
                Some("fail") => 0,
                _ => continue,
            };
            let weight = row["weight"].as_u64().unwrap_or(1);
            weighted.measured_weight += weight;
            weighted.mean_sum += weight as f64 * points(value, 1).expect("one observation");
            weighted.assessed_weight += weight;
        }
    }
    outcomes.report(id, weighted, Some(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_criterion_weight_is_invariant_to_page_replication() {
        let make = |copies| {
            let mut category = Category::default();
            let mut page = Criterion {
                weight: 4,
                ..Criterion::default()
            };
            let mut site = Criterion {
                weight: 2,
                ..Criterion::default()
            };
            for _ in 0..copies {
                page.population.record(1, Some(PASS), false);
                page.population.record(1, Some(PASS / 2), false);
            }
            site.population.record(1, Some(0), false);
            category.criteria.insert("page", page);
            category.criteria.insert("site", site);
            category.score()
        };
        let a = make(1);
        let b = make(100);
        // Two page observations average to 75. The one weight-2 site failure
        // combines with that weight-4 criterion to produce (75×4 + 0×2)/6.
        assert_eq!(a.score(), Some(50.));
        assert_eq!(b.score(), a.score());
        assert_eq!(b.bounds(), (50., 50.));
    }

    #[test]
    fn unresolved_related_evidence_preserves_the_measured_subset_and_expands_bounds() {
        let mut weighted = Weighted::default();
        weighted.record(1, Some(PASS / 2), true);
        weighted.record(1, Some(PASS), false);
        assert_eq!(weighted.score(), Some(75.));
        assert_eq!(weighted.bounds(), (50., 75.));
        assert_eq!(weighted.unresolved, 1);
    }

    #[test]
    fn category_bounds_report_unknown_denominator_observations() {
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let options = AuditOptions::default();
        let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
        let id = "core-title-present";
        let policy = crate::engine::scoring_policy::policy(id).unwrap();
        for observation in [Observation::Measured(7_000), Observation::Unmeasured] {
            vote(&mut scoring.page, policy, id, observation);
            scoring.end_page().unwrap();
        }
        let category = scoring.category_report("core", Some(vec![]));
        assert_eq!(category["scoreExact"], 70.0);
        assert_eq!(category["scoreState"], "incomplete");
        assert_eq!(category["scoreCoverage"]["applicableObservations"], 2);
        assert_eq!(category["scoreCoverage"]["measuredObservations"], 1);
        assert_eq!(category["scoreCoverage"]["lowerBound"], 35.0);
        assert_eq!(category["scoreCoverage"]["upperBound"], 85.0);
        let mut report = json!({"run":{}});
        scoring.publish(&mut report);
        assert_eq!(report["overallScoreExact"], 70.0);
        assert_eq!(report["scoreHeadlineAvailable"], false);
    }

    #[test]
    fn public_prevalence_is_a_ceiling_and_counts_each_url_once() {
        let options = AuditOptions::default();
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        for (observation, expected) in [(9_000, 75.0), (2_000, 20.0)] {
            let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
            let id = "core-title-present";
            let policy = crate::engine::scoring_policy::policy(id).unwrap();
            vote(
                &mut scoring.page,
                policy,
                id,
                Observation::Measured(observation),
            );
            scoring.end_page().unwrap();
            scoring.access.observed = 3;
            let records = [
                json!({"url":"https://example.test/offline","statusCode":410,"discoverySources":["sitemap"]}),
                json!({"url":"https://example.test/offline","blocked":true}),
            ];
            scoring
                .finish(
                    &options,
                    &crate::crawl_inventory::Inventory::import(&records, &Value::Null).unwrap(),
                    2,
                    None,
                )
                .unwrap();
            let mut report = json!({"run":{}});
            scoring.publish(&mut report);
            assert_eq!(report["overallScoreExact"], expected);
            assert_eq!(report["scoreCap"]["caps"][0]["ceiling"], 75.0);
            assert_eq!(report["scoreReliability"]["blockedPages"], 1);
            assert_eq!(report["scoreReliability"]["unmeasuredPages"], 0);
            assert_eq!(report["scoreReliability"]["unknownApplicabilityPages"], 0);
        }
    }

    #[test]
    fn linked_missing_targets_only_widen_access_bounds() {
        let options = AuditOptions {
            crawl: true,
            ..Default::default()
        };
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let entry = "https://example.test/";
        let url = "https://example.test/destination";
        for status in [404, 410, 403, 429, 500] {
            for inventory_only in [false, true] {
                let mut scoring = AuditScore::new(&rules, &options, entry.into());
                scoring.access.observed = 3;
                let id = "core-title-present";
                vote(
                    &mut scoring.page,
                    crate::engine::scoring_policy::policy(id).unwrap(),
                    id,
                    Observation::Measured(PASS),
                );
                scoring.end_page().unwrap();
                if inventory_only {
                    let records = [json!({"url":url,"statusCode":status})];
                    scoring
                        .finish(
                            &options,
                            &crate::crawl_inventory::Inventory::import(&records, &Value::Null)
                                .unwrap(),
                            1,
                            None,
                        )
                        .unwrap();
                } else {
                    let mut context = Context::from_html(url, "Error");
                    context.status = status;
                    scoring.page(&context, &options, false, false);
                }
                let mut report = json!({"run":{}});
                scoring.publish(&mut report);
                let reliability = &report["scoreReliability"];
                assert_eq!(reliability["state"], "incomplete");
                assert_eq!(reliability["blockedPages"], 0);
                if matches!(status, 404 | 410) {
                    assert_eq!(reliability["lowerBound"], 75.);
                    assert_eq!(reliability["unknownApplicabilityPages"], 1);
                    assert!(report.get("scoreHeadlineAvailable").is_none());
                } else {
                    assert_eq!(reliability["lowerBound"], 0.);
                    assert_eq!(report["scoreHeadlineAvailable"], false);
                }
            }
        }
    }

    #[test]
    fn verified_empty_html_preserves_blocker_evidence_even_without_a_score() {
        let url = "https://example.test/";
        let options = AuditOptions::default();
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let mut context = Context::from_html(url, "");
        context
            .headers
            .insert("content-type".into(), "text/html; charset=utf-8".into());
        context.status = 200;
        let mut scoring = AuditScore::new(&rules, &options, url.into());
        scoring.page(&context, &options, false, false);
        let mut report = json!({"run":{}});
        scoring.publish(&mut report);
        assert!(report["overallScoreExact"].is_null());
        assert_eq!(report["scoreReliability"]["state"], "unavailable");
        assert_eq!(report["scoreReliability"]["blockedBy"]["emptyHtml"], 1);
        assert_eq!(report["scoreCap"]["caps"][0]["blocker"], "emptyHtml");
        assert_eq!(report["scoreCap"]["caps"][0]["ceiling"], ENTRY_CEILING);
        assert_eq!(report["scoreCap"]["caps"][1]["ceiling"], 0.0);
        assert!(eligibility(&context, &options, false, false, false) == Access::Unmeasured);
        assert!(eligibility(&context, &options, true, true, false) == Access::Unmeasured);
    }

    #[test]
    fn a_marginal_repair_uses_the_two_explicit_weight_levels() {
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let options = AuditOptions::default();
        let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
        for (id, value) in [
            ("core-title-present", 0),
            ("core-description-present", PASS),
            ("security-https", PASS),
        ] {
            let policy = crate::engine::scoring_policy::policy(id).unwrap();
            vote(&mut scoring.page, policy, id, Observation::Measured(value));
        }
        scoring.end_page().unwrap();
        let mut report = json!({"run":{}});
        scoring.publish(&mut report);
        // Core equals (0×7 + 100×3)/10. Security equals 100. Only their
        // category weights 14 and 3 participate. A title repair yields 100.
        let expected = 720. / 17.;
        assert_eq!(report["scoreReliability"]["state"], "measured");
        assert!((report["overallScoreExact"].as_f64().unwrap() - expected).abs() < 1e-12);
        let delta = report["scoringImpact"]["core-title-present"]
            .as_f64()
            .unwrap();
        assert!((delta - (100. - expected)).abs() < 1e-12);
    }

    #[test]
    fn one_terminal_response_is_not_both_a_public_blocker_and_a_redirect_penalty() {
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let rule = rules
            .iter()
            .find(|rule| rule.id == "redirect-broken")
            .unwrap();
        let options = AuditOptions {
            crawl: true,
            ..AuditOptions::default()
        };
        let url = "https://example.test/docs";
        for intended in [true, false] {
            let mut context = Context::from_html(url, "<h1>Not found</h1>");
            context.status = 404;
            if intended {
                context.sitemap_urls = std::sync::Arc::new(vec![url.to_owned()]);
            }
            let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
            let page = scoring.page(&context, &options, false, false);
            let evidence = json!({"chainLength":2,"finalStatusCode":404,"pageUrl":url});
            let mut row = json!({"status":"fail","details":evidence});
            scoring.record(rule, &mut row, page);
            scoring.end_page().unwrap();
            assert_eq!(row["status"], "fail");
            assert_eq!(row["details"], evidence);
            assert_eq!(
                row["accessBlocker"].as_str(),
                intended.then_some("httpStatus")
            );
            assert_eq!(
                scoring.access.blocked[Blocker::Http as usize],
                u64::from(intended)
            );
            assert_eq!(
                row["scoringRole"],
                if intended { "diagnostic" } else { "measured" }
            );
            let score = scoring.category_report("redirect", None)["score"].clone();
            assert_eq!(score, if intended { Value::Null } else { json!(0) });
        }
    }

    #[test]
    fn blocked_render_explains_why_a_raw_pass_cannot_score() {
        let rule = crate::engine::rule_definition("perf-asset-compression").unwrap();
        let options = AuditOptions {
            measure_cwv: true,
            ..AuditOptions::default()
        };
        let url = "https://example.test/";
        let mut context = Context::from_html(url, "<h1>Home</h1>");
        context.render_diagnostics = Some(json!({"blockedRequestCount":1}));
        let mut scoring = AuditScore::new(&[rule], &options, url.into());
        let page = scoring.page(&context, &options, true, false);
        let mut row = json!({"status":"pass","details":{"assetCount":1}});
        scoring.record(rule, &mut row, page);
        assert_eq!(row["scoringRole"], "unmeasured");
        assert_eq!(row["reason"], "resources-blocked");
        assert!(row["score"].is_null());
    }

    #[test]
    fn single_page_budget_excludes_cross_page_checks_but_missing_peers_still_matter() {
        let rule = crate::engine::rule_definition("schema-entity-conflict").unwrap();
        let url = "https://example.test/";
        let context = Context::from_html(url, "<h1>Home</h1>");
        for (max_pages, expected) in [(1, "not-applicable"), (2, "unmeasured")] {
            let options = AuditOptions {
                crawl: true,
                max_pages,
                ..AuditOptions::default()
            };
            let mut scoring = AuditScore::new(&[rule], &options, url.into());
            let page = scoring.page(&context, &options, false, false);
            let mut row = json!({"status":"not-measured","reason":"needs-crawl","details":{}});
            scoring.record(rule, &mut row, page);
            assert_eq!(row["scoringRole"], expected);
            assert!(row["score"].is_null());
        }
    }

    #[test]
    fn omitted_discovered_pages_make_a_crawl_score_provisional() {
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let options = AuditOptions {
            crawl: true,
            ..AuditOptions::default()
        };
        let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
        let id = "core-title-present";
        vote(
            &mut scoring.page,
            crate::engine::scoring_policy::policy(id).unwrap(),
            id,
            Observation::Measured(PASS),
        );
        scoring.end_page().unwrap();
        let snapshot = json!({"_frontier":["https://example.test/omitted"]});
        assert!(scoring.note_crawl_limit(Some(&snapshot), &Value::Null, false));
        assert_eq!(
            scoring.category_report("core", None)["scoreState"],
            "incomplete"
        );
        let mut report = json!({"run":{"scoringVersion":crate::engine::SCORING_VERSION}});
        scoring.publish(&mut report);
        assert_eq!(report["overallScoreExact"], 100.);
        assert_eq!(report["scoreReliability"]["crawlScopeLimited"], true);
        assert_eq!(report["scoreReliability"]["state"], "incomplete");
        assert_eq!(report["scoreReliability"]["lowerBound"], 0.);
        let gate =
            crate::config::result_gate(&report, &crate::config::default_config(), Some(1.), None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["scoreGateApplied"], false);
    }

    #[test]
    fn fulfilled_crawl_scope_uses_only_the_requested_population() {
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let cases = [
            ("exhaustion", false, json!({}), false, false),
            ("page limit", true, json!({}), true, true),
            (
                "depth limit",
                false,
                json!({"discovery":{"depthLimited":2}}),
                false,
                true,
            ),
            (
                "deadline after cap",
                true,
                json!({"stoppedByDeadline":true}),
                true,
                true,
            ),
            (
                "deadline after exhaustion",
                false,
                json!({"stoppedByDeadline":true}),
                false,
                false,
            ),
        ];
        let options = AuditOptions {
            crawl: true,
            ..Default::default()
        };
        let title = crate::engine::scoring_policy::policy("core-title-present").unwrap();
        for (case, pending, crawl, reached_limit, limited) in cases {
            let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
            for value in [0].into_iter().chain([PASS; 9]) {
                scoring.access.record(Access::Observed, false);
                vote(
                    &mut scoring.page,
                    title,
                    "core-title-present",
                    Observation::Measured(value),
                );
                scoring.end_page().unwrap();
            }
            assert!(
                !scoring.note_crawl_limit(
                    Some(&json!({"_frontierPending": pending})),
                    &crawl,
                    reached_limit,
                ),
                "{case}"
            );
            let mut report = json!({"run":{"scoringVersion":crate::engine::SCORING_VERSION}});
            scoring.publish(&mut report);
            assert_eq!(report["overallScoreExact"], 90., "{case}");
            let reliability = &report["scoreReliability"];
            assert_eq!(reliability["crawlScopeLimited"], limited, "{case}");
            assert_eq!(reliability["state"], "measured", "{case}");
            assert_eq!(reliability["lowerBound"], 90., "{case}");
            assert_eq!(reliability["upperBound"], 90., "{case}");
            let gate = crate::config::result_gate(
                &report,
                &crate::config::default_config(),
                Some(90.),
                None,
            );
            assert_eq!(gate["exitCode"], 0, "{case}");
        }
    }

    #[test]
    fn uncertain_public_intent_changes_access_bounds_only() {
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let options = AuditOptions {
            crawl: true,
            ..Default::default()
        };
        let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
        let title = crate::engine::scoring_policy::policy("core-title-present").unwrap();
        for access in [Access::Observed; 3]
            .into_iter()
            .chain([Access::Unknown, Access::Excluded])
        {
            scoring.access.record(access, false);
            if access != Access::Excluded {
                vote(
                    &mut scoring.page,
                    title,
                    "core-title-present",
                    Observation::Measured(PASS),
                );
                scoring.end_page().unwrap();
            }
        }
        assert!(!scoring.note_crawl_limit(
            Some(&json!({"_frontier":["https://example.test/other"]})),
            &json!({}),
            true,
        ));
        let category = scoring.category_report("core", Some(vec![]));
        assert_eq!(category["scoreState"], "measured");
        assert_eq!(category["scoreCoverage"]["lowerBound"], 100.);
        assert_eq!(category["scoreCoverage"]["upperBound"], 100.);
        let mut report = json!({"run":{"scoringVersion":crate::engine::SCORING_VERSION}});
        scoring.publish(&mut report);
        assert_eq!(report["overallScoreExact"], 100.);
        assert!(report.get("scoreHeadlineAvailable").is_none());
        assert_eq!(report["scoreReliability"]["state"], "incomplete");
        assert_eq!(report["scoreReliability"]["lowerBound"], 75.);
        assert_eq!(report["scoreReliability"]["upperBound"], 100.);
        let gate =
            crate::config::result_gate(&report, &crate::config::default_config(), Some(1.), None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["scoreGateApplied"], false);
    }

    #[test]
    fn a_marginal_repair_cannot_remove_a_different_observed_failure() {
        let title = crate::engine::scoring_policy::policy("core-title-present").unwrap();
        let mut current = Constructs::new();
        vote(&mut current, title, "first", Observation::Measured(0));
        vote(&mut current, title, "second", Observation::Measured(0));
        let mut categories = BTreeMap::new();
        AuditScore::merge(&mut categories, &current[title.component]);
        let criterion = &categories[title.category].criteria[title.component];
        assert_eq!(criterion.population.score(), Some(0.));
        assert!(criterion.marginal_units.is_empty());
        assert_eq!(display_score(99.95), 99);
        assert_eq!(display_score(100.), 100);
    }
}
