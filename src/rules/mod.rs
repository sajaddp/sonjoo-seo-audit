mod graph_store;
mod language;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, RwLock},
};
pub mod group1;
pub mod group2;
pub mod group3;
pub mod group4;
pub(crate) mod security_txt;

/// A short-lived grouping index for one cached site rule. No database lock
/// is held on the peer inventory while the rule reads documents.
fn site_query<T: Default>(
    ctx: &crate::context::Context,
    query: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<T>,
) -> T {
    let result = (|| {
        let db = crate::resource::scratch()?;
        query(&db)
    })();
    match &ctx.peers {
        Some(index) => index.capture(result).unwrap_or_default(),
        None => result.expect("reading caller-supplied comparison records"),
    }
}

/// Reuse rule expressions across pages with a bounded, process-wide cache.
pub(crate) fn compiled_regex(pattern: &str) -> Arc<regex::Regex> {
    // Cloning a Regex creates a separate search cache. Share the compiled
    // expression and release the map lock before running any search.
    type Cache = HashMap<String, Arc<regex::Regex>>;
    static CACHE: LazyLock<RwLock<Cache>> = LazyLock::new(Default::default);
    if let Ok(entries) = CACHE.read()
        && let Some(compiled) = entries.get(pattern)
    {
        return Arc::clone(compiled);
    }
    let compiled = Arc::new(regex::Regex::new(pattern).expect("valid rule regular expression"));
    if pattern.len() <= 4096
        && let Ok(mut entries) = CACHE.write()
        && entries.len() < 1024
    {
        return Arc::clone(entries.entry(pattern.to_owned()).or_insert(compiled));
    }
    compiled
}
fn text(element: scraper::ElementRef<'_>) -> String {
    crate::context::trimmed_text(element).into_owned()
}

pub fn pass(id: &str, message: impl Into<String>, details: Value) -> Value {
    result(id, "pass", message, details)
}
pub fn warn(id: &str, message: impl Into<String>, details: Value) -> Value {
    result(id, "warn", message, details)
}
pub fn fail(id: &str, message: impl Into<String>, details: Value) -> Value {
    result(id, "fail", message, details)
}
fn result(id: &str, status: &str, message: impl Into<String>, details: Value) -> Value {
    let score = match status {
        "pass" => 100,
        "fail" => 0,
        _ => 50,
    };
    let mut r = json!({"ruleId":id,"status":status,"message":message.into(),"score":score});
    if !details.is_null() {
        r["details"] = details;
    }
    r
}
pub fn not_measured(id: &str, message: impl Into<String>, details: Value, reason: &str) -> Value {
    let mut r = result(id, "not-measured", message, details);
    r["weight"] = json!(0);
    if !reason.is_empty() {
        r["reason"] = json!(reason);
    }
    r
}
