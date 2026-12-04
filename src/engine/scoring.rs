//! Model 11 scores applicable, measured audit-health evidence by category.
use super::scoring_policy::{Observation, Policy};
use super::{google_directives, robots_allowed, AuditOptions, RuleDefinition};
use crate::context::Context;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const PASS: u64 = 2;
const ENTRY_CEILING: u64 = 49;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Blocker {
    Noindex,
    Robots,
    Http,
}

impl Blocker {
    fn name(self) -> &'static str {
        match self {
            Self::Noindex => "noindex",
            Self::Robots => "robots",
            Self::Http => "httpStatus",
        }
    }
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
    (weight != 0).then(|| (100. / PASS as f64) * units as f64 / weight as f64)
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
}

impl CategoryScore {
    fn score(self) -> Option<f64> {
        (self.measured_weight > 0).then(|| self.mean_sum / self.measured_weight as f64)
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

#[derive(Default)]
struct AccessCounts {
    observed: u64,
    blocked: [u64; 3],
    unmeasured: u64,
    unknown: u64,
    excluded: u64,
    entry_blocker: Option<Blocker>,
}

impl AccessCounts {
    fn record(&mut self, access: Access, entry: bool) {
        match access {
            Access::Observed => self.observed += 1,
            Access::Blocked(blocker) => {
                self.blocked[blocker as usize] += 1;
                if entry {
                    self.entry_blocker = Some(blocker);
                }
            }
            Access::Unmeasured => self.unmeasured += 1,
            Access::Unknown => self.unknown += 1,
            Access::Excluded => self.excluded += 1,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct PageScope {
    document: bool,
    search_representation: bool,
    delivery_blocked: bool,
    rendered: bool,
    site: usize,
}

pub(super) struct AuditScore {
    categories: BTreeMap<&'static str, Category>,
    page: Constructs,
    sites: Vec<Constructs>,
    origins: HashMap<url::Origin, usize>,
    access: AccessCounts,
    entry_url: String,
    scoring_selected: bool,
    restricted_selection: bool,
    crawl_scope_limited: bool,
    browser_requested: bool,
    crawl_requested: bool,
    rendered_title_selected: bool,
    rendered_description_selected: bool,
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
        let restricted_selection = super::rule_definitions().iter().any(|rule| {
            (rule.contributes_to_score() || ACCESS_RULES.contains(&rule.id))
                && (!rule.requires_render || options.measure_cwv)
                && !selected.contains(rule.id)
        });
        Self {
            categories: BTreeMap::new(),
            page: Constructs::new(),
            sites: vec![],
            origins: HashMap::new(),
            access: AccessCounts::default(),
            entry_url,
            scoring_selected,
            restricted_selection,
            crawl_scope_limited: false,
            browser_requested: options.measure_cwv,
            crawl_requested: options.crawl,
            rendered_title_selected: options.measure_cwv && selected.contains("js-rendered-title"),
            rendered_description_selected: options.measure_cwv
                && selected.contains("js-rendered-description"),
        }
    }

    pub(super) fn page(
        &mut self,
        context: &Context,
        options: &AuditOptions,
        trusted_render: bool,
        rendered_block: bool,
    ) -> PageScope {
        let entry = options.seed_urls.is_empty() && context.url.as_str() == self.entry_url;
        let access = eligibility(context, options, entry, rendered_block);
        self.access.record(access, entry);
        let site = *self
            .origins
            .entry(context.document_url().origin())
            .or_insert_with(|| {
                self.sites.push(Constructs::new());
                self.sites.len() - 1
            });
        let document = (200..300).contains(&context.status)
            && !context.html.trim().is_empty()
            && is_html_representation(context);
        PageScope {
            document,
            // A confirmed blocker is scored via access. Keeping independent
            // representation checks here prevents that blocker diluting defects.
            search_representation: document && access != Access::Excluded,
            delivery_blocked: access == Access::Blocked(Blocker::Http),
            rendered: trusted_render,
            site,
        }
    }

    pub(super) fn record(&mut self, rule: &RuleDefinition, row: &mut Value, page: PageScope) {
        let mut weight = 0;
        let mut score = None;
        let role = if row["advisory"] == true {
            Role::Advisory
        } else if let Some(policy) = rule.scoring {
            let observation = if page.delivery_blocked && rule.id == "redirect-broken" {
                // The same terminal response already contributes to the public
                // delivery blocker prevalence. Keep its exact redirect evidence.
                Observation::Diagnostic
            } else if !page.document && !(policy.site_wide || policy.redirect()) {
                Observation::NotApplicable
            } else if rule.requires_render && self.browser_requested && !page.rendered {
                Observation::Unmeasured
            } else {
                policy.observation(
                    row,
                    super::scoring_policy::Scope {
                        search_representation: page.search_representation,
                        browser_requested: self.browser_requested,
                        crawl_requested: self.crawl_requested,
                        rendered_title_selected: page.rendered && self.rendered_title_selected,
                        rendered_description_selected: page.rendered
                            && self.rendered_description_selected,
                    },
                )
            };
            if !matches!(
                observation,
                Observation::NotApplicable | Observation::Diagnostic
            ) {
                let groups = if policy.site_wide {
                    &mut self.sites[page.site]
                } else {
                    &mut self.page
                };
                vote(groups, policy, rule.id, observation);
            }
            match observation {
                Observation::Measured(value) => {
                    weight = policy.weight;
                    score = Some(50 * value);
                    Role::Measured
                }
                Observation::Unmeasured => Role::Unmeasured,
                Observation::UnknownApplicability => Role::UnknownApplicability,
                Observation::NotApplicable => Role::NotApplicable,
                Observation::Diagnostic => Role::Diagnostic,
            }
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
                delivery_blocked: false,
                rendered: false,
                site: 0,
            },
        );
    }

    pub(super) fn end_page(&mut self) {
        for group in self
            .page
            .values_mut()
            .filter(|group| !group.votes.is_empty())
        {
            Self::merge(&mut self.categories, group);
            group.votes.clear();
        }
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

    pub(super) fn note_crawl_limit(&mut self, snapshot: Option<&Value>, crawl_report: &Value) {
        self.crawl_scope_limited = self.crawl_requested
            && (snapshot
                .and_then(|snapshot| snapshot["_frontier"].as_array())
                .is_some_and(|urls| !urls.is_empty())
                || crawl_report["discovery"]["depthLimited"]
                    .as_u64()
                    .unwrap_or(0)
                    > 0);
    }

    pub(super) fn category_report(&self, id: &str, rows: Option<Vec<Value>>) -> Value {
        let mut report = match self.categories.get(id) {
            Some(category) => category.outcomes.report(id, category.score(), rows),
            None => Outcomes::default().report(id, CategoryScore::default(), rows),
        };
        if report["scoreState"] == "measured"
            && (self.restricted_selection
                || self.crawl_scope_limited
                || self.access.unmeasured != 0
                || self.access.unknown != 0)
        {
            report["scoreState"] = json!("incomplete");
        }
        report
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
            let Some(url) = record["url"].as_str().filter(|url| !captured.contains(url)) else {
                continue;
            };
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
                _ => Access::Unmeasured,
            };
            self.access.record(access, entry);
        }
        self.access.unmeasured += uncaptured.saturating_sub(accounted) as u64;
        for group in self.sites.iter().flat_map(|site| site.values()) {
            Self::merge(&mut self.categories, group);
        }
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
        let ceiling = if self.access.entry_blocker.is_some() {
            ENTRY_CEILING as f64
        } else {
            100.
        };
        let uncapped = (measured_weights != 0).then(|| quality / measured_weights as f64 * access);
        let score = uncapped.map(|score| score.min(ceiling));
        let bounds_available = applicable_weights != 0 || self.access.entry_blocker.is_some();
        // Missing pages can also change the applicable criterion population.
        // Bounds for the scored scope remain conservative in that case.
        let (lower, upper) = if applicable_weights == 0
            || self.restricted_selection
            || self.crawl_scope_limited
            || access_gaps != 0
        {
            (0., ceiling)
        } else {
            (
                (lower / applicable_weights as f64 * access).min(ceiling),
                (upper / applicable_weights as f64 * access).min(ceiling),
            )
        };
        let state = match score {
            None => "unavailable",
            Some(_)
                if unresolved != 0
                    || access_gaps != 0
                    || self.restricted_selection
                    || self.crawl_scope_limited =>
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
                            let delta = (repaired * access).min(ceiling) - before;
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
        if let Some(blocker) = self.access.entry_blocker {
            let reason = match blocker {
                Blocker::Noindex => "The intended public entry page declares noindex.",
                Blocker::Robots => {
                    "Robots policy blocks crawler access to the intended public entry page."
                }
                Blocker::Http => {
                    "The intended public entry page returned a blocking HTTP response."
                }
            };
            report["scoreCap"] = json!({"uncappedScore":uncapped,"caps":[{
                "id":"entry-eligibility","ceiling":ENTRY_CEILING,"reason":reason,
                "url":self.entry_url,"blocker":blocker.name(),
            }]});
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
            "lowerBound":bounds_available.then_some(lower),
            "upperBound":bounds_available.then_some(upper),
        });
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
                "login" | "log-in" | "signin" | "sign-in" | "wp-login.php"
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
                Some("warn") => 1,
                Some("fail") => 0,
                _ => continue,
            };
            let weight = row["weight"].as_u64().unwrap_or(1);
            weighted.measured_weight += weight;
            weighted.mean_sum += weight as f64 * 50. * value as f64;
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
                page.population.record(1, Some(2), false);
                page.population.record(1, Some(1), false);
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
        weighted.record(1, Some(1), true);
        weighted.record(1, Some(2), false);
        assert_eq!(weighted.score(), Some(75.));
        assert_eq!(weighted.bounds(), (50., 75.));
        assert_eq!(weighted.unresolved, 1);
    }

    #[test]
    fn a_marginal_repair_uses_the_two_explicit_weight_levels() {
        let rules = crate::engine::rule_definitions().iter().collect::<Vec<_>>();
        let options = AuditOptions::default();
        let mut scoring = AuditScore::new(&rules, &options, "https://example.test/".into());
        for (id, value) in [
            ("core-title-present", 0),
            ("core-description-present", 2),
            ("security-https", 2),
        ] {
            let policy = crate::engine::scoring_policy::policy(id).unwrap();
            vote(&mut scoring.page, policy, id, Observation::Measured(value));
        }
        scoring.end_page();
        let mut report = json!({"run":{}});
        scoring.publish(&mut report);
        // Core equals (0×4 + 100×2)/6. Security equals 100. Only their
        // category weights 14 and 8 participate. A title repair yields 100.
        let expected = (100. / 3. * 14. + 800.) / 22.;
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
            scoring.end_page();
            assert_eq!(row["status"], "fail");
            assert_eq!(row["details"], evidence);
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
            Observation::Measured(2),
        );
        scoring.end_page();
        let snapshot = json!({"_frontier":["https://example.test/omitted"]});
        scoring.note_crawl_limit(Some(&snapshot), &Value::Null);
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
