//! Compare original and re-audited observations without replacing either report.
use super::plan::{Plan, Scope, measured, requires_site};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

const MAX_ITEMS: usize = 100;
const NO_ORIGINAL: &str = "The original audit has no exact observation for this URL and rule.";
const NO_CURRENT: &str = "The validation audit has no exact observation for this URL and rule.";
const DIFFERENT_SETTINGS: &str = "The recorded audit settings are not comparable for this rule.";
const PARTIAL_RULE: &str = "The rule reported that part of its evidence could not be checked.";
const PARTIAL_RELATIONSHIPS: &str =
    "The linked crawl did not verify every required relationship for this rule.";

// Keep the most urgent outcome first when a validation returns a mixture of results.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    Inconclusive,
    Regressed,
    NewlyDetected,
    Persistent,
    Improved,
    Resolved,
}

impl Outcome {
    const ALL: [Self; 6] = [
        Self::Inconclusive,
        Self::Regressed,
        Self::NewlyDetected,
        Self::Persistent,
        Self::Improved,
        Self::Resolved,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::NewlyDetected => "newlyDetected",
            _ => self.status(),
        }
    }

    fn status(self) -> &'static str {
        match self {
            Self::Inconclusive => "inconclusive",
            Self::Regressed => "regressed",
            Self::NewlyDetected => "newly-detected",
            Self::Persistent => "persistent",
            Self::Improved => "improved",
            Self::Resolved => "resolved",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Rating {
    Pass,
    Warning,
    Failure,
    Unmeasured,
}

impl Rating {
    pub(super) fn read(row: &Value) -> Self {
        if !measured(row) {
            return Self::Unmeasured;
        }
        match row["status"].as_str() {
            Some("pass") => Self::Pass,
            Some("warn") => Self::Warning,
            Some("fail") => Self::Failure,
            _ => Self::Unmeasured,
        }
    }

    pub(super) fn issue(self) -> bool {
        matches!(self, Self::Warning | Self::Failure)
    }

    fn status(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warning => "warn",
            Self::Failure => "fail",
            Self::Unmeasured => "not-measured",
        }
    }
}

#[cfg(test)]
fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

struct Evidence<'a> {
    report: &'a Value,
    covered: usize,
    inventory: bool,
}

impl<'a> Evidence<'a> {
    fn new(
        db: &rusqlite::Connection,
        side: u8,
        report: &'a Value,
        site: bool,
    ) -> anyhow::Result<Self> {
        let (covered,inventory)=db.query_row("SELECT count(*) FILTER(WHERE covered AND (?2 OR url IN targets)), coalesce(max(inventory),0) FROM docs WHERE side=?1", (side,site),|r|Ok((r.get(0)?,r.get(1)?)))?;
        Ok(Self {
            report,
            covered,
            inventory,
        })
    }
    fn single(&self, covered: bool) -> Option<&Value> {
        (covered && self.report["run"]["crawl"] == false).then(|| &self.report["page"])
    }
    fn missing_site_coverage(&self) -> bool {
        let coverage = &self.report["coverage"];
        let run = &self.report["run"];
        let crawl = &self.report["extras"]["crawl"];
        let options = &coverage["discovery"];
        let below_cap = coverage["attempted"]
            .as_f64()
            .zip(run["maxPages"].as_f64())
            .is_some_and(|(attempted, cap)| {
                // Exactly hitting the cap cannot prove that the linked frontier was exhausted.
                attempted > 0. && attempted < cap.ceil()
            });
        self.report["extras"]["crawlIndex"]["scope"]["mode"] != "linked"
            || self.report["completionState"] != "completed"
            || coverage["detail"] != "per-page"
            || self.covered == 0
            || !self.inventory
            || !below_cap
            || ["failed", "notFetched", "rateLimited"]
                .into_iter()
                .any(|key| coverage[key].as_u64() != Some(0))
            || coverage["measured"].as_u64() != Some(self.covered as u64)
            || crawl["stoppedByDeadline"] == true
            || options["unmeasured"].as_u64().unwrap_or(0) > 0
            || options["depthLimited"].as_u64().unwrap_or(0) > 0
            || run["discoverSitemaps"] == true && options["sitemap"]["complete"] != true
            || run["discoverJavascript"] == true
                && options["javascript"]["pagesUnmeasured"].as_u64() != Some(0)
    }
}

fn settings_match(before: &Value, after: &Value, rule: &str, site_rule: bool) -> bool {
    let (a, b) = (&before["run"], &after["run"]);
    let flag = |row: &Value, key| row[key].as_bool().unwrap_or(false);
    let matching_rule_model = crate::reports::reports_share_scoring_model(before, after);
    a.is_object()
        && b.is_object()
        && matching_rule_model
        && a["ruleOptions"][rule] == b["ruleOptions"][rule]
        && ["measureCwv", "mobile", "simulateInteraction", "staging"]
            .into_iter()
            .all(|key| flag(a, key) == flag(b, key))
        && (!site_rule
            || (a["crawlFilters"] == b["crawlFilters"]
                && a["maxDepth"].as_u64() == b["maxDepth"].as_u64()
                && ["discoverSitemaps", "discoverJavascript"]
                    .into_iter()
                    .all(|key| flag(a, key) == flag(b, key))))
}

fn nonempty_evidence(value: &Value) -> bool {
    value.as_u64().is_some_and(|n| n > 0) || value.as_array().is_some_and(|rows| !rows.is_empty())
}

fn reported_gap(row: &Value) -> bool {
    // Some rule implementations report a measured pass or warning for the portion
    // they could inspect. The original observation still records its actual status.
    [
        "uncheckedCount",
        "uncheckedTargets",
        "notCrawledCount",
        "skippedSitemaps",
        "unmeasuredCount",
        "sizeUnknown",
        "timedOutCount",
        "couldNotVerifyCount",
        "notChecked",
        "uncheckedCanonicalUrls",
        "unavailableReturnUrls",
        "timeoutUrls",
    ]
    .into_iter()
    .any(|key| nonempty_evidence(&row["details"][key]))
}

fn sitemap_complete(report: &Value) -> bool {
    report["coverage"]["sitemapComplete"] == true
        || report["coverage"]["discovery"]["sitemap"]["complete"] == true
}

fn missing_pass_evidence(
    rule: &str,
    row: &Value,
    before: &Value,
    after: &Value,
) -> Option<&'static str> {
    let details = &row["details"];
    if details["reason"] == "skipped" {
        return Some("A required field was missing, so the audit skipped this check.");
    }
    match rule {
        "mobile-viewport-width"
            if details["widthValue"]
                .as_str()
                .is_none_or(|value| value.trim().is_empty()) =>
        {
            Some("The audit did not find a viewport width to measure.")
        }
        "core-canonical-http-mismatch" | "core-canonical-to-homepage"
            if details["canonicalFound"] == false =>
        {
            Some("The audit did not find a canonical URL for this check.")
        }
        "crawl-canonical-chain" if nonempty_evidence(&details["path"]) => {
            Some("The recorded canonical path loops instead of reaching a final destination.")
        }
        // The recorded pass counts annotations, but does not confirm that all
        // targets appeared in the crawl's redirect observations.
        "i18n-hreflang-to-redirect" if details["count"].as_u64() != Some(0) => {
            Some("The audit did not confirm the response of every hreflang target.")
        }
        "i18n-hreflang-to-non-canonical"
            if details["hasHreflang"] == true && details["hasCanonical"] != true =>
        {
            Some("The audit did not observe a usable canonical URL for comparison.")
        }
        "i18n-hreflang-lang-mismatch"
            if details["hasHreflang"] == true
                && (details["hasLang"] == false || details["hasSelfReference"] == false) =>
        {
            Some("The audit could not compare the page language and its hreflang self-reference.")
        }
        "crawl-sitemap-orphan-urls"
        | "crawl-sitemap-cross-duplicates"
        | "crawl-sitemap-non-200"
        | "crawl-sitemap-non-canonical"
        | "crawl-sitemap-disallowed"
            if !sitemap_complete(before) || !sitemap_complete(after) =>
        {
            Some(
                "The original or validation audit did not confirm that the sitemap inventory was collected in full.",
            )
        }
        _ => None,
    }
}

pub(super) fn has_required_row(row: Option<&Value>) -> bool {
    row.is_some_and(|row| {
        if Rating::read(row) == Rating::Unmeasured {
            matches!(
                row["reason"].as_str(),
                Some("not-applicable" | "not-compared")
            )
        } else {
            !reported_gap(row)
        }
    })
}

fn missing_relationships(db: &rusqlite::Connection, rule: &str) -> anyhow::Result<bool> {
    // Coverage containment was checked first. Every current page requires
    // evidence, and measured original pages must still be measured.
    Ok(db.query_row(
        "SELECT EXISTS(
        SELECT 1 FROM docs d
        LEFT JOIN docs p ON p.side=0 AND p.url=d.url
        LEFT JOIN observations a ON a.side=0 AND a.rule=?1 AND a.url=d.url
        LEFT JOIN observations b ON b.side=1 AND b.rule=?1 AND b.url=d.url
        WHERE d.side=1 AND d.covered AND (b.required IS NOT 1 OR
            (p.covered AND (a.required IS NOT 1 OR (a.measured AND NOT b.measured)))))",
        [rule],
        |r| r.get(0),
    )?)
}

struct Change<'a> {
    rule: &'a str,
    url: &'a str,
    before: Option<&'a Value>,
    after: Option<&'a Value>,
    outcome: Outcome,
    reason: Option<&'static str>,
}

impl Change<'_> {
    fn value(&self, rule_names: &HashMap<&str, &str>) -> Value {
        let name = self
            .after
            .and_then(|row| row["ruleName"].as_str())
            .or_else(|| self.before.and_then(|row| row["ruleName"].as_str()))
            .or_else(|| rule_names.get(self.rule).copied())
            .unwrap_or(self.rule);
        json!({"ruleId":self.rule,"ruleName":name,"url":self.url,"status":self.outcome.status(),
            "before":self.before.map(observation),"after":self.after.map(observation),"reason":self.reason})
    }
}

fn observation(row: &Value) -> Value {
    let message = row["message"]
        .as_str()
        .map(|value| value.chars().take(500).collect::<String>());
    json!({"status":Rating::read(row).status(),"message":message,"reason":row["reason"].as_str()})
}

fn detect_change(
    before: Option<&Value>,
    after: Option<&Value>,
    unknown: Option<&'static str>,
    newly_observed: bool,
) -> (Outcome, Option<&'static str>) {
    use Outcome::{Improved, Inconclusive, NewlyDetected, Persistent, Regressed, Resolved};
    use Rating::{Failure, Pass, Unmeasured, Warning};
    if let Some(reason) = unknown {
        return (Inconclusive, Some(reason));
    }
    let Some(after) = after else {
        return (Inconclusive, Some(NO_CURRENT));
    };
    if Rating::read(after) == Unmeasured {
        return (
            Inconclusive,
            Some("The validation run did not measure this rule at the original URL."),
        );
    }
    if reported_gap(after) || before.is_some_and(reported_gap) {
        return (Inconclusive, Some(PARTIAL_RULE));
    }
    let Some(before) = before else {
        return if newly_observed && Rating::read(after).issue() {
            (
                NewlyDetected,
                Some("This URL was first observed in the validation crawl."),
            )
        } else {
            (Inconclusive, Some(NO_ORIGINAL))
        };
    };
    if (before["advisory"] == true) != (after["advisory"] == true) {
        return (Inconclusive, Some(DIFFERENT_SETTINGS));
    }
    match (Rating::read(before), Rating::read(after)) {
        (Failure | Warning, Pass) => (Resolved, None),
        (Failure, Warning) => (Improved, None),
        (Warning, Failure) => (Regressed, None),
        (Pass, Warning | Failure) => (NewlyDetected, None),
        (Failure, Failure) | (Warning, Warning) => (Persistent, None),
        _ => (Inconclusive, Some(NO_ORIGINAL)),
    }
}

#[cfg(test)]
fn compare(baseline: &Value, current: &Value, plan: &Plan) -> Value {
    plan.index
        .0
        .execute_batch("DELETE FROM docs; DELETE FROM observations;")
        .unwrap();
    for (side, report) in [(0, baseline), (1, current)] {
        plan.index.inline(side, report).unwrap();
        if report["coverage"]["detail"] == "per-page" {
            for row in array(&report["categoryResults"])
                .iter()
                .flat_map(|c| array(&c["results"]))
            {
                plan.index.observation(side, row).unwrap();
            }
        }
    }
    indexed(
        baseline,
        current,
        plan,
        &crate::resource::MemoryBudget::reader(),
    )
    .unwrap()
}

pub(super) fn indexed(
    baseline: &Value,
    current: &Value,
    plan: &Plan,
    budget: &crate::resource::MemoryBudget,
) -> anyhow::Result<Value> {
    let db = &plan.index.0;
    let site = plan.scope == Scope::SiteCrawl;
    let before = Evidence::new(db, 0, baseline, site)?;
    let after = Evidence::new(db, 1, current, site)?;
    let entry = |report: &Value| {
        report["url"]
            .as_str()
            .and_then(|url| crate::context::validate_url(url).ok())
    };
    let coverage_gap = if !site {
        None
    } else if before.missing_site_coverage() {
        Some(
            "The original linked crawl did not establish complete coverage within its configured scope.",
        )
    } else if after.missing_site_coverage() {
        Some("The validation crawl did not complete coverage within its configured scope.")
    } else if entry(baseline)
        .zip(entry(current))
        .is_none_or(|(a, b)| a != b)
        || db.query_row(
            "SELECT EXISTS(SELECT 1 FROM docs a WHERE a.side=0 AND a.covered AND NOT EXISTS
        (SELECT 1 FROM docs b WHERE b.side=1 AND b.url=a.url AND b.covered))",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        Some("The validation crawl did not recheck every URL observed in the original crawl.")
    } else {
        None
    };
    let mut changes = BTreeMap::new();
    let mut counts = [0usize; 6];
    let names = crate::engine::registry();
    let names = names
        .iter()
        .filter_map(|rule| Some((rule["id"].as_str()?, rule["name"].as_str()?)))
        .collect();
    let mut left = budget.acquire("validation original", 0)?;
    let mut right = budget.acquire("validation current", 0)?;
    // The UNION deduplicates on disk. A matching NULL observation means
    // ambiguity, distinct from a URL never observed in the original crawl.
    let mut pairs = db.prepare(
        "WITH urls(url) AS (
        SELECT url FROM targets UNION
        SELECT url FROM observations WHERE ?2 AND rule=?1 AND issue AND (?3 IS NULL OR url=?3))
        SELECT u.url,t.url IS NOT NULL,a.data,b.data,a.url IS NOT NULL,p.url IS NOT NULL,
            p.final_url,d.final_url,d.status,coalesce(p.covered,0),coalesce(d.covered,0)
        FROM urls u LEFT JOIN targets t ON t.url=u.url
        LEFT JOIN observations a ON a.side=0 AND a.rule=?1 AND a.url=u.url
        LEFT JOIN observations b ON b.side=1 AND b.rule=?1 AND b.url=u.url
        LEFT JOIN docs p ON p.side=0 AND p.url=u.url
        LEFT JOIN docs d ON d.side=1 AND d.url=u.url
        WHERE a.data IS NULL OR a.issue OR b.issue",
    )?;
    for rule in plan.rule_ids.iter().map(String::as_str) {
        let scoped = requires_site(rule);
        let reason = if !plan.baseline_comparable
            || !settings_match(baseline, current, rule, scoped && site)
        {
            Some(DIFFERENT_SETTINGS)
        } else if scoped && !site {
            Some("This rule needs a linked crawl to recheck its cross-page evidence.")
        } else if scoped {
            if coverage_gap.is_none() && missing_relationships(db, rule)? {
                Some(PARTIAL_RELATIONSHIPS)
            } else {
                coverage_gap
            }
        } else {
            None
        };
        let mut rows = pairs.query((rule, site, plan.selected_url.as_deref()))?;
        while let Some(row) = rows.next()? {
            let url = row.get_ref(0)?.as_str()?;
            let target: bool = row.get(1)?;
            let decode = |i: usize,
                          lease: &mut crate::resource::Reservation|
             -> anyhow::Result<Option<Value>> {
                let Some(data) = row.get_ref(i)?.as_blob_or_null()? else {
                    return Ok(None);
                };
                lease.cover_json(data)?;
                Ok(Some(serde_json::from_slice(data)?))
            };
            let old_row = decode(2, &mut left)?;
            let new_row = decode(3, &mut right)?;
            let (old, new) = (old_row.as_ref(), new_row.as_ref());
            let known = row.get::<_, bool>(4)? || row.get::<_, bool>(5)?;
            let first = before.single(row.get(9)?);
            let second = after.single(row.get(10)?);
            let old_url = row
                .get_ref(6)?
                .as_str_or_null()?
                .or_else(|| first?["documentUrl"].as_str());
            let new_url = row
                .get_ref(7)?
                .as_str_or_null()?
                .or_else(|| second?["documentUrl"].as_str());
            let response = row
                .get::<_, Option<u64>>(8)?
                .or_else(|| second?["responseStatus"].as_u64());
            let unknown = reason.or_else(|| {
                let closing_issue = old.is_some_and(|row| Rating::read(row).issue())
                    && new.is_some_and(|row| Rating::read(row) == Rating::Pass);
                let opening_issue = old.is_some_and(|row| Rating::read(row) == Rating::Pass)
                    && new.is_some_and(|row| Rating::read(row).issue());
                if opening_issue
                    && old.is_some_and(|row| {
                        missing_pass_evidence(rule, row, baseline, current).is_some()
                    })
                {
                    return Some(
                        "The original audit did not verify the required evidence for this rule.",
                    );
                }
                if closing_issue {
                    if let Some(reason) =
                        new.and_then(|row| missing_pass_evidence(rule, row, baseline, current))
                    {
                        return Some(reason);
                    }
                    match response {
                        Some(200..=299) => (),
                        Some(_) => {
                            return Some(
                                "The validation URL did not return a successful HTTP response.",
                            );
                        }
                        None => {
                            return Some(
                                "The validation audit did not record the URL's HTTP response.",
                            );
                        }
                    }
                }
                if rule.starts_with("redirect-") {
                    return None;
                }
                match (old_url, new_url) {
                    (Some(a), Some(b)) if a != b => {
                        Some("The URL returned a different final document in the validation audit.")
                    }
                    (None, _) | (_, None) if closing_issue => Some(
                        "The original or validation audit did not record the final document URL.",
                    ),
                    _ => None,
                }
            });
            let (outcome, reason) =
                detect_change(old, new, unknown, site && coverage_gap.is_none() && !known);
            counts[outcome as usize] += 1;
            changes.insert(
                (!target, outcome, url.to_owned(), rule),
                Change {
                    rule,
                    url,
                    before: old,
                    after: new,
                    outcome,
                    reason,
                }
                .value(&names),
            );
            if changes.len() > MAX_ITEMS {
                changes.pop_last();
            }
        }
    }
    let total: usize = counts.iter().sum();
    let status = Outcome::ALL
        .into_iter()
        .find(|&outcome| counts[outcome as usize] > 0)
        .unwrap_or(Outcome::Inconclusive);
    let items = changes.into_values().collect::<Vec<_>>();
    let counts = Outcome::ALL
        .into_iter()
        .map(|outcome| (outcome.key().to_owned(), json!(counts[outcome as usize])))
        .collect::<serde_json::Map<_, _>>();
    Ok(
        json!({"status":status.status(),"counts":counts,"items":items,"total":total,"truncated":total > MAX_ITEMS,
        "coverage":{"before":before.covered,"after":after.covered,
        "complete":coverage_gap.is_none() && status != Outcome::Inconclusive,"reason":coverage_gap}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "https://example.test/a?variant=100%25&ref=a%26b";
    const B: &str = "https://example.test/a?variant=100%25&ref=ab";
    const C: &str = "https://example.test/c";
    const TITLE: &str = "core-title-present";
    const CANONICAL_REDIRECT: &str = "crawl-canonical-redirect";
    const UNIQUE: &str = "core-title-unique";

    fn row(rule: &str, url: &str, status: &str) -> Value {
        json!({"ruleId":rule,"status":status,"message":format!("The rule returned {status}."),
            "weight":if status == "not-measured" {0} else {1},"details":{"pageUrl":url}})
    }

    fn report(urls: &[&str], rows: Vec<Value>) -> Value {
        let inventory = urls
            .iter()
            .map(|url| json!({"url":url,"status":200,"finalUrl":url}))
            .collect::<Vec<_>>();
        json!({"url":"https://example.test/","run":{"crawl":true,"maxPages":200,"timeout":30_000,
            "scoringVersion":crate::engine::SCORING_VERSION,"measureCwv":false,"mobile":false,
            "simulateInteraction":false,"discoverSitemaps":false,"discoverJavascript":false},
            "scoringCategoryWeights":{"core":1},
            "completionState":"completed", "coverage":{"detail":"per-page","pages":urls,
            "attempted":urls.len(),"measured":urls.len(),"failed":0,"notFetched":0,"rateLimited":0},
            "extras":{"crawlIndex":{"scope":{"mode":"linked"},"rows":inventory}},
            "categoryResults":[{"categoryId":"core","results":rows}]})
    }

    fn plan(before: &Value, rule: Option<&str>, url: Option<&str>) -> Plan {
        super::super::plan::build(
            before,
            rule,
            url,
            array(&before["categoryResults"][0]["results"]),
            &crate::config::default_config(),
        )
        .unwrap()
    }

    #[test]
    fn rechecks_advisory_evidence_without_reinterpreting_version_eight() {
        const SCHEMA_DRIFT: &str = "geo-schema-drift";
        let advisory = |status| {
            let mut evidence = row(SCHEMA_DRIFT, A, status);
            evidence["advisory"] = json!(true);
            evidence["weight"] = json!(0);
            evidence
        };
        let before = report(&[A], vec![advisory("warn")]);
        let after = report(&[A], vec![advisory("pass")]);
        let planned = plan(&before, Some(SCHEMA_DRIFT), Some(A));
        assert_eq!(compare(&before, &after, &planned)["status"], "resolved");

        let mut legacy = report(&[A], vec![row(SCHEMA_DRIFT, A, "warn")]);
        legacy["run"]["scoringVersion"] = json!(8);
        let planned = plan(&legacy, Some(SCHEMA_DRIFT), Some(A));
        let changed = compare(&legacy, &after, &planned);
        assert_eq!(changed["status"], "inconclusive");
        assert_eq!(changed["items"][0]["reason"], DIFFERENT_SETTINGS);

        let mut legacy = report(&[A], vec![row(TITLE, A, "warn")]);
        legacy["run"]["scoringVersion"] = json!(8);
        let after = report(&[A], vec![row(TITLE, A, "pass")]);
        let planned = plan(&legacy, Some(TITLE), Some(A));
        assert_eq!(compare(&legacy, &after, &planned)["status"], "inconclusive");
    }

    #[test]
    fn url_validation_excludes_advisory_observations_and_keeps_explicit_rechecks() {
        const ABOUT: &str = "eeat-about-page";
        const CANONICAL_FRAGMENT: &str = "core-canonical-fragment";
        let advisory = |rule| {
            let mut evidence = row(rule, A, "warn");
            evidence["advisory"] = json!(true);
            evidence["weight"] = json!(0);
            evidence
        };
        let baseline = report(
            &[A],
            vec![
                row(TITLE, A, "fail"),
                advisory(ABOUT),
                advisory(CANONICAL_FRAGMENT),
            ],
        );
        let current = report(
            &[A],
            vec![
                row(TITLE, A, "pass"),
                advisory(ABOUT),
                advisory(CANONICAL_FRAGMENT),
            ],
        );
        let planned = plan(&baseline, None, Some(A));
        assert_eq!(planned.rule_ids, vec![TITLE]);
        let outcome = compare(&baseline, &current, &planned);
        assert_eq!(outcome["status"], "resolved");
        assert_eq!(outcome["counts"]["persistent"], 0);
        assert_eq!(outcome["items"][0]["ruleId"], TITLE);

        let planned = plan(&baseline, Some(ABOUT), Some(A));
        assert_eq!(planned.rule_ids, vec![ABOUT]);
        let outcome = compare(&baseline, &current, &planned);
        assert_eq!(outcome["status"], "persistent");
        assert_eq!(outcome["items"][0]["ruleId"], ABOUT);

        let mut legacy = report(&[A], vec![row(TITLE, A, "fail"), row(ABOUT, A, "warn")]);
        legacy["run"]["scoringVersion"] = json!(8);
        let planned = plan(&legacy, None, Some(A));
        assert_eq!(planned.rule_ids, vec![TITLE]);
        assert_eq!(
            compare(&legacy, &current, &planned)["status"],
            "inconclusive"
        );
    }

    #[test]
    fn keeps_severity_transitions_and_exact_page_identity() {
        let before = report(&[A], vec![row(TITLE, A, "fail")]);
        let planned = plan(&before, Some(TITLE), Some(A));
        assert_eq!(planned.scope, Scope::AffectedUrls);
        for (rating, expected) in [
            ("pass", "resolved"),
            ("warn", "improved"),
            ("fail", "persistent"),
            ("not-measured", "inconclusive"),
        ] {
            let after = report(&[A, B], vec![row(TITLE, A, rating), row(TITLE, B, "pass")]);
            let result = compare(&before, &after, &planned);
            assert_eq!(result["status"], expected);
            assert_eq!(result["items"][0]["status"], expected);
            assert_eq!(result["items"][0]["url"], A);
            assert_eq!(result["items"][0]["before"]["status"], "fail");
            assert_eq!(result["items"][0]["after"]["status"], rating);
        }
        let after = report(&[B], vec![row(TITLE, B, "pass")]);
        let mismatch = compare(&before, &after, &planned);
        assert_eq!(mismatch["status"], "inconclusive");
        assert_eq!(mismatch["items"][0]["reason"], NO_CURRENT);
        assert!(mismatch["items"][0]["after"].is_null());

        let before = report(
            &[A],
            vec![row(TITLE, A, "warn"), row(CANONICAL_REDIRECT, A, "pass")],
        );
        let planned = plan(&before, None, Some(A));
        let after = report(
            &[A],
            vec![row(TITLE, A, "fail"), row(CANONICAL_REDIRECT, A, "warn")],
        );
        let comparison = compare(&before, &after, &planned);
        assert_eq!(comparison["status"], "regressed");
        assert_eq!(comparison["counts"]["regressed"], 1);
        assert_eq!(comparison["counts"]["newlyDetected"], 1);
        assert_eq!(comparison["items"][1]["status"], "newly-detected");

        let length = "core-title-length";
        let diagnostic = |status| {
            let mut finding = row(length, A, status);
            finding["scoringRole"] = json!("diagnostic");
            finding["weight"] = json!(0);
            finding
        };
        let before = report(&[A], vec![diagnostic("warn")]);
        let after = report(&[A], vec![diagnostic("pass")]);
        let explicit = plan(&before, Some(length), Some(A));
        assert_eq!(compare(&before, &after, &explicit)["status"], "resolved");
    }

    #[test]
    fn rejects_summary_duplicates_disabled_settings_and_changed_document() {
        let original = report(&[A], vec![row(TITLE, A, "fail")]);
        let planned = plan(&original, Some(TITLE), Some(A));
        let current = report(&[A], vec![row(TITLE, A, "pass")]);
        let mut synthetic = original.clone();
        synthetic["coverage"]["detail"] = json!("aggregated");
        assert_eq!(
            compare(&synthetic, &current, &planned)["status"],
            "inconclusive"
        );
        let mut duplicate = current.clone();
        duplicate["categoryResults"][0]["results"] =
            json!([row(TITLE, A, "pass"), row(TITLE, A, "fail")]);
        assert_eq!(
            compare(&original, &duplicate, &planned)["status"],
            "inconclusive"
        );
        let mut disabled = current.clone();
        disabled["categoryResults"][0]["results"][0]["weight"] = json!(0);
        assert_eq!(
            compare(&original, &disabled, &planned)["items"][0]["after"]["status"],
            "not-measured"
        );
        let mut changed_run = current.clone();
        changed_run["run"]["staging"] = json!(true);
        assert_eq!(
            compare(&original, &changed_run, &planned)["items"][0]["reason"],
            DIFFERENT_SETTINGS
        );
        let mut changed_document = current;
        changed_document["extras"]["crawlIndex"]["rows"][0]["finalUrl"] = json!(B);
        assert_eq!(
            compare(&original, &changed_document, &planned)["status"],
            "inconclusive"
        );
    }

    #[test]
    fn broad_rules_require_a_linked_run_without_cap_gaps_or_lost_peer_evidence() {
        let baseline = report(
            &[A, B],
            vec![row(UNIQUE, A, "warn"), row(UNIQUE, B, "warn")],
        );
        let planned = plan(&baseline, Some(UNIQUE), None);
        assert_eq!(planned.scope, Scope::SiteCrawl);
        let current = report(
            &[A, B],
            vec![row(UNIQUE, A, "pass"), row(UNIQUE, B, "pass")],
        );
        let normal = compare(&baseline, &current, &planned);
        assert_eq!(normal["status"], "resolved");
        assert_eq!(normal["counts"]["resolved"], 2);

        let mut capped = current.clone();
        capped["run"]["maxPages"] = json!(2);
        let mut failed_discovery_b = baseline.clone();
        failed_discovery_b["run"]["discoverJavascript"] = json!(true);
        failed_discovery_b["coverage"]["discovery"]["javascript"]["pagesUnmeasured"] = json!(1);
        let mut failed_discovery_c = current.clone();
        failed_discovery_c["run"]["discoverJavascript"] = json!(true);
        failed_discovery_c["coverage"]["discovery"]["javascript"]["pagesUnmeasured"] = json!(0);
        let lost_peer = report(
            &[A, C],
            vec![row(UNIQUE, A, "pass"), row(UNIQUE, C, "pass")],
        );
        let missing_peer_rule = report(&[A, B], vec![row(UNIQUE, A, "pass")]);
        let skip_peer = report(
            &[A, B],
            vec![row(UNIQUE, A, "pass"), row(UNIQUE, B, "not-measured")],
        );
        for (old, new) in [
            (&baseline, &capped),
            (&failed_discovery_b, &failed_discovery_c),
            (&baseline, &lost_peer),
            (&baseline, &missing_peer_rule),
            (&baseline, &skip_peer),
        ] {
            let result = compare(old, new, &planned);
            assert_eq!(result["status"], "inconclusive", "{result}");
            assert_eq!(result["counts"]["resolved"], 0);
        }

        let mut imported = baseline.clone();
        imported["extras"]["crawlIndex"]["scope"]["mode"] = json!("list");
        let targeted = plan(&imported, Some(UNIQUE), Some(A));
        assert_eq!(targeted.scope, Scope::AffectedUrls);
        assert_eq!(
            compare(&imported, &current, &targeted)["status"],
            "inconclusive"
        );
    }

    #[test]
    fn includes_newly_observed_site_issues_only_at_unseen_urls_with_comparable_coverage() {
        let baseline = report(
            &[A, B],
            vec![row(UNIQUE, A, "warn"), row(UNIQUE, B, "pass")],
        );
        let planned = plan(&baseline, Some(UNIQUE), None);
        let current = report(
            &[A, B, C],
            vec![
                row(UNIQUE, A, "pass"),
                row(UNIQUE, B, "pass"),
                row(UNIQUE, C, "warn"),
            ],
        );
        let result = compare(&baseline, &current, &planned);
        assert_eq!(result["counts"]["resolved"], 1);
        assert_eq!(result["counts"]["newlyDetected"], 1);
        assert_eq!(result["status"], "newly-detected");
        assert_eq!(result["items"][1]["url"], C);
        assert!(result["items"][1]["before"].is_null());

        let mut known = baseline.clone();
        known["extras"]["crawlIndex"]["rows"]
            .as_array_mut()
            .unwrap()
            .push(json!({"url":C, "measurement":"not-fetched"}));
        let result = compare(&known, &current, &planned);
        assert_eq!(result["items"][1]["status"], "inconclusive");
        assert_eq!(result["counts"]["newlyDetected"], 0);
    }

    #[test]
    fn treats_a_pass_with_unchecked_rule_evidence_as_inconclusive() {
        let rule = "crawl-hreflang-reciprocity";
        let baseline = report(&[A, B], vec![row(rule, A, "warn"), row(rule, B, "pass")]);
        let planned = plan(&baseline, Some(rule), None);
        let mut current = report(&[A, B], vec![row(rule, A, "pass"), row(rule, B, "pass")]);
        current["categoryResults"][0]["results"][0]["details"]["uncheckedTargets"] = json!(1);
        let result = compare(&baseline, &current, &planned);
        assert_eq!(result["status"], "inconclusive");
        assert_eq!(result["counts"]["resolved"], 0);
        assert_eq!(result["items"][0]["after"]["status"], "pass");
    }

    #[test]
    fn a_single_page_result_requires_observed_success_and_the_original_document() {
        fn single(rows: Vec<Value>) -> Value {
            let mut value = report(&[A], rows);
            value["url"] = json!(A);
            value["run"]["crawl"] = json!(false);
            value["run"]["maxPages"] = json!(1);
            value.as_object_mut().unwrap().remove("extras");
            value["page"] = json!({"responseStatus":200,"documentUrl":A});
            value
        }
        let baseline = single(vec![row(TITLE, A, "fail")]);
        let plan = plan(&baseline, Some(TITLE), Some(A));
        let current = single(vec![row(TITLE, A, "pass")]);
        assert_eq!(compare(&baseline, &current, &plan)["status"], "resolved");
        for status in [Value::Null, json!(404), json!(302)] {
            let mut incomplete = current.clone();
            incomplete["page"]["responseStatus"] = status;
            assert_eq!(
                compare(&baseline, &incomplete, &plan)["status"],
                "inconclusive"
            );
        }
        for document in [Value::Null, json!(B)] {
            let mut missing = baseline.clone();
            missing["page"]["documentUrl"] = document;
            assert_eq!(compare(&missing, &current, &plan)["status"], "inconclusive");
        }
    }

    #[test]
    fn exact_cross_page_selection_uses_peers_as_evidence_not_reported_targets() {
        let baseline = report(
            &[A, B],
            vec![row(UNIQUE, A, "warn"), row(UNIQUE, B, "warn")],
        );
        let plan = plan(&baseline, Some(UNIQUE), Some(A));
        assert_eq!(plan.scope, Scope::SiteCrawl);
        assert_eq!(plan.selected_url.as_deref(), Some(A));
        let current = report(
            &[A, B],
            vec![row(UNIQUE, A, "pass"), row(UNIQUE, B, "fail")],
        );
        let result = compare(&baseline, &current, &plan);
        assert_eq!(result["total"], 1);
        assert_eq!(result["items"][0]["url"], A);
        assert_eq!(result["status"], "resolved");

        let missing_peer = report(&[A, B], vec![row(UNIQUE, A, "pass")]);
        let result = compare(&baseline, &missing_peer, &plan);
        assert_eq!(result["total"], 1);
        assert_eq!(result["status"], "inconclusive");
    }

    #[test]
    fn an_external_link_pass_with_skipped_checks_cannot_resolve_a_failure() {
        let rule = "links-external-valid";
        let baseline = report(&[A], vec![row(rule, A, "fail")]);
        let planned = plan(&baseline, Some(rule), None);
        assert_eq!(planned.scope, Scope::AffectedUrls);
        for marker in ["couldNotVerifyCount", "notChecked"] {
            let mut current = report(&[A], vec![row(rule, A, "pass")]);
            current["categoryResults"][0]["results"][0]["details"][marker] = json!(1);
            let result = compare(&baseline, &current, &planned);
            assert_eq!(result["status"], "inconclusive");
            assert_eq!(result["items"][0]["reason"], PARTIAL_RULE);
        }
    }

    #[test]
    fn passes_from_skipped_comparators_or_delegated_checks_do_not_close_issues() {
        for (rule, details) in [
            ("content-title-same-as-h1", json!({"reason":"skipped"})),
            (
                "content-title-same-as-description",
                json!({"reason":"skipped"}),
            ),
            ("mobile-viewport-width", json!({"viewportFound":false})),
            (
                "mobile-viewport-width",
                json!({"viewportContent":"initial-scale=1"}),
            ),
            ("content-title-pixel-width", json!({"reason":"skipped"})),
            (
                "content-description-pixel-width",
                json!({"reason":"skipped"}),
            ),
            (
                "core-canonical-http-mismatch",
                json!({"canonicalFound":false}),
            ),
            (
                "core-canonical-to-homepage",
                json!({"canonicalFound":false}),
            ),
            ("crawl-canonical-chain", json!({"path":[A,B,A]})),
            ("i18n-hreflang-to-redirect", json!({"count":2})),
            (
                "i18n-hreflang-to-non-canonical",
                json!({"hasHreflang":true,"hasCanonical":false}),
            ),
            (
                "i18n-hreflang-lang-mismatch",
                json!({"hasHreflang":true,"hasSelfReference":false}),
            ),
        ] {
            let baseline = report(&[A], vec![row(rule, A, "warn")]);
            let planned = plan(&baseline, Some(rule), None);
            let mut observed = row(rule, A, "pass");
            observed["details"]
                .as_object_mut()
                .unwrap()
                .extend(details.as_object().unwrap().clone());
            let current = report(&[A], vec![observed]);
            let result = compare(&baseline, &current, &planned);
            assert_eq!(result["status"], "inconclusive", "{rule}: {result}");
            assert_eq!(result["items"][0]["after"]["status"], "pass");
            assert!(
                result["items"][0]["reason"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
        }
    }

    #[test]
    fn sitemap_relationship_closure_needs_complete_sitemap_evidence_on_both_runs() {
        let rule = "crawl-sitemap-orphan-urls";
        let mut baseline = report(&[A], vec![row(rule, A, "warn")]);
        let planned = plan(&baseline, Some(rule), None);
        let mut current = report(&[A], vec![row(rule, A, "pass")]);
        current["coverage"]["sitemapComplete"] = json!(true);
        assert_eq!(
            compare(&baseline, &current, &planned)["status"],
            "inconclusive"
        );
        baseline["coverage"]["discovery"]["sitemap"]["complete"] = json!(true);
        assert_eq!(compare(&baseline, &current, &planned)["status"], "resolved");
        current["coverage"]["sitemapComplete"] = json!(false);
        assert_eq!(
            compare(&baseline, &current, &planned)["status"],
            "inconclusive"
        );
    }

    #[test]
    fn bounds_result_items_without_truncating_counts() {
        let urls = (0..150)
            .map(|id| format!("https://example.test/{id:03}"))
            .collect::<Vec<_>>();
        let urls = urls.iter().map(String::as_str).collect::<Vec<_>>();
        let before = report(
            &urls,
            urls.iter().map(|url| row(TITLE, url, "fail")).collect(),
        );
        let current = report(
            &urls,
            urls.iter().map(|url| row(TITLE, url, "pass")).collect(),
        );
        let planned = plan(&before, Some(TITLE), None);
        let result = compare(&before, &current, &planned);
        assert_eq!(result["total"], 150);
        assert_eq!(result["counts"]["resolved"], 150);
        assert_eq!(result["truncated"], true);
        assert_eq!(array(&result["items"]).len(), MAX_ITEMS);
    }
}
