//! Native ports of the pinned SEOmator content, social, schema, E-E-A-T and GEO rules.
//! Upstream MIT copyright is retained in reference/UPSTREAM_LICENSE.
use crate::context::Context;
use crate::rules::{fail, not_measured, pass, warn};
use regex::Regex;
use scraper::{ElementRef, Selector};
use serde_json::{json, Value};
use std::collections::HashSet;
mod content;
mod eeat;
mod geo;
mod schema;
mod social;

pub fn run(ctx: &Context) -> Vec<Value> {
    run_filtered(ctx, &[])
}

/// Execute requested categories without probing unrelated network resources.
pub fn run_filtered(ctx: &Context, categories: &[String]) -> Vec<Value> {
    let enabled =
        |category: &str| categories.is_empty() || categories.iter().any(|s| s == category);
    let mut results = Vec::new();
    if enabled("content") {
        results.extend(content::run(ctx));
    }
    if enabled("social") {
        results.extend(social::run(ctx));
    }
    if enabled("schema") {
        results.extend(schema::run(ctx));
    }
    if enabled("eeat") || enabled("legal") {
        results.extend(eeat::run(ctx).into_iter().filter(|r| {
            let category = if r["ruleId"].as_str().unwrap_or("").starts_with("legal-") {
                "legal"
            } else {
                "eeat"
            };
            enabled(category)
        }));
    }
    if enabled("geo") {
        results.extend(geo::run(ctx));
    }
    results
}
fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static rule pattern")
}
fn text(el: ElementRef<'_>) -> String {
    el.text().collect::<String>().trim().to_owned()
}
fn length(s: &str) -> usize {
    s.encode_utf16().count()
}
fn truncate(s: &str, n: usize) -> String {
    let chars: Vec<u16> = s.encode_utf16().collect();
    String::from_utf16_lossy(&chars[..chars.len().min(n)])
}
fn short(s: &str, n: usize) -> String {
    format!(
        "{}{}",
        truncate(s, n),
        if length(s) > n { "..." } else { "" }
    )
}
fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn js_tokens(s: &str) -> Vec<String> {
    re(r"[^A-Za-z0-9_\s]")
        .replace_all(&s.to_lowercase(), " ")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}
fn present(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        _ => true,
    }
}
fn missing(v: &Value, fields: &[&str]) -> Vec<String> {
    fields
        .iter()
        .filter(|f| !present(&v[**f]))
        .map(|s| s.to_string())
        .collect()
}
fn strings(v: &Value) -> Vec<String> {
    if let Some(s) = v.as_str() {
        vec![s.to_owned()]
    } else if let Some(a) = v.as_array() {
        a.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    } else {
        vec![]
    }
}
fn value_string(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| v.to_string())
}
fn select_in<'a>(el: ElementRef<'a>, s: &str) -> Vec<ElementRef<'a>> {
    Selector::parse(s)
        .ok()
        .map(|sel| el.select(&sel).collect())
        .unwrap_or_default()
}
fn inside(el: ElementRef<'_>, s: &str) -> bool {
    let Ok(sel) = Selector::parse(s) else {
        return false;
    };
    el.ancestors()
        .filter_map(ElementRef::wrap)
        .any(|p| sel.matches(&p))
}
fn visible(ctx: &Context, extra: &str) -> String {
    let exclude = format!("script,style,noscript{}", extra);
    let sel = Selector::parse(&exclude).unwrap();
    ctx.select("body")
        .first()
        .map(|body| {
            body.descendants()
                .filter_map(|n| n.value().as_text().map(|t| (n, t)))
                .filter(|(n, _)| {
                    !n.ancestors()
                        .filter_map(ElementRef::wrap)
                        .any(|p| sel.matches(&p))
                })
                .map(|(_, t)| t.to_string())
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .unwrap_or_default()
}
fn json_scripts(ctx: &Context) -> Vec<Result<Value, String>> {
    ctx.select("script[type=\"application/ld+json\"]")
        .iter()
        .map(|e| {
            let raw = e.inner_html();
            if raw.trim().is_empty() {
                Err("Empty JSON-LD script".to_owned())
            } else {
                serde_json::from_str(raw.trim()).map_err(|e| e.to_string())
            }
        })
        .collect()
}
#[derive(Clone)]
struct Item {
    kind: String,
    data: Value,
}
fn items_from(value: &Value, out: &mut Vec<Item>) {
    match value {
        Value::Array(a) => {
            for v in a {
                items_from(v, out)
            }
        }
        Value::Object(o) => {
            if let Some(g) = o.get("@graph") {
                items_from(g, out)
            };
            for kind in strings(&value["@type"]) {
                out.push(Item {
                    kind,
                    data: value.clone(),
                });
            }
            for (k, v) in o {
                if k != "@graph" && (v.is_array() || v.is_object()) {
                    items_from(v, out)
                }
            }
        }
        _ => {}
    }
}
fn items(ctx: &Context) -> Vec<Item> {
    let mut out = vec![];
    for v in json_scripts(ctx).into_iter().flatten() {
        items_from(&v, &mut out)
    }
    out
}
fn by_type<'a>(all: &'a [Item], types: &[&str]) -> Vec<&'a Item> {
    all.iter()
        .filter(|i| types.contains(&i.kind.as_str()))
        .collect()
}
fn constants(file: &str, key: &str) -> Value {
    static ALL: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("group2/constants.json")).expect("pinned rule constants")
    });
    ALL[file][key].clone()
}
fn rx(v: &Value) -> Regex {
    let source = v["regex"].as_str().unwrap_or("$^").replace("\\/", "/");
    let prefix = if v["flags"].as_str().unwrap_or("").contains('i') {
        "(?i)"
    } else {
        ""
    };
    re(&format!("{prefix}{source}"))
}
fn first_match(patterns: &Value, text: &str) -> Option<String> {
    patterns
        .as_array()?
        .iter()
        .find_map(|p| rx(p).find(text).map(|m| m.as_str().to_owned()))
}

fn own_eligibility(ctx: &Context) -> Option<String> {
    if ctx.site_pages.is_empty() {
        return None;
    }
    let page = ctx
        .site_pages
        .iter()
        .find(|p| p["url"].as_str() == Some(ctx.url.as_str()))?;
    crate::rules::group1::eligibility(ctx, page)
}

// A crawl retains at most forty distinct identity nodes per page, as the reference does.
fn summary_items(ctx: &Context) -> Vec<Item> {
    let mut seen = HashSet::new();
    items(ctx)
        .into_iter()
        .filter(|i| {
            let id = i.data["@id"].as_str().unwrap_or("").trim();
            let name = i.data["name"].as_str().unwrap_or("").trim();
            seen.insert(format!("{}|{}|{}", id, i.kind, name))
        })
        .take(40)
        .collect()
}
