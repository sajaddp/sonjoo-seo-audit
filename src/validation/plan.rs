//! Select the evidence-bearing pages and the smallest audit scope that can reproduce a finding.
use crate::{config, context::validate_url, engine, engine::AuditOptions};
use anyhow::{Result, anyhow, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MAX_EXPLICIT_URLS: usize = 1_000;
const PREVIEW_URLS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Scope {
    AffectedUrls,
    SiteCrawl,
}

pub(crate) struct Plan {
    pub options: AuditOptions,
    pub config: Value,
    pub scope: Scope,
    pub(super) index: super::Index,
    target_urls: Vec<String>,
    target_count: usize,
    pub selected_url: Option<String>,
    pub rule_ids: Vec<String>,
    pub baseline_comparable: bool,
    reason: &'static str,
    coverage_note: Option<&'static str>,
}

impl Plan {
    pub(crate) fn preview(&self) -> Value {
        let mut preview = json!({
            "scope": self.scope,
            "urlCount": self.target_count,
            "urls": &self.target_urls[..self.target_urls.len().min(PREVIEW_URLS)],
            "ruleIds": self.rule_ids,
            "pageLimit": self.options.max_pages,
            "reason": self.reason,
        });
        let coverage_note = if self.baseline_comparable {
            self.coverage_note
        } else {
            Some(
                "The original measurement settings or engine could not be fully reproduced. The result will be inconclusive.",
            )
        };
        if let Some(note) = coverage_note {
            preview["coverageNote"] = json!(note);
        }
        preview
    }
}

/// Affected-URL audits may include bounded related requests already made by a rule.
/// Rules that need the linked inventory (or whose independence is unknown) replay the crawl.
pub(crate) fn requires_site(id: &str) -> bool {
    let Some((category, _)) = id.split_once('-') else {
        return true;
    };
    match category {
        "a11y" | "cwv" | "geo" | "htmlval" | "images" | "js" | "legal" | "mobile" | "perf"
        | "redirect" | "security" | "technical" | "url" => false,
        "core" => id == "core-title-unique",
        "content" => matches!(
            id,
            "content-duplicate-description"
                | "content-duplicate-exact"
                | "content-duplicate-near"
                | "content-duplicate-h1"
                | "content-thin-vs-site"
                | "content-title-pattern"
        ),
        "eeat" => id == "eeat-nap-consistency",
        "social" => id == "social-duplicate-og",
        "schema" => matches!(
            id,
            "schema-entity-conflict"
                | "schema-entity-dangling"
                | "schema-entity-type-drift"
                | "schema-entity-split"
        ),
        "i18n" => matches!(
            id,
            "i18n-hreflang-return-links"
                | "i18n-hreflang-to-broken"
                | "i18n-hreflang-to-redirect"
                | "i18n-hreflang-incoming-invalid"
        ),
        "links" => matches!(
            id,
            "links-depth"
                | "links-orphan-pages"
                | "links-inbound-all-nofollow"
                | "links-inbound-mixed-follow"
                | "links-inbound-low-quality"
                | "links-inbound-anchor-text"
                | "links-weak-inbound"
                | "links-chrome-inbound"
        ),
        "crawl" => !matches!(
            id,
            "crawl-schema-noindex-conflict"
                | "crawl-pagination-canonical"
                | "crawl-pagination-broken"
                | "crawl-pagination-loop"
                | "crawl-pagination-sequence"
                | "crawl-pagination-noindex"
                | "crawl-pagination-orphaned"
                | "crawl-indexability-conflict"
                | "crawl-canonical-redirect"
                | "crawl-blocked-resources"
                | "crawl-blocked-images"
                | "crawl-crawl-delay"
                | "crawl-pdf-size"
        ),
        _ => true,
    }
}

fn row_url(row: &Value) -> Option<&str> {
    row["pageUrl"]
        .as_str()
        .or_else(|| row["details"]["pageUrl"].as_str())
        .filter(|_| row.get("samplePages").is_none())
}

pub(super) fn measured(row: &Value) -> bool {
    row["notMeasured"] != true
        && !matches!(
            row["scoringRole"].as_str(),
            Some("unmeasured" | "unknown-applicability")
        )
        && matches!(crate::reports::status(row), "fail" | "warn" | "pass")
}

fn settings(profile: &Value, entry: String, source_mode: Option<&str>) -> Result<AuditOptions> {
    let crawl = profile["crawl"]
        .as_bool()
        .unwrap_or(matches!(source_mode, Some("list" | "linked")));
    Ok(AuditOptions {
        url: entry,
        crawl,
        discover_sitemaps: crawl.then(|| profile["discoverSitemaps"] == true),
        max_pages: if crawl {
            profile
                .get("maxPages")
                .map(config::page_budget)
                .transpose()?
                .unwrap_or(config::DEFAULT_AUDIT_MAX_PAGES)
        } else {
            1
        },
        concurrency: profile["concurrency"].as_f64().unwrap_or(3.).ceil() as usize,
        timeout: profile["timeout"].as_f64().unwrap_or(30_000.) as u64,
        measure_cwv: profile["measureCwv"] == true,
        mobile: profile["mobile"] == true,
        mobile_budget: profile
            .get("mobileBudget")
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default(),
        simulate_interaction: profile["simulateInteraction"] == true && !crawl,
        refresh: true,
        staging: profile["staging"] == true,
        ignore_crawl_delay: profile["ignoreCrawlDelay"] == true,
        max_duration: profile["maxDuration"].as_u64(),
        ..AuditOptions::default()
    })
}

fn string_list(field: &Value) -> Vec<String> {
    field
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Use immutable source settings. Recorded URL and rule settings can still guide a
/// recheck if the original full configuration is missing, but cannot prove parity.
fn replay_config(original: &Value, profile: &Value, ids: &[String]) -> (Value, bool) {
    let mut config = config::merge_configs(&config::default_config(), original);
    config.as_object_mut().unwrap().remove("_runtime");
    let mut recorded_matches = true;
    if let Some(depth) = profile.get("maxDepth") {
        recorded_matches &= config["crawler"]["max_depth"] == *depth;
        config["crawler"]["max_depth"] = depth.clone();
    }
    for (recorded, setting) in [
        ("include", "include"),
        ("exclude", "exclude"),
        ("excludeLinkSelectors", "exclude_link_selectors"),
        ("allowQueryParams", "allow_query_params"),
        ("dropQueryPrefixes", "drop_query_prefixes"),
    ] {
        if let Some(value) = profile["crawlFilters"].get(recorded) {
            recorded_matches &= config["crawler"][setting] == *value;
            config["crawler"][setting] = value.clone();
        }
    }
    for id in ids {
        let recorded = &profile["ruleOptions"][id];
        if let Some(recorded) = recorded.as_object() {
            let effective = config::effective_rule_options(&config["rule_options"], id);
            recorded_matches &= recorded.iter().all(|(key, value)| effective[key] == *value);
            let existing = config["rule_options"][id]
                .as_object()
                .cloned()
                .unwrap_or_default();
            config["rule_options"][id] = config::merge_configs(&json!(existing), &json!(recorded));
        }
    }
    let enable = string_list(&config["rules"]["enable"]);
    let disable = string_list(&config["rules"]["disable"]);
    recorded_matches &= ids
        .iter()
        .all(|id| config::is_rule_enabled(id, &enable, &disable));
    config["rules"]["enable"] = json!(ids);
    config["rules"]["disable"] = json!([]);
    if let Some(overrides) = config["rules"]["override"].as_object_mut() {
        overrides.retain(|id, _| ids.contains(id));
    }
    config["custom"] = json!({"search":[],"extract":[]});
    (config, recorded_matches && original.is_object())
}

#[cfg(test)]
pub(crate) fn build(
    baseline: &Value,
    rule_id: Option<&str>,
    page_url: Option<&str>,
    rule_rows: &[Value],
    config: &Value,
) -> Result<Plan> {
    build_indexed(
        baseline,
        rule_id,
        page_url,
        super::Index::new()?,
        config,
        |visit| rule_rows.iter().try_for_each(visit),
    )
}

pub(super) fn build_indexed(
    baseline: &Value,
    rule_id: Option<&str>,
    page_url: Option<&str>,
    index: super::Index,
    config: &Value,
    scan: impl FnOnce(&mut dyn FnMut(&Value) -> Result<()>) -> Result<()>,
) -> Result<Plan> {
    let definitions = engine::rule_definitions();
    if rule_id.is_none() && page_url.is_none() {
        bail!("Choose a rule or an affected URL to validate.");
    }
    if rule_id.is_some_and(|id| engine::rule_definition(id).is_none()) {
        bail!("This rule is unavailable for validation in this version of Sonjoo.");
    }
    if baseline["coverage"]["detail"] == "aggregated" {
        bail!(
            "This report only retains summary findings. Run a fresh audit to collect per-URL evidence before validation."
        );
    }
    let entry = baseline["url"]
        .as_str()
        .ok_or_else(|| anyhow!("This audit has no recorded entry URL."))?;
    let entry = validate_url(entry)?.to_string();
    let profile = &baseline["run"];
    let source_mode = baseline["extras"]["crawlIndex"]["scope"]["mode"].as_str();
    let mut options = settings(profile, entry, source_mode)?;
    let linked = profile["crawl"] == true && source_mode == Some("linked");

    let mut affected_ids = BTreeSet::new();
    let mut passing = BTreeSet::new();
    scan(&mut |row| {
        if baseline["coverage"]["detail"] == "per-page" {
            index.observation(0, row)?;
        }
        let Some(url) = row_url(row).filter(|url| page_url.is_none_or(|page| *url == page)) else {
            return Ok(());
        };
        let Some(id) = row["ruleId"]
            .as_str()
            .or(rule_id)
            .filter(|id| rule_id.is_none_or(|requested| *id == requested))
        else {
            return Ok(());
        };
        let Some(definition) = engine::rule_definition(id) else {
            return Ok(());
        };
        if !measured(row)
            || (rule_id.is_none()
                && (row["advisory"] == true
                    || row["scoringRole"].as_str().map_or_else(
                        || !definition.contributes_to_score(),
                        |role| role != "measured",
                    )))
        {
            return Ok(());
        }
        if row["status"] == "pass" {
            if rule_id.is_none() && !requires_site(id) {
                passing.insert(id.to_owned());
            }
            return Ok(());
        }
        validate_url(url)?;
        index
            .0
            .prepare_cached("INSERT OR IGNORE INTO targets VALUES(?)")?
            .execute([url])?;
        affected_ids.insert(id.to_owned());
        Ok(())
    })?;
    let target_count: usize = index
        .0
        .query_row("SELECT count(*) FROM targets", [], |r| r.get(0))?;
    if target_count == 0 {
        if rule_id.is_none() {
            bail!(
                "This URL has no scored warning or failure to recheck. Choose an advisory rule to validate its observation."
            );
        }
        bail!(
            "This selection has no measured warning or failure with an exact URL in the original audit."
        );
    }
    if !options.crawl
        && index.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM targets WHERE url<>?)",
            [&options.url],
            |r| r.get::<_, bool>(0),
        )?
    {
        bail!("This single-page report has no corresponding finding for the requested URL.");
    }
    let target_urls = index
        .0
        .prepare("SELECT url FROM targets ORDER BY url LIMIT ?")?
        .query_map([MAX_EXPLICIT_URLS], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let cross_page = affected_ids.iter().any(|id| requires_site(id));
    let exceeds_explicit_limit = target_count > MAX_EXPLICIT_URLS;
    let scope = if linked && (cross_page || exceeds_explicit_limit) {
        Scope::SiteCrawl
    } else {
        Scope::AffectedUrls
    };
    if scope == Scope::AffectedUrls && exceeds_explicit_limit {
        bail!(
            "Choose a URL to validate. This report has more affected URLs than one URL-list audit can check."
        );
    }
    if scope == Scope::AffectedUrls {
        affected_ids.extend(passing);
    }
    let rule_ids = affected_ids.into_iter().collect::<Vec<_>>();
    let (config, config_comparable) = replay_config(config, profile, &rule_ids);
    options.categories = definitions
        .iter()
        .filter(|rule| rule_ids.iter().any(|id| id == rule.id))
        .map(|rule| rule.category.to_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let comparable_model = crate::reports::is_weighted_scoring_report(baseline);
    let profile_comparable = comparable_model
        && profile["crawl"].is_boolean()
        && profile["measureCwv"].is_boolean()
        && profile["mobile"].is_boolean()
        && profile["simulateInteraction"].is_boolean()
        && profile["timeout"].is_number()
        && (!options.crawl || matches!(source_mode, Some("linked" | "list")))
        && (scope != Scope::SiteCrawl
            || (profile["maxPages"].is_number()
                && profile["discoverSitemaps"].is_boolean()
                && profile["discoverJavascript"].as_bool().unwrap_or(false)
                    == options.measure_cwv));
    let baseline_comparable = profile_comparable && config_comparable;
    if scope == Scope::AffectedUrls && options.crawl {
        options.max_pages = target_urls.len();
        options.seed_urls.clone_from(&target_urls);
        options.discover_sitemaps = Some(false);
    }
    options.validate()?;
    config::assert_runnable_config(&config, None, &options.categories)?;
    let reason = match (scope, cross_page) {
        (Scope::SiteCrawl, true) => {
            "This check needs relationships across pages. Validation repeats the original linked crawl scope."
        }
        (Scope::SiteCrawl, false) => {
            "The affected URLs exceed one URL-list audit. Validation repeats the original linked crawl scope."
        }
        _ => "Validation checks the URLs with recorded issues in this selection.",
    };
    let coverage_note = (scope == Scope::AffectedUrls && cross_page).then_some(
        "The original report did not collect a linked crawl. Checks requiring site relationships will be inconclusive.",
    );
    Ok(Plan {
        options,
        config,
        scope,
        target_urls,
        index,
        target_count,
        selected_url: page_url.map(str::to_owned),
        rule_ids,
        baseline_comparable,
        reason,
        coverage_note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "https://example.test/";
    const A: &str = "https://example.test/a?token=100%25&v=a%26b";
    const B: &str = "https://example.test/b";

    fn report(mode: &str, config: &Value) -> Value {
        let mut run = AuditOptions {
            crawl: mode != "single",
            max_pages: 30,
            measure_cwv: false,
            ..AuditOptions::default()
        }
        .profile();
        if mode != "single" {
            run["discoverSitemaps"] = json!(false);
            run["crawlFilters"] = json!(crate::url_filter::UrlFilterOptions::from_crawler_config(
                &config["crawler"]
            ));
        }
        json!({"url":ENTRY,"run":run,"scoringCategoryWeights":{"core":1},"coverage":{"detail":"per-page"},
          "extras":{"crawlIndex":{"scope":{"mode":mode}}}})
    }

    fn row(id: &str, url: &str, status: &str) -> Value {
        json!({"ruleId":id,"pageUrl":url,"status":status,"weight":10})
    }

    #[test]
    fn scoped_validation_uses_current_scoring_and_does_not_replay_archived_models() {
        let mut config = crate::config::default_config();
        config["_runtime"] = json!({"scoringVersion":9,"network":{"mode":"open"}});
        let rows = [row("core-title-present", ENTRY, "fail")];
        let baseline = report("single", &config);
        let plan = build(&baseline, Some("core-title-present"), None, &rows, &config).unwrap();
        assert!(plan.config.get("_runtime").is_none());
        assert!(plan.baseline_comparable);
        let mut archived = baseline;
        archived
            .as_object_mut()
            .unwrap()
            .remove("scoringCategoryWeights");
        let plan = build(&archived, Some("core-title-present"), None, &rows, &config).unwrap();
        assert!(plan.config.get("_runtime").is_none());
        assert!(!plan.baseline_comparable);
    }

    #[test]
    fn local_rule_rechecks_exact_affected_urls_with_current_probes_and_unchanged_filters() {
        let mut config = config::default_config();
        config["crawler"]["exclude"] = json!(["/archive/**"]);
        config["rules"]["override"]["technical-sitemap-exists"] = json!({"fail_ci":true});
        config["rules"]["override"]["core-title-present"] = json!({"priority":"high"});
        config["_runtime"] = json!({"network":{"mode":"open"}});
        let original = report("linked", &config);
        let mut not_measured = row("core-title-present", ENTRY, "warn");
        not_measured["weight"] = json!(0);
        let plan = build(
            &original,
            Some("core-title-present"),
            None,
            &[
                row("core-title-present", A, "fail"),
                row("core-title-present", A, "warn"),
                row("core-title-present", B, "warn"),
                row("core-title-present", ENTRY, "pass"),
                not_measured,
            ],
            &config,
        )
        .unwrap();
        assert_eq!(plan.scope, Scope::AffectedUrls);
        assert_eq!(plan.target_urls, [A, B]);
        assert_eq!(plan.options.seed_urls, [A, B]);
        assert_eq!(plan.options.max_pages, 2);
        assert_eq!(plan.options.url, ENTRY);
        assert_eq!(plan.options.discover_sitemaps, Some(false));
        assert!(plan.options.refresh);
        assert_eq!(plan.config["crawler"]["respect_robots"], true);
        assert_eq!(plan.config["crawler"]["exclude"], json!(["/archive/**"]));
        assert_eq!(
            plan.config["rules"]["enable"],
            json!(["core-title-present"])
        );
        assert_eq!(
            plan.config["rules"]["override"],
            json!({"core-title-present":{"priority":"high"}})
        );
        assert!(plan.config.get("_runtime").is_none());
        assert!(plan.baseline_comparable);
    }

    #[test]
    fn whole_page_ignores_passing_graph_rules_but_runs_local_passing_comparators() {
        let config = config::default_config();
        let original = report("linked", &config);
        let plan = build(
            &original,
            None,
            Some(A),
            &[
                row("core-title-present", A, "fail"),
                row("core-canonical-valid", A, "pass"),
                row("crawl-canonical-to-noindex", A, "pass"),
                row("links-weak-inbound", B, "warn"),
            ],
            &config,
        )
        .unwrap();
        assert_eq!(plan.scope, Scope::AffectedUrls);
        assert_eq!(
            plan.rule_ids,
            ["core-canonical-valid", "core-title-present"]
        );
        assert_eq!(plan.selected_url.as_deref(), Some(A));

        let plan = build(
            &original,
            None,
            Some(A),
            &[
                row("crawl-canonical-to-noindex", A, "fail"),
                row("core-canonical-valid", A, "pass"),
            ],
            &config,
        )
        .unwrap();
        assert_eq!(plan.scope, Scope::SiteCrawl);
        assert_eq!(plan.rule_ids, ["crawl-canonical-to-noindex"]);
        assert_eq!(plan.selected_url.as_deref(), Some(A));
        assert!(plan.baseline_comparable);

        let heading = json!({"ruleId":"core-h1-present","pageUrl":A,"status":"fail",
            "weight":0,"scoringRole":"diagnostic"});
        let explicit = build(
            &original,
            Some("core-h1-present"),
            Some(A),
            &[heading],
            &config,
        )
        .unwrap();
        assert_eq!(explicit.scope, Scope::AffectedUrls);
        assert_eq!(explicit.rule_ids, ["core-h1-present"]);
    }

    #[test]
    fn graph_rule_replays_linked_scope_and_never_widens_imported_or_single_baseline() {
        let config = config::default_config();
        let mut original = report("linked", &config);
        original["run"]["discoverSitemaps"] = json!(true);
        original["run"]["discoverJavascript"] = json!(true);
        original["run"]["measureCwv"] = json!(true);
        original["run"]["maxDuration"] = json!(25);
        let issue = [row("core-title-unique", A, "warn")];
        let plan = build(
            &original,
            Some("core-title-unique"),
            Some(A),
            &issue,
            &config,
        )
        .unwrap();
        assert_eq!(plan.scope, Scope::SiteCrawl);
        assert_eq!(plan.options.max_pages, 30);
        assert_eq!(plan.options.discover_sitemaps, Some(true));
        assert!(plan.options.measure_cwv);
        assert_eq!(plan.options.max_duration, Some(25));
        assert!(plan.options.seed_urls.is_empty());
        assert!(plan.baseline_comparable);

        let plan = build(
            &report("list", &config),
            Some("core-title-unique"),
            None,
            &issue,
            &config,
        )
        .unwrap();
        assert_eq!(plan.scope, Scope::AffectedUrls);
        assert_eq!(plan.options.seed_urls, [A]);
        assert!(plan.preview()["coverageNote"].is_string());

        let mut original = report("single", &config);
        original["run"]["measureCwv"] = json!(true);
        original["run"]["mobile"] = json!(true);
        let plan = build(
            &original,
            Some("core-title-unique"),
            None,
            &[row("core-title-unique", ENTRY, "warn")],
            &config,
        )
        .unwrap();
        assert_eq!(plan.scope, Scope::AffectedUrls);
        assert!(!plan.options.crawl);
        assert!(plan.options.mobile);
        assert!(plan.preview()["coverageNote"].is_string());
    }

    #[test]
    fn aggregate_missing_unmeasured_and_unknown_evidence_cannot_launch_a_fresh_audit() {
        let config = config::default_config();
        let mut original = report("linked", &config);
        let rule = Some("core-title-present");
        let issue = [row("core-title-present", A, "fail")];
        assert!(build(&original, rule, Some(B), &issue, &config).is_err());
        assert!(build(&original, Some("missing-rule"), None, &issue, &config).is_err());
        let fake =
            [json!({"ruleId":"core-title-present","status":"warn","samplePages":[{"pageUrl":A}]})];
        assert!(build(&original, rule, None, &fake, &config).is_err());
        original["coverage"]["detail"] = json!("aggregated");
        assert!(build(&original, rule, None, &issue, &config).is_err());
    }

    #[test]
    fn unknown_original_policy_is_rechecked_but_not_comparable() {
        let mut original = report("linked", &config::default_config());
        original["run"]["ruleOptions"]["core-description-length"]["min_length"] = json!(17);
        let issue = [row("core-description-length", A, "warn")];
        let plan = build(
            &original,
            Some("core-description-length"),
            None,
            &issue,
            &Value::Null,
        )
        .unwrap();
        assert_eq!(plan.scope, Scope::AffectedUrls);
        assert_eq!(
            plan.config["rule_options"]["core-description-length"]["min_length"],
            17
        );
        assert!(!plan.baseline_comparable);
        assert!(plan.preview()["coverageNote"].is_string());
    }
}
