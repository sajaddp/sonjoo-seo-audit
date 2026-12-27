//! Saved audit options and configuration overrides for a single HTTP origin.
use crate::{
    config, context::validate_url, engine, engine::AuditOptions, explorer, storage::Store,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use url::Url;

pub(crate) const SCHEMA: &str = r"
CREATE TABLE IF NOT EXISTS crawl_profiles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    origin TEXT NOT NULL,
    url TEXT NOT NULL,
    name TEXT COLLATE NOCASE NOT NULL,
    is_default INTEGER NOT NULL CHECK (is_default IN (0,1)),
    options TEXT NOT NULL CHECK (json_type(options)='object'),
    config TEXT NOT NULL CHECK (json_type(config)='object'),
    updated_at TEXT NOT NULL,
    UNIQUE (origin, name)
);
CREATE UNIQUE INDEX IF NOT EXISTS crawl_profiles_default_origin
    ON crawl_profiles(origin) WHERE is_default=1;
";

const COLUMNS: &str = "id, origin, url, name, is_default, options, config, updated_at";
pub(crate) const MAX_CONFIG_BYTES: usize = 256 * 1024;
const MAX_LIST_BYTES: usize = 2 * 1024 * 1024 - 4096;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ProfileInput {
    pub url: Option<String>,
    pub name: Option<String>,
    pub is_default: Option<bool>,
    pub options: Option<Value>,
    pub config: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Profile {
    pub id: i64,
    pub origin: String,
    pub url: String,
    pub name: String,
    pub is_default: bool,
    pub options: Value,
    pub config: Value,
    pub updated_at: String,
}

impl Profile {
    pub(crate) fn provenance(&self) -> Value {
        json!({"id":self.id,"name":self.name,"origin":self.origin,"updatedAt":self.updated_at})
    }
}

fn profile_url(raw: &str) -> Result<Url> {
    ensure!(
        !raw.chars().any(|ch| ch.is_control()),
        "A profile URL cannot contain control characters."
    );
    let mut url = validate_url(raw.trim())?;
    url.set_fragment(None);
    Ok(url)
}

pub(crate) fn origin(raw: &str) -> Result<String> {
    Ok(profile_url(raw)?.origin().ascii_serialization())
}

fn flag(fields: &Map<String, Value>, key: &str) -> Option<bool> {
    fields.get(key).and_then(Value::as_bool)
}

fn options_patch(raw: &Value, entry: &str) -> Result<Value> {
    let mut fields = raw
        .as_object()
        .cloned()
        .context("Profile options must be a JSON object.")?;
    for (key, value) in &mut fields {
        match key.as_str() {
            "crawl"
            | "discoverSitemaps"
            | "measureCwv"
            | "mobile"
            | "simulateInteraction"
            | "save"
            | "staging"
            | "refresh"
            | "ignoreCrawlDelay" => ensure!(
                value.is_boolean(),
                "The profile setting {key} must be true or false."
            ),
            "mobileBudget" => {
                engine::MobileBudget::try_from(value.clone()).map_err(anyhow::Error::msg)?;
            }
            "maxPages" => *value = json!(config::page_budget(value)?),
            "maxDepth" | "concurrency" | "timeout" | "maxDuration" => {
                if matches!(key.as_str(), "maxDepth" | "maxDuration") && value.is_null() {
                    continue;
                }
                let (min, max) = match key.as_str() {
                    "maxDepth" => (0, crate::crawler::MAX_CRAWL_DEPTH as u32),
                    "concurrency" => (1, 20),
                    "timeout" => (1000, 120_000),
                    _ => (10, 3600),
                };
                let Some(number) = value
                    .as_f64()
                    .filter(|n| n.fract() == 0. && *n >= f64::from(min) && *n <= f64::from(max))
                else {
                    bail!("The profile setting {key} must be an integer between {min} and {max}.");
                };
                *value = json!(number as u64);
            }
            "urlList" => ensure!(
                value
                    .as_str()
                    .is_some_and(|text| text.len() <= MAX_LIST_BYTES),
                "Profile URL lists must be plain text within the audit request size limit."
            ),
            "listFormat" => ensure!(value == "text", "Save profile URL lists as plain text."),
            "categories" => {
                let definitions = engine::categories();
                let categories = value
                    .as_array()
                    .context("Profile categories must be an array of category IDs.")?;
                ensure!(
                    categories.len() <= definitions.len()
                        && categories
                            .iter()
                            .all(|category| definitions.iter().any(|d| category == &d["id"])),
                    "Choose valid audit categories."
                );
            }
            _ => bail!("The option {key} is unavailable in saved crawl profiles."),
        }
    }
    fields.remove("listFormat");
    if let Some(text) = fields.get("urlList").and_then(Value::as_str) {
        let (urls, invalid) = explorer::parse_seeds(text, false)?;
        ensure!(
            !urls.is_empty() && invalid.is_empty(),
            "A profile URL list must contain 1 to 1,000 valid HTTP or HTTPS URLs."
        );
        let site = origin(entry)?;
        for url in &urls {
            ensure!(
                origin(url)? == site,
                "Every profile URL must belong to the same origin as its site."
            );
        }
        let normalized = urls.join("\n");
        ensure!(
            normalized.len() <= MAX_LIST_BYTES,
            "The normalized profile URL list exceeds the audit request size limit."
        );
        fields.insert("urlList".into(), json!(normalized));
        fields.insert("crawl".into(), json!(true));
        fields.remove("maxPages");
        ensure!(
            flag(&fields, "discoverSitemaps") != Some(true),
            "Sitemap discovery requires a linked website crawl."
        );
    }
    if flag(&fields, "crawl") == Some(false) && flag(&fields, "discoverSitemaps") == Some(true) {
        bail!("Sitemap discovery requires a linked website crawl.");
    }
    Ok(Value::Object(fields))
}

/// Overlay a profile on a prepared audit request without changing the saved profile.
pub(crate) fn apply_options(base: &AuditOptions, patch: &Value) -> Result<AuditOptions> {
    let patch = options_patch(patch, &base.url)?;
    let fields = patch.as_object().expect("validated options object");
    let mut merged = config::merge_configs(&serde_json::to_value(base)?, &patch);
    let shape = merged.as_object_mut().expect("serialized options object");
    // Depth remains in the profile's config overlay, outside public AuditOptions.
    shape.remove("maxDepth");
    if let Some(text) = shape.remove("urlList") {
        let urls: Vec<_> = text.as_str().expect("validated URL list").lines().collect();
        shape.insert("url".into(), json!(urls[0]));
        shape.insert("seedUrls".into(), json!(urls));
        shape.remove("invalidSeeds");
        shape.insert("maxPages".into(), json!(urls.len()));
        shape.insert("discoverSitemaps".into(), json!(false));
    } else if fields.contains_key("crawl") {
        shape.remove("seedUrls");
        shape.remove("invalidSeeds");
    }
    if merged["crawl"] == false {
        ensure!(
            flag(fields, "discoverSitemaps") != Some(true),
            "Sitemap discovery requires a linked website crawl."
        );
        merged
            .as_object_mut()
            .expect("options object")
            .remove("discoverSitemaps");
    }
    if !fields.contains_key("measureCwv")
        && (flag(fields, "mobile") == Some(true)
            || flag(fields, "simulateInteraction") == Some(true))
    {
        merged["measureCwv"] = json!(true);
    }
    let mut options = serde_json::from_value::<AuditOptions>(merged)?;
    if !options.measure_cwv {
        options.mobile = false;
    }
    if !options.measure_cwv || options.crawl {
        options.simulate_interaction = false;
    }
    options.validate()?;
    Ok(options)
}

fn validate_patch(patch: &Value, temporary: bool) -> Result<()> {
    ensure!(
        serde_json::to_vec(patch)?.len() <= MAX_CONFIG_BYTES,
        "Profile configuration must be at most 256 KiB."
    );
    let fields = patch
        .as_object()
        .context("Profile configuration must be a JSON object.")?;
    for (section, value) in fields {
        let keys: &[&str] = match section.as_str() {
            "crawler" => &[
                "max_depth",
                "include",
                "exclude",
                "comparison_agents",
                "missing_route_prefixes",
                "check_slash_variants",
                "exclude_link_selectors",
                "allow_query_params",
                "drop_query_prefixes",
                "delay_ms",
                "per_host_delay_ms",
                "per_host_concurrency",
                "max_retry_after_ms",
                "record_text",
                "user_agent",
                "network_profile",
                "robots_simulation",
                "rendering",
                "compare_crawler_responses",
            ],
            "ci" => &["fail_under", "min_coverage"],
            "rules" => &["enable", "disable", "override"],
            "external_links" => &["enabled", "cache_ttl_days", "timeout_ms", "concurrency"],
            "rule_options" => &[],
            "custom" if temporary => &["extract", "search"],
            "custom" => &["extract"],
            _ => bail!("The configuration section {section} is unavailable in crawl profiles."),
        };
        let value = value.as_object().with_context(|| {
            format!("The configuration section {section} must be a JSON object.")
        })?;
        if section == "rule_options" {
            if let Some(key) = value
                .keys()
                .find(|key| engine::rule_definition(key).is_none())
            {
                bail!("Choose a known rule for rule_options.{key}.");
            }
            continue;
        }
        if let Some(key) = value.keys().find(|key| !keys.contains(&key.as_str())) {
            bail!("The configuration setting {section}.{key} is unavailable in crawl profiles.");
        }
        if let Some(extract) = value.get("extract").filter(|_| section == "custom") {
            let rules = extract
                .as_array()
                .context("The profile setting custom.extract must be an array.")?;
            ensure!(
                rules.len() <= crate::custom::MAX_EXTRACTION_RULES,
                "A crawl profile supports up to {} extraction rules.",
                crate::custom::MAX_EXTRACTION_RULES
            );
            let mut names = HashSet::with_capacity(rules.len());
            for rule in rules {
                let name = rule["name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .context("Each extraction rule in a crawl profile needs a name.")?;
                ensure!(
                    names.insert(name.to_lowercase()),
                    "Extraction rule names in a crawl profile must be unique."
                );
            }
        }
        if let Some(user_agent) = value.get("user_agent").and_then(Value::as_str) {
            ensure!(
                reqwest::header::HeaderValue::try_from(user_agent).is_ok(),
                "The crawler user agent must be a valid HTTP header value."
            );
        }
    }
    Ok(())
}

pub(crate) fn merge_config(
    base: &Value,
    profile: &Value,
    temporary: &Value,
    categories: &[String],
) -> Result<Value> {
    validate_patch(profile, false)?;
    validate_patch(temporary, true)?;
    let mut merged = config::merge_configs(&config::merge_configs(base, profile), temporary);
    let configured = [profile, temporary]
        .iter()
        .any(|patch| patch.pointer("/custom/extract").is_some());
    if let Some(rules) = merged
        .pointer_mut("/custom/extract")
        .and_then(Value::as_array_mut)
        .filter(|_| configured)
    {
        // Freeze the effective method in the saved run configuration.
        for rule in rules.iter_mut().filter_map(Value::as_object_mut) {
            rule.entry("method").or_insert_with(|| json!("css"));
        }
    }
    config::assert_runnable_config(&merged, None, categories)?;
    Ok(merged)
}

fn json_column(row: &Row<'_>, index: usize) -> rusqlite::Result<Value> {
    let raw = row.get_ref(index)?.as_str()?;
    serde_json::from_str(raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn from_row(row: &Row<'_>) -> rusqlite::Result<Profile> {
    Ok(Profile {
        id: row.get(0)?,
        origin: row.get(1)?,
        url: row.get(2)?,
        name: row.get(3)?,
        is_default: row.get(4)?,
        options: json_column(row, 5)?,
        config: json_column(row, 6)?,
        updated_at: row.get(7)?,
    })
}

fn read(connection: &Connection, id: i64) -> Result<Option<Profile>> {
    Ok(connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM crawl_profiles WHERE id=?1"),
            [id],
            from_row,
        )
        .optional()?)
}

pub(crate) fn get(store: &Store, id: i64) -> Result<Option<Profile>> {
    read(&store.connection()?, id)
}

pub(crate) fn list(store: &Store, url: Option<&str>) -> Result<Vec<Profile>> {
    let site = url.map(origin).transpose()?;
    let connection = store.connection()?;
    let filter = if site.is_some() {
        " WHERE origin=?1"
    } else {
        ""
    };
    let mut query = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM crawl_profiles{filter} ORDER BY origin,is_default DESC,name,id"
    ))?;
    let rows = query.query_map(rusqlite::params_from_iter(site), from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn select(
    connection: &Connection,
    url: &str,
    profile_id: Option<i64>,
) -> Result<Option<Profile>> {
    let site = origin(url)?;
    Ok(match profile_id {
        Some(id) => connection
            .query_row(
                &format!("SELECT {COLUMNS} FROM crawl_profiles WHERE origin=?1 AND id=?2"),
                params![site, id],
                from_row,
            )
            .optional()?,
        None => connection
            .query_row(
                &format!("SELECT {COLUMNS} FROM crawl_profiles WHERE origin=?1 AND is_default=1"),
                [site],
                from_row,
            )
            .optional()?,
    })
}

pub(crate) fn default_for(store: &Store, url: &str) -> Result<Option<Profile>> {
    select(&store.connection()?, url, None)
}

fn prepare(input: ProfileInput, previous: Option<Profile>) -> Result<Profile> {
    let url = profile_url(
        input
            .url
            .as_deref()
            .or(previous.as_ref().map(|value| value.url.as_str()))
            .context("Enter a website URL for the profile.")?,
    )?;
    let site = url.origin().ascii_serialization();
    ensure!(
        previous.as_ref().is_none_or(|value| value.origin == site),
        "A saved crawl profile cannot move between sites."
    );
    let name = input
        .name
        .or_else(|| previous.as_ref().map(|value| value.name.clone()))
        .context("Enter a name for the profile.")?;
    let name = name.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control),
        "Profile names must contain 1 to 80 characters without control characters."
    );
    let options = options_patch(
        &input
            .options
            .or_else(|| previous.as_ref().map(|value| value.options.clone()))
            .unwrap_or_else(|| json!({})),
        url.as_str(),
    )?;
    let config_patch = input
        .config
        .or_else(|| previous.as_ref().map(|value| value.config.clone()))
        .unwrap_or_else(|| json!({}));
    let base = AuditOptions {
        url: url.to_string(),
        ..AuditOptions::default()
    };
    let checked = apply_options(&base, &options)?;
    merge_config(
        &config::default_config(),
        &config_patch,
        &json!({}),
        &checked.categories,
    )?;
    Ok(Profile {
        id: previous.as_ref().map_or(0, |value| value.id),
        origin: site,
        url: url.into(),
        name: name.into(),
        is_default: input
            .is_default
            .unwrap_or_else(|| previous.is_some_and(|value| value.is_default)),
        options,
        config: config_patch,
        updated_at: engine::now(),
    })
}

fn write(connection: &Connection, profile: &mut Profile) -> Result<()> {
    if profile.is_default {
        connection.execute(
            "UPDATE crawl_profiles SET is_default=0, updated_at=?3
             WHERE origin=?1 AND is_default=1 AND id!=?2",
            params![profile.origin, profile.id, profile.updated_at],
        )?;
    }
    let options = serde_json::to_string(&profile.options)?;
    let config = serde_json::to_string(&profile.config)?;
    let fields = params![
        profile.origin,
        profile.url,
        profile.name,
        profile.is_default,
        options,
        config,
        profile.updated_at
    ];
    if profile.id == 0 {
        connection.execute(
            "INSERT INTO crawl_profiles (origin,url,name,is_default,options,config,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            fields,
        )?;
        profile.id = connection.last_insert_rowid();
    } else {
        connection.execute(
            "UPDATE crawl_profiles SET origin=?1,url=?2,name=?3,is_default=?4,options=?5,config=?6,updated_at=?7
             WHERE id=?8",
            params![profile.origin, profile.url, profile.name, profile.is_default, options, config, profile.updated_at, profile.id],
        )?;
    }
    Ok(())
}

pub(crate) fn create(store: &Store, input: ProfileInput) -> Result<Profile> {
    let mut profile = prepare(input, None)?;
    let mut connection = store.connection()?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    write(&transaction, &mut profile)?;
    transaction.commit()?;
    Ok(profile)
}

pub(crate) fn update(store: &Store, id: i64, input: ProfileInput) -> Result<Option<Profile>> {
    let mut connection = store.connection()?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some(previous) = read(&transaction, id)? else {
        return Ok(None);
    };
    let mut profile = prepare(input, Some(previous))?;
    write(&transaction, &mut profile)?;
    transaction.commit()?;
    Ok(Some(profile))
}

pub(crate) fn delete(store: &Store, id: i64) -> Result<bool> {
    Ok(store
        .connection()?
        .execute("DELETE FROM crawl_profiles WHERE id=?1", [id])?
        != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(fields: Value) -> ProfileInput {
        serde_json::from_value(fields).unwrap()
    }

    #[test]
    fn profiles_are_persistent_origin_scoped_and_have_one_explicit_default() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("audits.db");
        let store = Store::at(path.clone()).unwrap();
        let a = create(
            &store,
            input(json!({
                "url":"https://EXAMPLE.test:443/shop#ignored","name":"First","isDefault":true,
                "options":{"crawl":true,"maxPages":7}
            })),
        )
        .unwrap();
        let b = create(
            &store,
            input(json!({
                "url":"https://example.test/","name":"Second","isDefault":true
            })),
        )
        .unwrap();
        let other = create(
            &store,
            input(json!({
                "url":"https://example.test:8443","name":"Second","isDefault":true
            })),
        )
        .unwrap();
        assert_eq!(a.origin, "https://example.test");
        assert_eq!(a.url, "https://example.test/shop");
        assert!(!get(&store, a.id).unwrap().unwrap().is_default);
        assert_eq!(
            list(&store, Some("https://example.test/another"))
                .unwrap()
                .len(),
            2
        );
        assert!(
            select(
                &store.connection().unwrap(),
                "https://example.test:8443/",
                Some(b.id)
            )
            .unwrap()
            .is_none()
        );
        assert!(
            default_for(&store, "http://example.test")
                .unwrap()
                .is_none()
        );
        assert_eq!(
            default_for(&store, &other.url).unwrap().unwrap().id,
            other.id
        );
        assert!(
            create(
                &store,
                input(json!({"url":b.url,"name":"second","isDefault":true}))
            )
            .is_err()
        );
        assert_eq!(default_for(&store, &b.url).unwrap().unwrap().id, b.id);
        let edited = update(
            &store,
            a.id,
            input(json!({"name":"Renamed","isDefault":true})),
        )
        .unwrap()
        .unwrap();
        assert_eq!(edited.options["maxPages"], 7);
        assert!(
            update(
                &store,
                a.id,
                input(json!({"url":"https://www.example.test/"}))
            )
            .is_err()
        );
        assert!(create(&store, input(json!({"url":edited.url,"name":"renamed"}))).is_err());
        drop(store);
        let reopened = Store::at(path).unwrap();
        assert_eq!(
            default_for(&reopened, "https://example.test/")
                .unwrap()
                .unwrap()
                .id,
            a.id
        );
        assert!(delete(&reopened, a.id).unwrap());
        assert!(
            default_for(&reopened, "https://example.test/")
                .unwrap()
                .is_none()
        );
        let c = create(
            &reopened,
            input(json!({"url":"https://example.test","name":"Third"})),
        )
        .unwrap();
        assert!(c.id > a.id.max(other.id));
    }

    #[test]
    fn reporting_classification_is_separate_from_the_recorded_outcome_and_priority() {
        let base = config::default_config();
        let profile = json!({"rules":{"override":{"core-title-present":{"priority":"low","classification":"opportunity"}}}});
        for (choice, expected) in [
            ("opportunity", "opportunity"),
            ("warning", "warning"),
            ("issue", "issue"),
            ("default", "issue"),
        ] {
            let patch =
                json!({"rules":{"override":{"core-title-present":{"classification":choice}}}});
            let merged = merge_config(&base, &profile, &patch, &[]).unwrap();
            let mut row =
                json!({"ruleId":"core-title-present","status":"fail","details":{"title":""}});
            config::apply_rule_override(&mut row, &merged["rules"]["override"]);
            assert_eq!(row["classification"], expected);
            assert_eq!(row["status"], "fail");
            assert_eq!(row["overridden"]["priority"], "low");
            assert_eq!(row["details"]["title"], "");
        }
        let invalid =
            json!({"rules":{"override":{"core-title-present":{"classification":"hidden"}}}});
        assert!(merge_config(&base, &profile, &invalid, &[]).is_err());
    }

    #[test]
    fn profile_gates_survive_reporting_preferences_and_reject_unreachable_rules() {
        let base = config::default_config();
        let profile = json!({"rules":{"override":{"core-title-present":{"priority":"high","fail_ci":true}}},"ci":{"min_coverage":95,"fail_under":80}});
        let temporary = json!({"rules":{"override":{"core-title-present":{"priority":"ignore"}}},"ci":{"fail_under":90}});
        let merged = merge_config(&base, &profile, &temporary, &[]).unwrap();
        assert_eq!(
            merged["rules"]["override"]["core-title-present"],
            json!({"priority":"ignore","fail_ci":true})
        );
        assert_eq!(merged["ci"], json!({"min_coverage":95,"fail_under":90}));
        assert_eq!(profile["ci"]["fail_under"], 80);
        for patch in [
            json!({"ci":{"min_coverage":101}}),
            json!({"ci":{"fail_under":-1}}),
            json!({"rules":{"disable":["core-*"]}}),
            json!({"rules":{"override":{"core-title-present":{"priority":"bogus"}}}}),
            json!({"rules":{"override":{"security-security-txt":{"fail_ci":true}}}}),
        ] {
            assert!(
                merge_config(&base, &profile, &patch, &[]).is_err(),
                "{patch}"
            );
        }
        assert!(merge_config(&base, &profile, &json!({}), &["links".into()]).is_err());
    }

    #[test]
    fn options_and_config_use_existing_audit_types_and_precedence() {
        let base = AuditOptions {
            url: "https://example.test/".into(),
            crawl: true,
            discover_sitemaps: Some(true),
            max_pages: 42,
            ..AuditOptions::default()
        };
        let single = apply_options(&base, &json!({"crawl":false,"mobile":true})).unwrap();
        assert!(single.measure_cwv && single.mobile);
        assert!(single.discover_sitemaps.is_none());
        assert_eq!(single.max_pages, 42);
        let list = apply_options(&base, &json!({
            "urlList":"https://EXAMPLE.test/a#fragment\nhttps://example.test/a\nhttps://example.test/b"
        })).unwrap();
        assert_eq!(list.max_pages, 2);
        assert_eq!(
            list.seed_urls,
            ["https://example.test/a", "https://example.test/b"]
        );
        assert_eq!(list.url, "https://example.test/a");
        assert_eq!(list.discover_sitemaps, Some(false));
        assert!(apply_options(&base, &json!({"urlList":"https://example.test:8443/a"})).is_err());
        assert!(
            apply_options(
                &base,
                &json!({"urlList":"https://user:pass@example.test/a"})
            )
            .is_err()
        );
        assert!(apply_options(&base, &json!({"timeout":1})).is_err());
        let profile = json!({"crawler":{"include":["/products/**"],"exclude":["/out"],
            "compare_crawler_responses":true,
            "rendering":{"ready_selector":"main","settle_ms":500}},
            "rules":{"enable":["core-title-present"]}});
        let merged = merge_config(
            &config::default_config(),
            &profile,
            &json!({
                "crawler":{"exclude":[],"rendering":{"settle_ms":0}}, "rules":{"enable":["*"]}
            }),
            &[],
        )
        .unwrap();
        assert_eq!(merged["crawler"]["include"], profile["crawler"]["include"]);
        assert_eq!(merged["crawler"]["exclude"], json!([]));
        assert_eq!(merged["crawler"]["compare_crawler_responses"], true);
        let override_compare = |value| {
            merge_config(
                &config::default_config(),
                &profile,
                &json!({"crawler":{"compare_crawler_responses":value}}),
                &[],
            )
        };
        assert_eq!(
            override_compare(json!(false)).unwrap()["crawler"]["compare_crawler_responses"],
            false
        );
        assert!(override_compare(json!("true")).is_err());
        assert_eq!(
            merged["crawler"]["rendering"],
            json!({"ready_selector":"main","settle_ms":0})
        );
        assert_eq!(merged["rules"]["enable"], json!(["*"]));
        assert!(
            merge_config(
                &merged,
                &json!({"_runtime":{"network":{"mode":"open"}}}),
                &json!({}),
                &[]
            )
            .is_err()
        );
        assert!(
            merge_config(
                &merged,
                &json!({"output":{"path":"/tmp/output"}}),
                &json!({}),
                &[]
            )
            .is_err()
        );
        assert!(
            merge_config(
                &merged,
                &json!({"crawler":{"per_host_concurrency":20}}),
                &json!({}),
                &[]
            )
            .is_err()
        );
        assert!(
            merge_config(
                &merged,
                &json!({"crawler":{"user_agent":"unsafe\r\nX-Header: body"}}),
                &json!({}),
                &[]
            )
            .is_err()
        );
        assert!(
            merge_config(
                &merged,
                &json!({"rule_options":{"_runtime":{"network":"open"}}}),
                &json!({}),
                &[]
            )
            .is_err()
        );
    }
}
