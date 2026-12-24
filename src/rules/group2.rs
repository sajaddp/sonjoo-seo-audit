//! Content, social, schema, E-E-A-T, GEO and legal checks.
//! The upstream MIT notice is retained in LICENSES/upstream-mit.txt.
use crate::context::Context;
use crate::rules::{compiled_regex as re, fail, not_measured, pass, site_query, text, warn};
use regex::Regex;
use scraper::{ElementRef, Selector};
use serde_json::{Value, json};
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;
mod content;
pub(crate) use content::{draft, reading_ease};
mod eeat;
mod geo;
pub(crate) use geo::inspect_llms;

/// Bounded JSON-LD declarations, including nested entities and @graph nodes.
pub(crate) fn same_as(ctx: &Context) -> Vec<Value> {
    fn visit(node: &Value, script: usize, base: &url::Url, rows: &mut Vec<Value>) {
        if rows.len() >= 16 {
            return;
        }
        match node {
            Value::Array(values) => {
                for v in values {
                    visit(v, script, base, rows);
                    if rows.len() == 16 {
                        break;
                    }
                }
            }
            Value::Object(object) => {
                if let Some(value) = node.get("sameAs") {
                    for v in value
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_else(|| std::slice::from_ref(value))
                        .iter()
                        .take(16 - rows.len())
                    {
                        let raw = v.as_str().or_else(|| v["@id"].as_str()).unwrap_or("");
                        rows.push(crate::external::reference(base, "sameAs", script, raw));
                    }
                }
                for (key, v) in object {
                    if rows.len() == 16 {
                        break;
                    }
                    if key != "@context" && (v.is_array() || v.is_object()) {
                        visit(v, script, base, rows)
                    }
                }
            }
            _ => {}
        }
    }
    let mut rows = Vec::new();
    for (i, script) in json_scripts(ctx).iter().enumerate() {
        if let Ok(value) = script {
            visit(value, i + 1, &ctx.document_url(), &mut rows)
        }
        if rows.len() == 16 {
            break;
        }
    }
    rows
}
pub mod jsonld;
pub mod near_duplicates;
mod schema;
pub(crate) use schema::appearance::inspect as structured_data;
pub(crate) use schema::check_markup;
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
    if enabled("eeat") {
        results.extend(eeat::run(ctx));
    }
    if enabled("legal") {
        results.push(eeat::cookie(ctx));
    }
    if enabled("geo") {
        results.extend(geo::run(ctx));
    }
    results.retain(|rule| ctx.rule_enabled(rule["ruleId"].as_str().unwrap_or("")));
    for row in &mut results {
        let category = row["ruleId"]
            .as_str()
            .and_then(|id| id.split_once('-'))
            .map(|(category, _)| category);
        if category.is_some_and(crate::engine::is_evidence_category) {
            row["advisory"] = json!(true);
            row["weight"] = json!(0);
            row["score"] = Value::Null;
        }
    }
    results
}
fn length(s: &str) -> usize {
    s.encode_utf16().count()
}
fn truncate(s: &str, n: usize) -> String {
    s.graphemes(true).take(n).collect()
}
fn short(s: &str, n: usize) -> String {
    format!(
        "{}{}",
        truncate(s, n),
        if s.graphemes(true).nth(n).is_some() {
            "..."
        } else {
            ""
        }
    )
}
fn normalize(s: &str) -> String {
    crate::context::fold_text(&crate::context::normalize_whitespace(s))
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
fn inside(el: ElementRef<'_>, sel: &Selector) -> bool {
    el.ancestors()
        .filter_map(ElementRef::wrap)
        .any(|p| sel.matches(&p))
}
fn visible(ctx: &Context, extra: &str) -> String {
    let exclude = format!("script,style,noscript{}", extra);
    let sel = Selector::parse(&exclude).unwrap();
    ctx.first("body")
        .map(|body| {
            body.descendants()
                .filter_map(|n| n.value().as_text().map(|t| (n, t)))
                .filter(|(n, _)| {
                    !n.ancestors()
                        .filter_map(ElementRef::wrap)
                        .any(|p| sel.matches(&p))
                })
                .map(|(_, t)| -> &str { t })
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .unwrap_or_default()
}
// Keep one parsed tree per script for the page lifetime. Views for all types and
// nested nodes borrow this tree. The lease outlives the parsed values.
#[derive(Default)]
pub(crate) struct JsonScripts {
    scripts: Vec<Result<Value, String>>,
    _lease: Option<crate::resource::Reservation>,
    evidence: std::sync::OnceLock<Option<crate::resource::Reservation>>,
}

pub(super) fn json_scripts(ctx: &Context) -> &[Result<Value, String>] {
    json_scripts_in(ctx, ctx)
}

fn json_scripts_in<'a>(doc: &'a Context, owner: &Context) -> &'a [Result<Value, String>] {
    &doc.json_ld
        .get_or_init(|| {
            let scripts = doc.select("script[type=\"application/ld+json\"]");
            if scripts.is_empty() {
                return JsonScripts::default();
            }
            let Ok(lease) = owner.reserve_tree("JSON-LD scripts", || {
                // Script contents are raw text. Count structural slots before
                // allocating inner_html, UTF-16 grammar units or the parsed DOM.
                let mut total = 0usize;
                for script in &scripts {
                    let mut cost = crate::resource::JsonCost::default();
                    for text in script.text() {
                        cost.add(text.as_bytes())?;
                    }
                    // Allow a second set of slots for type indexes and evidence.
                    total = total
                        .checked_add(cost.bytes)
                        .and_then(|n| n.checked_add(cost.bytes))
                        .and_then(|n| n.checked_add(1024))
                        .ok_or_else(|| {
                            anyhow::anyhow!("resource-exhausted: JSON-LD script size overflow")
                        })?;
                }
                Ok(total)
            }) else {
                // reserve_tree records the error for the owning rule runner.
                return JsonScripts::default();
            };
            JsonScripts {
                scripts: scripts
                    .iter()
                    .map(|e| jsonld::parse(&e.inner_html()))
                    .collect(),
                _lease: lease,
                evidence: Default::default(),
            }
        })
        .scripts
}

struct Item<'a> {
    kind: String,
    data: &'a Value,
}
fn items_from<'a>(value: &'a Value, out: &mut Vec<Item<'a>>) {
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
                out.push(Item { kind, data: value });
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
fn items(ctx: &Context) -> Vec<Item<'_>> {
    let mut out = vec![];
    for v in json_scripts(ctx).iter().flatten() {
        items_from(v, &mut out)
    }
    out
}
fn by_type<'a, 'doc>(all: &'a [Item<'doc>], types: &[&str]) -> Vec<&'a Item<'doc>> {
    all.iter()
        .filter(|i| types.contains(&i.kind.as_str()))
        .collect()
}
pub(crate) fn constants(file: &str, key: &str) -> &'static Value {
    static ALL: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("group2/constants.json")).expect("pinned rule constants")
    });
    &ALL[file][key]
}
fn rx(v: &Value) -> std::sync::Arc<Regex> {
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

fn own_eligibility(ctx: &Context, rule_id: &str) -> Option<String> {
    let page = ctx.exact_crawl_record()?;
    crate::config::page_eligibility(ctx, &page, rule_id)
}

// A crawl retains at most forty distinct identity nodes per page, as the reference does.
fn summary_items(ctx: &Context) -> Vec<Item<'_>> {
    // Compare the exact reference key without retaining up to forty copies
    // of a long @id or name from the same multi-type node.
    fn key<'a>(item: &'a Item) -> impl Iterator<Item = u8> + 'a {
        let id = item.data["@id"].as_str().unwrap_or("").trim();
        let name = item.data["name"].as_str().unwrap_or("").trim();
        [id, "|", &item.kind, "|", name]
            .into_iter()
            .flat_map(str::bytes)
    }

    let mut out = Vec::new();
    for item in items(ctx) {
        if out.iter().any(|prior: &Item| {
            if std::ptr::eq(prior.data, item.data) {
                prior.kind == item.kind
            } else {
                key(prior).eq(key(&item))
            }
        }) {
            continue;
        }
        out.push(item);
        if out.len() == 40 {
            break;
        }
    }
    out
}

#[test]
fn nested_multi_type_schema_shares_nodes_and_preserves_order() {
    let mut ctx = Context::from_html(
        "https://example.test/",
        r#"<script type="application/ld+json">
    {"@graph":[{"@type":["Article","NewsArticle","Article"],"author":{"@type":["Person","Writer"]}}]}
    </script>"#,
    );
    ctx.capture_lease = Some(
        crate::resource::MemoryBudget::reader()
            .acquire("fixture", 1024)
            .unwrap(),
    );
    let all = items(&ctx);
    assert_eq!(
        all.iter().map(|i| i.kind.as_str()).collect::<Vec<_>>(),
        ["Article", "NewsArticle", "Article", "Person", "Writer"]
    );
    assert!(std::ptr::eq(all[0].data, all[1].data));
    assert!(std::ptr::eq(all[3].data, &all[0].data["author"]));
    assert_eq!(summary_items(&ctx).len(), 4);
    let results = schema::run(&ctx);
    ctx.check_parser_memory().unwrap();
    let row = results
        .iter()
        .find(|r| r["ruleId"] == "schema-required-fields")
        .unwrap();
    assert_eq!(row["details"]["typesChecked"], 3);
}
