//! Audit settings, validation and configuration loading.
use crate::{
    context::Context,
    engine::{rule_definition, rule_definitions},
    rules::compiled_regex,
};
use anyhow::{Result, bail};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
pub const PRESETS: &[&str] = &["default", "blog", "ecommerce", "ci"];
pub const CONFIG_FILE: &str = "sonjoo.toml";
pub const RULE_FILTER_NOTICE: &str = "a rule filter is in force, so this score is not comparable to an unfiltered audit. `compare` reports the difference rather than calling it a regression.";
pub const INIT_EXAMPLES: &str = "# Limit crawling to a section:\n# [crawler]\n# include = [\"/docs/*\"]\n#\n# Require individual checks in CI:\n# [rules.override]\n# core-title-present = { fail_ci = true }";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedConfig {
    pub config: Value,
    pub config_path: Option<PathBuf>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ValidationIssue {
    pub path: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ValidationResult {
    pub valid: bool,
    pub errors: Vec<ValidationIssue>,
    pub warnings: Vec<ValidationIssue>,
}
fn issue(
    path: impl Into<String>,
    message: impl Into<String>,
    value: Option<Value>,
) -> ValidationIssue {
    ValidationIssue {
        path: path.into(),
        message: message.into(),
        value,
    }
}
pub const DEFAULT_AUDIT_MAX_PAGES: usize = 50;
pub(crate) const DEFAULT_AUDIT_RENDER: bool = true;
pub(crate) const DEFAULT_AUDIT_DISCOVER_SITEMAPS: bool = true;

pub(crate) fn audit_render(config: &Value) -> bool {
    config["crawler"]["render"]
        .as_bool()
        .unwrap_or(DEFAULT_AUDIT_RENDER)
}

pub fn default_config() -> Value {
    json!({"project":{"name":"","domains":[]},"crawler":{"max_pages":DEFAULT_AUDIT_MAX_PAGES,"discover_sitemaps":DEFAULT_AUDIT_DISCOVER_SITEMAPS,"render":DEFAULT_AUDIT_RENDER,"delay_ms":100,"timeout_ms":30000,"concurrency":3,"per_host_concurrency":2,"per_host_delay_ms":200,"include":[],"exclude":[],"allow_query_params":[],"drop_query_prefixes":["utm_","gclid","fbclid","mc_","_ga"],"respect_robots":true,"user_agent":"","respect_crawl_delay":true,"max_retry_after_ms":120000,"max_duration_s":0},"rules":{"enable":["*"],"disable":[],"override":{}},"external_links":{"enabled":true,"cache_ttl_days":7,"timeout_ms":10000,"concurrency":5},"output":{"format":"console","path":"","save":true},"ci":{"fail_under":70,"min_coverage":0},"rule_options":{},"custom":{"search":[],"extract":[]}})
}
pub fn merge_configs(base: &Value, partial: &Value) -> Value {
    let mut out = base.clone();
    if let (Some(target), Some(source)) = (out.as_object_mut(), partial.as_object()) {
        for (k, v) in source {
            let merged = target
                .get(k)
                .filter(|old| old.is_object() && v.is_object())
                .map(|old| merge_configs(old, v))
                .unwrap_or_else(|| v.clone());
            target.insert(k.clone(), merged);
        }
    }
    out
}
pub fn preset_config(preset: &str) -> Result<Value> {
    Ok(match preset {
        "default" => json!({}),
        "blog" => {
            json!({"crawler":{"max_pages":500,"exclude":["/wp-admin/**","/wp-content/uploads/**","*.pdf"]},"rule_options":{"core-description-length":{"min_length":120,"max_length":160}}})
        }
        "ecommerce" => {
            json!({"crawler":{"max_pages":1000,"include":["/products/**","/categories/**","/collections/**"],"exclude":["/cart/**","/checkout/**","/account/**","*.pdf"],"allow_query_params":["category","sort","filter","page"]}})
        }
        "ci" => {
            json!({"crawler":{"max_pages":100,"delay_ms":0,"respect_robots":false},"external_links":{"enabled":false,"cache_ttl_days":7,"timeout_ms":10000,"concurrency":5},"output":{"format":"json","path":"reports/audit.json"}})
        }
        _ => bail!("Invalid preset: {preset}. Valid: {}", PRESETS.join(", ")),
    })
}
fn absolute(path: &Path) -> PathBuf {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            part => out.push(part.as_os_str()),
        }
    }
    out
}
pub fn find_config_file(start: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut current = absolute(start);
    while current.parent().is_some() {
        let path = current.join(CONFIG_FILE);
        if path.exists() {
            return Some(path);
        }
        if home.as_ref() == Some(&current) {
            break;
        }
        current.pop();
    }
    None
}
pub fn global_settings_path() -> PathBuf {
    crate::storage::home().join("settings.json")
}
pub fn project_settings_path(start: &Path) -> PathBuf {
    start.join(".sonjoo/settings.json")
}
pub fn parse_toml(text: &str) -> Result<Value> {
    let value: toml::Value = toml::from_str(text)?;
    Ok(serde_json::to_value(value)?)
}
pub fn parse_config_file(path: &Path) -> Result<Value> {
    fs::read_to_string(path)
        .and_then(|text| parse_toml(&text).map_err(std::io::Error::other))
        .map_err(|error| anyhow::anyhow!("Failed to parse {}: {error}", path.display()))
}
fn json_settings(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_else(|| json!({}))
}
pub fn load_config(start: &Path, cli: &Value, explicit: Option<&Path>) -> Result<LoadedConfig> {
    load_with_defaults(start, cli, explicit, default_config())
}

/// CLI reports have no implicit score requirement. Apply this before loading
/// any user settings so an explicitly configured threshold still takes effect.
pub fn load_cli_config(start: &Path, cli: &Value, explicit: Option<&Path>) -> Result<LoadedConfig> {
    let mut defaults = default_config();
    defaults["ci"]["fail_under"] = json!(0);
    load_with_defaults(start, cli, explicit, defaults)
}

fn load_with_defaults(
    start: &Path,
    cli: &Value,
    explicit: Option<&Path>,
    defaults: Value,
) -> Result<LoadedConfig> {
    let start = absolute(start);
    let mut config = merge_configs(&defaults, &json_settings(&global_settings_path()));
    let config_path = if let Some(path) = explicit {
        let resolved = absolute(&start.join(path));
        if !resolved.exists() {
            bail!("Config file not found: {}", path.display())
        }
        Some(resolved)
    } else {
        find_config_file(&start)
    };
    if let Some(path) = &config_path {
        config = merge_configs(&config, &parse_config_file(path)?)
    }
    config = merge_configs(&config, &json_settings(&project_settings_path(&start)));
    config = merge_configs(&config, cli);
    if let Some(object) = config.as_object_mut() {
        object.remove("_runtime");
        // CLI release notices are global and must not affect saved crawl identity.
        object.remove("updates");
    }
    Ok(LoadedConfig {
        config,
        config_path,
    })
}
pub fn get_value<'a>(config: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(config, |value, key| value.get(key))
}
pub fn set_value(config: &mut Value, path: &str, value: Value) -> Result<()> {
    let parts: Vec<_> = path.split('.').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || ["__proto__", "prototype", "constructor"].contains(part))
    {
        bail!("Invalid configuration path: {path}")
    }
    let mut cursor = config;
    for key in &parts[..parts.len() - 1] {
        if !cursor.is_object() {
            *cursor = json!({})
        }
        if !cursor[*key].is_object() {
            cursor[*key] = json!({})
        }
        cursor = &mut cursor[*key];
    }
    if !cursor.is_object() {
        *cursor = json!({})
    }
    cursor[*parts.last().unwrap()] = value;
    Ok(())
}
pub fn generate_toml(config: &Value) -> Result<String> {
    Ok(toml::to_string_pretty(config)?)
}
pub fn write_config_file(path: &Path, config: &Value) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?
    }
    fs::write(
        path,
        format!("{}\n\n{INIT_EXAMPLES}", generate_toml(config)?.trim_end()),
    )?;
    Ok(())
}
pub fn write_settings_file(path: &Path, settings: &Value) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?
    }
    fs::write(path, serde_json::to_string_pretty(settings)?)?;
    Ok(())
}
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<_> = a.encode_utf16().collect();
    let b: Vec<_> = b.encode_utf16().collect();
    let mut previous: Vec<_> = (0..=b.len()).collect();
    for (i, a) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, b) in b.iter().enumerate() {
            current.push(
                (current[j] + 1)
                    .min(previous[j + 1] + 1)
                    .min(previous[j] + usize::from(a != b)),
            );
        }
        previous = current;
    }
    previous[b.len()]
}
pub fn suggest_closest(input: &str, candidates: &[String], limit: usize) -> Vec<String> {
    let needle = input.to_lowercase();
    let budget = needle.encode_utf16().count().div_ceil(6).max(2) as f64;
    let mut scored: Vec<_> = candidates
        .iter()
        .filter_map(|candidate| {
            let lower = candidate.to_lowercase();
            let distance = if lower.contains(&needle) || needle.contains(&lower) {
                0.5
            } else {
                edit_distance(&needle, &lower) as f64
            };
            (distance <= budget).then_some((distance, candidate))
        })
        .collect();
    scored.sort_by(|left, right| left.0.total_cmp(&right.0).then_with(|| left.1.cmp(right.1)));
    let Some((best, _)) = scored.first() else {
        return vec![];
    };
    let best = *best;
    scored
        .into_iter()
        .filter(|(distance, _)| *distance <= best + 1.)
        .take(limit)
        .map(|(_, candidate)| candidate.clone())
        .collect()
}
pub fn did_you_mean(input: &str, candidates: &[String]) -> String {
    let close = suggest_closest(input, candidates, 3);
    if close.is_empty() {
        return String::new();
    }
    let quoted: Vec<_> = close
        .iter()
        .map(|candidate| format!("\"{candidate}\""))
        .collect();
    let list = if quoted.len() == 1 {
        quoted[0].clone()
    } else {
        format!(
            "{} or {}",
            quoted[..quoted.len() - 1].join(", "),
            quoted.last().unwrap()
        )
    };
    format!(" Did you mean {list}?")
}
fn names(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).into()).collect()
}
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
pub fn selects_rule_subset(rules: &Value) -> bool {
    let length = |value: &Value| {
        value
            .as_array()
            .map(Vec::len)
            .or_else(|| value.as_str().map(|text| text.encode_utf16().count()))
            .unwrap_or_else(|| value.get("length").and_then(Value::as_u64).unwrap_or(0) as usize)
    };
    let enable = &rules["enable"];
    let n = length(enable);
    let wildcard = n == 1 && (enable.get(0).is_some_and(|value| value == "*") || enable == "*");
    (n > 0 && !wildcard) || length(&rules["disable"]) > 0
}
fn validate_array(config: &Value, path: &str, errors: &mut Vec<ValidationIssue>) {
    if let Some(value) = get_value(config, path) {
        if let Some(items) = value.as_array() {
            for (index, item) in items.iter().enumerate() {
                if !item.is_string() {
                    errors.push(issue(
                        format!("{path}[{index}]"),
                        format!("{path}[{index}] must be a string"),
                        Some(item.clone()),
                    ));
                }
            }
        } else {
            errors.push(issue(
                path,
                format!("{path} must be an array"),
                Some(value.clone()),
            ));
        }
    }
}
fn validate_type(
    config: &Value,
    path: &str,
    kind: &str,
    message: Option<&str>,
    errors: &mut Vec<ValidationIssue>,
) {
    if let Some(value) = get_value(config, path) {
        let valid = match kind {
            "boolean" => value.is_boolean(),
            "string" => value.is_string(),
            _ => false,
        };
        if !valid {
            errors.push(issue(
                path,
                message
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{path} must be a {kind}")),
                Some(value.clone()),
            ));
        }
    }
}
pub(crate) fn audit_page_budget(config: &Value) -> Result<usize> {
    let Some(value) = get_value(config, "crawler.max_pages") else {
        return Ok(DEFAULT_AUDIT_MAX_PAGES);
    };
    page_budget(value)
}

/// JSON numbers can arrive as integers or integral floats. Never round a request.
pub(crate) fn page_budget(value: &Value) -> Result<usize> {
    let count = if let Some(n) = value.as_u64() {
        usize::try_from(n).ok()
    } else {
        let n = value
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("crawler.max_pages must be a number"))?;
        anyhow::ensure!(n.fract() == 0., "crawler.max_pages must be an integer");
        (n >= 1. && n < 2_f64.powi(usize::BITS as i32)).then_some(n as usize)
    };
    count.filter(|&n| n > 0).ok_or_else(|| {
        anyhow::anyhow!("crawler.max_pages must be at least 1 and fit in a page count")
    })
}

pub(crate) fn crawl_memory_budget(config: &Value) -> Result<u64> {
    let Some(value) = get_value(config, "crawler.memory_budget_bytes") else {
        return Ok(crate::resource::AUTOMATIC);
    };
    let min = crate::resource::MIN_BYTES;
    value
        .as_u64()
        .filter(|value| *value >= min && usize::try_from(*value).is_ok())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "crawler.memory_budget_bytes must be an integer of at least {min} bytes that fits this platform"
            )
        })
}

pub fn validate_config(config: &Value, unknown_rule_option_ids_warning: bool) -> ValidationResult {
    let mut errors = crate::custom::custom_config_problems(&config["custom"]);
    let mut warnings = vec![];
    if let Err(error) = crate::crawler::robots_store::Simulation::configured(&config["crawler"]) {
        errors.push(issue("crawler.robots_simulation", error.to_string(), None));
    }
    if let Err(error) =
        crate::url_filter::UrlFilterOptions::from_crawler_config(&config["crawler"]).link_rules()
    {
        errors.push(issue(
            "crawler.exclude_link_selectors",
            error.to_string(),
            None,
        ));
    }
    for item in config["crawler"]["comparison_agents"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(name) = item.as_str()
            && crate::crawler::diagnostics::crawler_agents()
                .get(name)
                .is_none()
        {
            errors.push(issue(
                "crawler.comparison_agents",
                format!("Unknown comparison profile: {name}"),
                None,
            ));
        }
    }
    if let Err(error) = crate::network_profile::validate(&config["crawler"]) {
        errors.push(issue("crawler.network_profile", error.to_string(), None));
    }
    if let Err(error) = crate::browser::RenderingProfile::from_config(config) {
        errors.push(issue(
            "crawler.rendering",
            format!("Invalid crawler.rendering: {error}"),
            None,
        ));
    }
    if let Some(depth) = get_value(config, "crawler.max_depth").filter(|depth| !depth.is_null()) {
        let maximum = crate::crawler::MAX_CRAWL_DEPTH;
        if depth.as_u64().is_none_or(|depth| depth > maximum as u64) {
            errors.push(issue(
                "crawler.max_depth",
                format!("crawler.max_depth must be an integer between 0 and {maximum}"),
                Some(depth.clone()),
            ));
        }
    }
    if let Some(value) = get_value(config, "crawler.max_pages") {
        match audit_page_budget(config) {
            Err(error) => errors.push(issue(
                "crawler.max_pages",
                error.to_string(),
                Some(value.clone()),
            )),
            Ok(_) if value.as_f64().is_some_and(|number| number > 5000.) => warnings.push(issue(
                "crawler.max_pages",
                "crawler.max_pages is high (>5000), may cause performance issues",
                Some(value.clone()),
            )),
            Ok(_) => {}
        }
    }
    if let Err(error) = crawl_memory_budget(config) {
        errors.push(issue(
            "crawler.memory_budget_bytes",
            error.to_string(),
            get_value(config, "crawler.memory_budget_bytes").cloned(),
        ));
    }
    for (path, min, max, warn_above) in [
        ("crawler.concurrency", 1., 20., Some(10.)),
        ("crawler.per_host_concurrency", 1., 5., None),
        ("crawler.per_host_delay_ms", 0., 60000., None),
        ("crawler.timeout_ms", 1000., 300000., None),
        ("crawler.delay_ms", 0., 60000., None),
        ("external_links.cache_ttl_days", 0., 365., None),
        ("external_links.timeout_ms", 1000., 60000., None),
        ("external_links.concurrency", 1., 20., None),
        ("ci.fail_under", 0., 100., None),
        ("ci.min_coverage", 0., 100., None),
        ("crawler.max_retry_after_ms", 0., 600000., None),
        ("crawler.max_duration_s", 0., 86400., None),
    ] {
        if let Some(value) = get_value(config, path) {
            if let Some(number) = value.as_f64() {
                if number < min || number > max {
                    errors.push(issue(
                        path,
                        format!("{path} must be between {min} and {max}"),
                        Some(value.clone()),
                    ));
                } else if let Some(above) = warn_above
                    && number > above
                {
                    warnings.push(issue(
                        path,
                        format!("{path} is high (>{above}), may cause performance issues"),
                        Some(value.clone()),
                    ));
                }
            } else {
                errors.push(issue(
                    path,
                    format!("{path} must be a number"),
                    Some(value.clone()),
                ));
            }
        }
    }
    for path in [
        "crawler.include",
        "crawler.exclude",
        "crawler.comparison_agents",
        "crawler.missing_route_prefixes",
        "crawler.exclude_link_selectors",
        "crawler.allow_query_params",
        "crawler.drop_query_prefixes",
        "rules.enable",
        "rules.disable",
    ] {
        validate_array(config, path, &mut errors)
    }
    for path in [
        "crawler.respect_robots",
        "crawler.record_text",
        "crawler.discover_sitemaps",
        "crawler.render",
        "crawler.compare_crawler_responses",
        "crawler.check_slash_variants",
        "crawler.respect_crawl_delay",
        "external_links.enabled",
    ] {
        validate_type(config, path, "boolean", None, &mut errors)
    }
    if let Some(value) = get_value(config, "output.format") {
        let formats = ["console", "text", "json", "html", "markdown", "llm"];
        if let Some(format) = value.as_str() {
            if !formats.contains(&format) {
                errors.push(issue(
                    "output.format",
                    format!("output.format must be one of: {}", formats.join(", ")),
                    Some(value.clone()),
                ));
            }
        } else {
            errors.push(issue(
                "output.format",
                "output.format must be a string",
                Some(value.clone()),
            ));
        }
    }
    validate_type(
        config,
        "output.save",
        "boolean",
        Some("output.save must be true or false"),
        &mut errors,
    );
    for path in ["output.path", "project.name", "crawler.user_agent"] {
        validate_type(config, path, "string", None, &mut errors)
    }
    if let Some(value) = get_value(config, "project.domains") {
        if let Some(domains) = value.as_array() {
            let pattern=Regex::new(r"^[a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?(\.[a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?)*$").unwrap();
            for (index, domain) in domains.iter().enumerate() {
                let path = format!("project.domains[{index}]");
                if let Some(domain) = domain.as_str() {
                    if !pattern.is_match(domain) {
                        warnings.push(issue(
                            &path,
                            format!("{path} may not be a valid domain name"),
                            Some(json!(domain)),
                        ));
                    }
                } else {
                    errors.push(issue(
                        &path,
                        format!("{path} must be a string"),
                        Some(domain.clone()),
                    ));
                }
            }
        } else {
            errors.push(issue(
                "project.domains",
                "project.domains must be an array",
                Some(value.clone()),
            ));
        }
    }
    if let Some(value) = config.get("rule_options")
        && !value.is_object()
    {
        errors.push(issue(
            "rule_options",
            "rule_options must be an object",
            Some(value.clone()),
        ));
    }
    if selects_rule_subset(&config["rules"]) {
        warnings.push(issue(
            "rules",
            RULE_FILTER_NOTICE,
            config.get("rules").cloned(),
        ));
    }
    let ids = std::cell::LazyCell::new(|| {
        rule_definitions()
            .iter()
            .map(|rule| rule.id.to_owned())
            .collect::<Vec<_>>()
    });
    if let Some(value) = get_value(config, "rules.override") {
        if let Some(overrides) = value.as_object() {
            for (id, entry) in overrides {
                let path = format!("rules.override.\"{id}\"");
                if rule_definition(id).is_none() {
                    errors.push(issue(
                        path,
                        format!(
                            "unknown rule id \"{id}\".{} Run `sonjoo explain --list` for every id.",
                            did_you_mean(id, &ids)
                        ),
                        None,
                    ));
                    continue;
                }
                let Some(entry) = entry.as_object() else {
                    errors.push(issue(&path,format!("{path} must be a table such as {{ priority = \"low\" }} or {{ fail_ci = true }}"),Some(entry.clone())));
                    continue;
                };
                for (key, setting) in entry {
                    if !["priority", "classification", "fail_ci"].contains(&key.as_str()) {
                        errors.push(issue(
                            format!("{path}.{key}"),
                            format!(
                                "unknown override key \"{key}\".{} Valid keys: priority, classification, fail_ci",
                                did_you_mean(key, &names(&["priority", "classification", "fail_ci"]))
                            ),
                            None,
                        ));
                        continue;
                    }
                    if key == "classification"
                        && !matches!(
                            setting.as_str(),
                            Some("default" | "issue" | "warning" | "opportunity")
                        )
                    {
                        errors.push(issue(
                            format!("{path}.classification"),
                            "classification must be one of: default, issue, warning, opportunity",
                            Some(setting.clone()),
                        ));
                    }
                    if key == "priority"
                        && !setting.as_str().is_some_and(|value| {
                            ["high", "normal", "low", "ignore"].contains(&value)
                        })
                    {
                        errors.push(issue(
                            format!("{path}.priority"),
                            "priority must be one of: high, normal, low, ignore",
                            Some(setting.clone()),
                        ));
                    }
                    if key == "fail_ci" && !setting.is_boolean() {
                        errors.push(issue(
                            format!("{path}.fail_ci"),
                            "fail_ci must be true or false",
                            Some(setting.clone()),
                        ));
                    } else if key == "fail_ci"
                        && setting == true
                        && id == crate::rules::security_txt::ID
                    {
                        errors.push(issue(
                            format!("{path}.fail_ci"),
                            "security.txt is evidence-only and cannot be required as an audit gate",
                            Some(setting.clone()),
                        ));
                    }
                }
            }
        } else {
            errors.push(issue(
                "rules.override",
                "rules.override must be a table of rule ids",
                Some(value.clone()),
            ));
        }
    }
    if let Some(ci) = config["ci"].as_object() {
        for key in ci.keys() {
            if !["fail_under", "min_coverage"].contains(&key.as_str()) {
                errors.push(issue(
                    format!("ci.{key}"),
                    format!(
                        "unknown key \"{key}\".{} Valid keys: fail_under, min_coverage",
                        did_you_mean(key, &names(&["fail_under", "min_coverage"]))
                    ),
                    None,
                ));
            }
        }
    }
    if let Some(options) = config["rule_options"].as_object() {
        for (id, entry) in options {
            let path = format!("rule_options.\"{id}\"");
            let Some(rule) = rule_definition(id) else {
                let message = if id == "meta-tags/description-length" {
                    format!(
                        "\"{id}\" is now \"core-description-length\"; this entry is ignored until it uses the new id."
                    )
                } else {
                    format!(
                        "unknown rule id \"{id}\"; this entry is ignored.{}",
                        did_you_mean(id, &ids)
                    )
                };
                let problem = issue(path, message, None);
                if unknown_rule_option_ids_warning {
                    warnings.push(problem)
                } else {
                    errors.push(problem)
                }
                continue;
            };
            let Some(entry) = entry.as_object() else {
                errors.push(issue(
                    &path,
                    format!("{path} must be a table of option values"),
                    Some(entry.clone()),
                ));
                continue;
            };
            let specs = rule.options.as_ref();
            let keys: Vec<_> = specs
                .map(|specs| specs.keys().cloned().collect())
                .unwrap_or_default();
            for (key, value) in entry {
                let Some(spec) = specs.and_then(|specs| specs.get(key)) else {
                    let available = if keys.is_empty() {
                        " It reads no options.".into()
                    } else {
                        format!(
                            " It reads: {}.",
                            specs
                                .into_iter()
                                .flatten()
                                .map(|(key, spec)| describe_option(key, spec))
                                .collect::<Vec<_>>()
                                .join("; ")
                        )
                    };
                    errors.push(issue(
                        format!("{path}.{key}"),
                        format!(
                            "{id} has no option \"{key}\".{}{available}",
                            did_you_mean(key, &keys)
                        ),
                        None,
                    ));
                    continue;
                };
                if let Some(problem) = check_rule_option_value(spec, value) {
                    errors.push(issue(
                        format!("{path}.{key}"),
                        format!("{} {problem}", describe_option(key, spec)),
                        Some(value.clone()),
                    ));
                }
            }
        }
    }
    ValidationResult {
        valid: errors.is_empty(),
        errors,
        warnings,
    }
}
pub fn check_rule_option_value(spec: &Value, value: &Value) -> Option<String> {
    match spec["type"].as_str().unwrap_or("") {
        "number" => {
            let Some(number) = value.as_f64().filter(|number| number.is_finite()) else {
                return Some("must be a number".into());
            };
            if let Some(min) = spec["min"].as_f64()
                && number < min
            {
                return Some(format!("must be at least {min}"));
            }
            if let Some(max) = spec["max"].as_f64()
                && number > max
            {
                return Some(format!("must be at most {max}"));
            }
            None
        }
        "string" => (!value.is_string()).then(|| "must be a string".into()),
        "boolean" => (!value.is_boolean()).then(|| "must be true or false".into()),
        "string[]" => (!value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)))
        .then(|| "must be a list of strings".into()),
        _ => None,
    }
}
fn describe_option(key: &str, spec: &Value) -> String {
    let range = if spec.get("min").is_some() || spec.get("max").is_some() {
        format!(
            ", {} to {}",
            spec.get("min")
                .map(Value::to_string)
                .unwrap_or("-inf".into()),
            spec.get("max")
                .map(Value::to_string)
                .unwrap_or("inf".into())
        )
    } else {
        String::new()
    };
    format!(
        "{key} ({}, default {}{range})",
        spec["type"].as_str().unwrap_or(""),
        spec["default"]
    )
}
pub fn format_validation_result(result: &ValidationResult) -> String {
    if result.valid && result.warnings.is_empty() {
        return "Configuration is valid.".into();
    }
    let mut sections = vec![];
    for (label, issues) in [("Errors", &result.errors), ("Warnings", &result.warnings)] {
        if issues.is_empty() {
            continue;
        }
        let mut rows = vec![format!("{label} ({}):", issues.len())];
        for issue in issues {
            rows.push(format!("  - {}: {}", issue.path, issue.message));
            if let Some(value) = &issue.value {
                rows.push(format!("    Value: {value}"));
            }
        }
        sections.push(rows.join("\n"));
    }
    sections.join("\n\n")
}
pub fn matches_pattern(rule_id: &str, pattern: &str) -> bool {
    let escaped = regex::escape(pattern)
        .replace(r"\*", ".*")
        .replace(r"\?", "?");
    Regex::new(&format!("^{escaped}$")).is_ok_and(|regex| regex.is_match(rule_id))
}
pub fn is_rule_enabled(rule_id: &str, enable: &[String], disable: &[String]) -> bool {
    !disable
        .iter()
        .any(|pattern| matches_pattern(rule_id, pattern))
        && (enable.is_empty()
            || enable
                .iter()
                .any(|pattern| matches_pattern(rule_id, pattern)))
}
pub fn gated_rule_ids(overrides: &Value) -> Vec<String> {
    let mut ids: Vec<_> = overrides
        .as_object()
        .map(|overrides| {
            overrides
                .iter()
                .filter(|(id, entry)| {
                    id.as_str() != crate::rules::security_txt::ID && entry["fail_ci"] == true
                })
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids
}
pub fn check_run_config(config: &Value, categories: &[String]) -> ValidationResult {
    let mut result = validate_config(config, true);
    let enable = strings(&config["rules"]["enable"]);
    let disable = strings(&config["rules"]["disable"]);
    for id in gated_rule_ids(&config["rules"]["override"]) {
        let Some(rule) = rule_definition(&id) else {
            continue;
        };
        if !is_rule_enabled(&id, &enable, &disable) {
            result.errors.push(issue("",format!("fail_ci rule {id} is turned off by [rules] enable/disable, so its gate can never run"),None));
        } else if !categories.is_empty() && !categories.iter().any(|id| id == rule.category) {
            result.errors.push(issue("",format!("fail_ci rule {id} is in category \"{}\", which --categories leaves out, so its gate can never run",rule.category),None));
        }
    }
    result.valid = result.errors.is_empty();
    result
}
pub fn assert_runnable_config(
    config: &Value,
    path: Option<&Path>,
    categories: &[String],
) -> Result<Vec<String>> {
    let result = check_run_config(config, categories);
    if let Some(first) = result.errors.first() {
        let where_ = path
            .map(|path| format!(" ({})", path.display()))
            .unwrap_or_default();
        let more = if result.errors.len() > 1 {
            format!(" (and {} more)", result.errors.len() - 1)
        } else {
            String::new()
        };
        let rest = result
            .errors
            .iter()
            .skip(1)
            .map(|issue| format!("- {}: {}", issue.path, issue.message))
            .chain(std::iter::once(
                "Run `sonjoo config validate` to check the config without auditing.".into(),
            ))
            .collect::<Vec<_>>()
            .join("\n");
        bail!(
            "Invalid configuration{where_}: {}: {}{more}\n{rest}",
            first.path,
            first.message
        )
    }
    Ok(result
        .warnings
        .iter()
        .filter(|issue| issue.path.starts_with("rule_options"))
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect())
}
pub fn read_rule_options(context: &Context, id: &str) -> Value {
    effective_rule_options(&context.rule_options, id)
}
pub fn effective_rule_options(options: &Value, id: &str) -> Value {
    let Some(rule) = rule_definition(id) else {
        return json!({});
    };
    let mut result = json!({});
    if let Some(specs) = &rule.options {
        for (key, spec) in specs {
            result[key] = options[id]
                .get(key)
                .filter(|value| check_rule_option_value(spec, value).is_none())
                .unwrap_or(&spec["default"])
                .clone();
        }
    }
    result
}
/// Index the comparable metadata once for every rule and effective crawl policy.
pub(crate) fn matching_crawl_urls(
    context: &Context,
    rule_id: &str,
    value: &str,
    mode: crate::peers::Comparison,
    extract: impl Fn(&Value) -> Option<String>,
) -> crate::peers::Matches {
    use crate::peers::Comparison;
    let field = if let Comparison::Social(key) = mode {
        key
    } else {
        ""
    };
    let key = format!(
        "comparisons:{rule_id}:{field}:{}:{:?}:{:?}",
        read_rule_options(context, rule_id),
        context.robots_txt,
        context.url_filter_options,
    );
    let comparable = |page: &Value| {
        if page_eligibility(context, page, rule_id).is_some() {
            return None;
        }
        extract(page)
    };
    if let Some(index) = &context.peers {
        return index
            .capture(index.matching(&key, value, comparable, context.url.as_str(), mode))
            .unwrap_or_default();
    }
    // Standalone rule callers can supply their own records without a crawl.
    let mut matches: Vec<_> = context
        .site_pages
        .iter()
        .filter(|page| comparable(page).as_deref() == Some(value))
        .filter_map(|page| page["url"].as_str().map(str::to_owned))
        .collect();
    let own = mode.identity(context.url.as_str());
    matches.retain(|url| mode.identity(url) != own);
    if !matches!(mode, Comparison::Social(_)) {
        matches.sort_unstable();
    }
    let count = matches.len();
    if let Some(n) = mode.limit() {
        matches.truncate(n);
    }
    crate::peers::Matches {
        count,
        urls: matches,
        list: None,
    }
}

pub fn page_eligibility(context: &Context, page: &Value, rule_id: &str) -> Option<String> {
    let url = page["url"].as_str()?;
    let status = page["statusCode"].as_u64().unwrap_or(200);
    if status == 0 || page["rateLimited"] == true {
        return Some("the page could not be fetched".into());
    }
    if !(200..300).contains(&status) {
        return Some(format!("the page returned HTTP {status}"));
    }
    let options = read_rule_options(context, rule_id);
    let mut document = context
        .peer_html(page)
        .unwrap_or_default()
        .into_context(url);
    if let Some(headers) = page["headers"].as_object() {
        document.headers = headers
            .iter()
            .filter_map(|(key, value)| {
                value
                    .as_str()
                    .map(|value| (key.to_lowercase(), value.to_owned()))
            })
            .collect();
    }
    if options["include_non_indexable"] != true {
        if page["noindex"] == true
            || crate::engine::google_directives(&document)
                .iter()
                .any(|directive| directive == "noindex" || directive == "none")
        {
            return Some("noindex".into());
        }
        if page["disallowed"] == true
            || !crate::engine::robots_allowed(
                context.robots_txt.as_deref().unwrap_or(""),
                &document.url,
                crate::AUDIT_USER_AGENT,
            )
        {
            return Some("blocked by robots.txt".into());
        }
        let canonical = page["canonical"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| {
                document
                    .attr("link[rel=canonical]", "href")
                    .and_then(|href| document.resolve(&href))
                    .map(|url| url.to_string())
            })
            .or_else(|| {
                let expression = compiled_regex(r#"(?i)<([^>]*)>\s*;\s*rel\s*=\s*"?([^";]+)"?"#);

                expression
                    .captures_iter(document.header("link").unwrap_or(""))
                    .find(|captures| {
                        captures[2]
                            .to_lowercase()
                            .split_whitespace()
                            .any(|rel| rel == "canonical")
                    })
                    .and_then(|captures| document.resolve(&captures[1]))
                    .map(|url| url.to_string())
            });
        if let Some(canonical) = canonical
            && context.normalize_site_url(&canonical) != context.normalize_site_url(url)
        {
            return Some(format!("canonicalised to {canonical}"));
        }
    }
    if options["include_paginated"] != true
        && (page["isPaginated"] == true
            || compiled_regex(r"(?i)[?&](page|p|pg|paged)=\d+|/page/\d+/?$").is_match(url)
            || document.count("link[rel=prev]") > 0)
    {
        return Some("a later page of a paginated series".into());
    }
    None
}
pub fn apply_rule_overrides(result: &mut Value, overrides: &Value) {
    if let Some(categories) = result["categoryResults"].as_array_mut() {
        for category in categories {
            if let Some(rows) = category["results"].as_array_mut() {
                for row in rows {
                    apply_rule_override(row, overrides);
                }
            }
        }
    }
}
pub(crate) fn apply_rule_override(row: &mut Value, overrides: &Value) {
    let entry = row["ruleId"]
        .as_str()
        .and_then(|id| overrides.get(id))
        .unwrap_or(&Value::Null);
    let classification = entry["classification"]
        .as_str()
        .filter(|s| matches!(*s, "issue" | "warning" | "opportunity"));
    if row["advisory"] != true
        && row["scoringRole"]
            .as_str()
            .is_none_or(|role| matches!(role, "measured" | "diagnostic"))
        && let Some(default) = match row["status"].as_str() {
            Some("fail") => Some("issue"),
            Some("warn") => Some("warning"),
            _ => None,
        }
    {
        row["classification"] = json!(classification.unwrap_or(default));
    }
    let priority = entry["priority"].as_str().filter(|value| !value.is_empty());
    let fail_ci = entry["fail_ci"] == true;
    if priority.is_some() || fail_ci || classification.is_some() {
        let mut mark = serde_json::Map::new();
        if let Some(value) = classification {
            mark.insert("classification".into(), json!(value));
        }
        if let Some(priority) = priority {
            mark.insert("priority".into(), json!(priority));
        }
        if fail_ci {
            mark.insert("failCi".into(), json!(true));
        }
        row["overridden"] = Value::Object(mark);
    }
}
fn js_number(value: f64) -> Value {
    if value.fract() == 0. && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        json!(value as i64)
    } else {
        json!(value)
    }
}
pub fn result_gate(
    result: &Value,
    config: &Value,
    fail_under: Option<f64>,
    min_coverage: Option<f64>,
) -> Value {
    let mut findings = GateFindings::new(config);
    let mut pages = BTreeMap::<&str, serde_json::Map<String, Value>>::new();
    if !findings.rules.is_empty() {
        let rows = result["categoryResults"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|category| category["results"].as_array().into_iter().flatten());
        for row in rows {
            if let Some((rule, page)) = findings.record(row) {
                pages
                    .entry(rule)
                    .or_default()
                    .insert(page.to_owned(), Value::Null);
            }
        }
    }
    findings.finish(result, config, fail_under, min_coverage, |rule| {
        Value::Array(
            pages
                .remove(rule)
                .unwrap_or_default()
                .into_iter()
                .map(|(k, _)| Value::String(k))
                .collect(),
        )
    })
}

#[derive(Default)]
struct GatedRule {
    first_message: Option<Value>,
    blind_message: Option<Value>,
    has_measured_or_reason: bool,
    has_failure: bool,
}

pub(crate) struct GateFindings {
    rules: BTreeMap<String, GatedRule>,
}

impl GateFindings {
    pub(crate) fn new(config: &Value) -> Self {
        Self {
            rules: gated_rule_ids(&config["rules"]["override"])
                .into_iter()
                .map(|id| (id, GatedRule::default()))
                .collect(),
        }
    }

    pub(crate) fn record<'a>(&mut self, row: &'a Value) -> Option<(&'a str, &'a str)> {
        let id = row["ruleId"].as_str()?;
        let rule = self.rules.get_mut(id)?;
        rule.first_message
            .get_or_insert_with(|| row["message"].clone());
        let out_of_scope = row["scoringRole"] == "not-applicable";
        let unresolved_attribution = row["ruleId"] == "js-console-errors"
            && row["details"]["attribution"] == "unresolved-with-resource-blocking";
        let unmeasured = row["status"] == "not-measured"
            || out_of_scope
            || unresolved_attribution
            || (row.get("scoringRole").is_none()
                && row["advisory"] != true
                && row["weight"].as_f64() == Some(0.));
        let reason = row["reason"]
            .as_str()
            .or(out_of_scope.then_some("not-applicable"))
            .or(unresolved_attribution.then_some("could-not-verify"));
        rule.has_measured_or_reason |= !unmeasured || reason.is_some();
        if unmeasured
            && rule.blind_message.is_none()
            && reason.is_some_and(|reason| reason != "not-applicable" && reason != "not-compared")
        {
            rule.blind_message = Some(row["message"].clone());
        }
        if !unmeasured && row["status"] == "fail" {
            rule.has_failure = true;
            let page = row["details"]
                .get("pageUrl")
                .filter(|value| !value.is_null())
                .or_else(|| row["details"].get("url"))
                .and_then(Value::as_str);
            return page.map(|url| (id, url));
        }
        None
    }

    pub(crate) fn finish(
        &self,
        result: &Value,
        config: &Value,
        fail_under: Option<f64>,
        min_coverage: Option<f64>,
        mut pages: impl FnMut(&str) -> Value,
    ) -> Value {
        let mut failed = Vec::new();
        let mut unevaluated = Vec::new();
        for (id, rule) in &self.rules {
            if rule.has_failure {
                failed.push(json!({"ruleId":id,"pages":pages(id)}));
            } else if let Some(message) = &rule.blind_message {
                unevaluated.push(json!({"ruleId":id,"reason":message}));
            } else if rule.first_message.is_none() {
                unevaluated.push(json!({"ruleId":id,"reason":"the rule did not run"}));
            } else if !rule.has_measured_or_reason {
                unevaluated.push(json!({"ruleId":id,"reason":rule.first_message}));
            }
        }
        finish_result_gate(
            result,
            config,
            fail_under,
            min_coverage,
            failed,
            unevaluated,
        )
    }
}

fn finish_result_gate(
    result: &Value,
    config: &Value,
    fail_under: Option<f64>,
    min_coverage: Option<f64>,
    failed: Vec<Value>,
    unevaluated: Vec<Value>,
) -> Value {
    let active_model = result["run"]["scoringVersion"] == crate::engine::SCORING_VERSION;
    let state = &result["scoreReliability"]["state"];
    let provisional = state == "incomplete";
    let score = if active_model {
        result["overallScoreExact"]
            .as_f64()
            .filter(|score| state == "measured" && (0. ..=100.).contains(score))
    } else {
        result["overallScore"].as_f64().filter(|_| !provisional)
    };
    let fail_under =
        fail_under.unwrap_or_else(|| config["ci"]["fail_under"].as_f64().unwrap_or(70.));
    let missing_required_score = score.is_none()
        && fail_under > 0.
        && (active_model || result["run"]["scoringRulesSelected"] == true);
    let min_coverage =
        min_coverage.unwrap_or_else(|| config["ci"]["min_coverage"].as_f64().unwrap_or(0.));
    let mut coverage_gate = None;
    let attempted = result["coverage"]["attempted"].as_u64().unwrap_or(0);
    if min_coverage > 0.
        && attempted > 0
        && let Some(measured) = result["coverage"]["measured"].as_u64()
    {
        let percent = (measured as f64 / attempted as f64 * 100.).floor();
        coverage_gate = Some(
            json!({"minCoverage":js_number(min_coverage),"measured":measured,"attempted":attempted,"percent":js_number(percent),"passed":percent>=min_coverage}),
        );
    }
    let failed_custom:Vec<_>=result["extras"]["custom"]["searches"].as_array().into_iter().flatten().filter(|search|crate::custom::js_truthy(&search["failCi"])&&(search["failing"].as_u64().unwrap_or(0)>0||search["checked"].as_u64().unwrap_or(0)==0||search["stopped"].as_u64().unwrap_or(0)>0)).map(|search|json!({"name":search["name"],"failing":search["failing"],"checked":search["checked"],"stopped":search["stopped"]})).collect();
    let exit = usize::from(
        score.is_some_and(|score| score < fail_under)
            || missing_required_score
            || !failed.is_empty()
            || !unevaluated.is_empty()
            || coverage_gate
                .as_ref()
                .is_some_and(|gate| gate["passed"] == false)
            || !failed_custom.is_empty(),
    );
    let mut gate = json!({"failUnder":js_number(fail_under),"score":score.map(js_number),"failedCiRules":failed,"unevaluated":unevaluated,"exitCode":exit});
    if fail_under == 0. || score.is_none() {
        gate["scoreGateApplied"] = json!(false);
    }
    if let Some(coverage) = coverage_gate {
        gate["coverage"] = coverage
    }
    if !failed_custom.is_empty() {
        gate["failedCustomSearches"] = json!(failed_custom)
    }
    if exit == 1 {
        let mut parts = vec![];
        for row in failed {
            let count = row["pages"].as_array().map_or_else(
                || row["pages"].as_u64().unwrap_or(0),
                |items| items.len() as u64,
            );
            let where_ = if count > 1 {
                format!(" on {count} pages")
            } else {
                String::new()
            };
            parts.push(format!(
                "{} failed{where_} (fail_ci)",
                row["ruleId"].as_str().unwrap_or("")
            ));
        }
        for row in unevaluated {
            parts.push(format!(
                "fail_ci rule {} was not measured ({}); fix what stopped it or drop fail_ci",
                row["ruleId"].as_str().unwrap_or(""),
                row["reason"].as_str().unwrap_or("")
            ));
        }
        for search in failed_custom {
            let name = search["name"].as_str().unwrap_or("");
            let failing = search["failing"].as_u64().unwrap_or(0);
            let stopped = search["stopped"].as_u64().unwrap_or(0);
            if failing > 0 {
                parts.push(format!(
                    "custom search \"{name}\" failed on {failing} page{} (fail_ci)",
                    if failing == 1 { "" } else { "s" }
                ));
            } else if stopped > 0 {
                parts.push(format!("custom search \"{name}\" was stopped by the regex time limit on {stopped} page{} (fail_ci)",if stopped==1{""}else{"s"}));
            } else {
                parts.push(format!(
                    "custom search \"{name}\" checked 0 pages (fail_ci); check its scope"
                ));
            }
        }
        if gate["coverage"]["passed"] == false {
            parts.push(format!(
                "measured {} of {} pages; min-coverage {min_coverage}",
                gate["coverage"]["measured"], gate["coverage"]["attempted"]
            ));
        }
        if let Some(score) = score.filter(|_| fail_under > 0.) {
            parts.push(if score < fail_under {
                format!("score {score} is below fail-under {fail_under}")
            } else {
                format!("score {score} passed fail-under {fail_under}")
            });
        } else if missing_required_score && provisional {
            parts.push(format!(
                "incomplete evidence leaves the score provisional, so fail-under {fail_under} could not be evaluated"
            ));
        } else if missing_required_score {
            parts.push(format!(
                "no selected scoring rule was measured, so fail-under {fail_under} could not be evaluated"
            ));
        }
        gate["reason"] = json!(parts.join("; "));
    }
    gate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabling_the_score_gate_keeps_the_coverage_requirement() {
        let report = json!({
            "run":{"scoringVersion":crate::engine::SCORING_VERSION},
            "overallScoreExact":42, "scoreReliability":{"state":"measured"},
            "coverage":{"measured":2,"attempted":3}
        });
        let gate = result_gate(&report, &default_config(), Some(0.), Some(90.));
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["scoreGateApplied"], false);
        assert_eq!(gate["reason"], "measured 2 of 3 pages; min-coverage 90");
    }

    #[test]
    fn model_10_provisional_score_cannot_satisfy_a_numeric_gate() {
        let report = json!({
            "overallScore":100,
            "run":{"scoringVersion":10,"scoringRulesSelected":true},
            "scoreReliability":{"state":"incomplete","lowerBound":50,"upperBound":100},
        });
        let settings = default_config();
        let gate = result_gate(&report, &settings, Some(70.), None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["scoreGateApplied"], false);
        assert!(gate["reason"].as_str().unwrap().contains("provisional"));
        let gate = result_gate(&report, &settings, Some(0.), None);
        assert_eq!(gate["exitCode"], 0);
    }

    #[test]
    fn model_11_numeric_gates_require_verified_exact_evidence() {
        let mut settings = default_config();
        settings["ci"]["fail_under"] = json!(80);
        let mut result = json!({
            "overallScore":null,"overallScoreExact":null,
            "run":{"scoringVersion":crate::engine::SCORING_VERSION,"scoringRulesSelected":false},
            "scoreReliability":{"state":"unavailable"},
        });
        assert_eq!(result_gate(&result, &settings, None, None)["exitCode"], 1);
        assert_eq!(
            result_gate(&result, &settings, Some(0.), None)["exitCode"],
            0
        );
        result["run"]["scoringRulesSelected"] = json!(true);
        result["overallScore"] = json!(80);
        result["overallScoreExact"] = json!(79.8);
        result["scoreReliability"]["state"] = json!("measured");
        let gate = result_gate(&result, &settings, None, None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["score"], 79.8);
        result["overallScoreExact"] = json!(80.);
        assert_eq!(result_gate(&result, &settings, None, None)["exitCode"], 0);
        result["overallScoreExact"] = json!(90.01);
        assert_eq!(result_gate(&result, &settings, None, None)["exitCode"], 0);
        result["scoreReliability"]["state"] = json!("incomplete");
        let gate = result_gate(&result, &settings, None, None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["scoreGateApplied"], false);
    }

    #[test]
    fn security_txt_cannot_be_a_required_rule() {
        let mut settings = default_config();
        let id = crate::rules::security_txt::ID;
        settings["rules"]["override"][id] = json!({"fail_ci":true});
        assert!(!check_run_config(&settings, &[]).valid);
        assert!(gated_rule_ids(&settings["rules"]["override"]).is_empty());
    }

    #[test]
    fn required_rendering_rule_separates_unresolved_attribution_from_failure() {
        let config = json!({"rules":{"override":{"js-console-errors":{"fail_ci":true}}}});
        let mut result = json!({"categoryResults":[{"results":[
            {"ruleId":"js-console-errors","status":"fail","scoringRole":"unmeasured",
                "message":"Observed an error with intentional resource blocking","details":{
                    "pageUrl":"https://example.test/blocked",
                    "attribution":"unresolved-with-resource-blocking",
                    "pageErrors":["Observed exception"]
                }},
            {"ruleId":"js-console-errors","status":"pass","scoringRole":"measured"}
        ]}]});
        let gate = result_gate(&result, &config, Some(0.), None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["failedCiRules"], json!([]));
        assert_eq!(
            gate["unevaluated"],
            json!([{"ruleId":"js-console-errors",
                "reason":"Observed an error with intentional resource blocking"}])
        );

        result["categoryResults"][0]["results"]
            .as_array_mut()
            .unwrap()
            .push(
                json!({"ruleId":"js-console-errors","status":"fail","scoringRole":"measured",
                "details":{"pageUrl":"https://example.test/verified"}}),
            );
        let gate = result_gate(&result, &config, Some(0.), None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(
            gate["failedCiRules"],
            json!([{"ruleId":"js-console-errors","pages":["https://example.test/verified"]}])
        );
        assert_eq!(gate["unevaluated"], json!([]));
    }

    #[test]
    fn evidence_only_audit_skips_score_gate_and_keeps_explicit_rule_gate() {
        let config = json!({"rules":{"override":{"eeat-about-page":{"fail_ci":true}}}});
        let result = |status| {
            json!({"overallScore":null,"run":{"scoringVersion":10,"scoringRulesSelected":false},"categoryResults":[{"results":[
                {"ruleId":"eeat-about-page","status":status,"score":null,"weight":0,
                    "advisory":true,"message":"About link checked","details":{"pageUrl":"https://example.com/"}}
            ]}]})
        };
        let gate = result_gate(&result("pass"), &config, Some(100.), None);
        assert!(gate["score"].is_null());
        assert_eq!(gate["scoreGateApplied"], false);
        assert_eq!(gate["exitCode"], 0);
        assert_eq!(gate["unevaluated"], json!([]));
        let gate = result_gate(&result("fail"), &config, None, None);
        assert_eq!(gate["exitCode"], 1);
        assert_eq!(gate["failedCiRules"][0]["ruleId"], "eeat-about-page");
        assert_eq!(gate["unevaluated"], json!([]));
    }

    #[test]
    fn score_gate_requires_measurement_when_scoring_rules_are_selected() {
        use crate::engine::{AuditOptions, Collected, analyze_contexts_configured};

        let run = |rules: &[&str], categories: &[&str]| {
            let mut config = default_config();
            config["external_links"]["enabled"] = json!(false);
            config["rules"]["enable"] = json!(rules);
            let opts = AuditOptions {
                url: "https://example.test/notes".into(),
                categories: categories
                    .iter()
                    .map(|category| (*category).to_owned())
                    .collect(),
                ..Default::default()
            };
            let collected = Collected {
                pages: vec![Context::from_html(
                    &opts.url,
                    "<main><p>Field notes</p></main>",
                )],
                attempted: 1,
                ..Default::default()
            };
            let report = analyze_contexts_configured(
                &opts,
                &config,
                collected,
                std::sync::Arc::default(),
                |_| {},
            )
            .unwrap();
            (report, config)
        };
        for (rules, categories) in [
            (&["js-rendered-title"][..], &["js"][..]),
            (
                &["js-rendered-title", "eeat-about-page"][..],
                &["js", "eeat"][..],
            ),
        ] {
            let (report, mut config) = run(rules, categories);
            assert_eq!(report["run"]["scoringRulesSelected"], true);
            assert_eq!(report["ruleCoverage"]["measuredResults"], 0);
            assert!(report["overallScore"].is_null());

            for (override_threshold, effective_threshold) in [(None, 70), (Some(90.), 90)] {
                let gate = result_gate(&report, &config, override_threshold, None);
                assert_eq!(gate["exitCode"], 1);
                assert_eq!(gate["failUnder"], effective_threshold);
                assert_eq!(gate["scoreGateApplied"], false);
                assert!(gate["score"].is_null());
                assert!(
                    gate["reason"]
                        .as_str()
                        .unwrap()
                        .contains("no selected scoring rule was measured")
                );
            }
            config["ci"]["fail_under"] = json!(85);
            assert_eq!(result_gate(&report, &config, None, None)["exitCode"], 1);
            assert_eq!(result_gate(&report, &config, Some(0.), None)["exitCode"], 0);
        }

        let (evidence, config) = run(&["js-rendered-title", "eeat-about-page"], &["eeat"]);
        assert_eq!(evidence["run"]["scoringRulesSelected"], false);
        assert_eq!(evidence["scoreReliability"]["state"], "unavailable");
        assert!(evidence["overallScoreExact"].is_null());
        assert_eq!(
            result_gate(&evidence, &config, Some(90.), None)["exitCode"],
            1
        );
        assert_eq!(result_gate(&evidence, &config, None, None)["exitCode"], 1);
        assert_eq!(
            result_gate(&evidence, &config, Some(0.), None)["exitCode"],
            0
        );

        let (zero, config) = run(&["core-title-present"], &["core"]);
        assert_eq!(zero["overallScoreExact"], 0.);
        assert_eq!(zero["scoreReliability"]["state"], "incomplete");
        let gate = result_gate(&zero, &config, Some(90.), None);
        assert!(gate["score"].is_null());
        assert_eq!(gate["scoreGateApplied"], false);
        assert_eq!(gate["exitCode"], 1);
        assert!(
            gate["reason"]
                .as_str()
                .unwrap()
                .contains("incomplete evidence leaves the score provisional")
        );
    }
}
