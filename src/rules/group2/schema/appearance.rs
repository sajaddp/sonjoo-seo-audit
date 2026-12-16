//! Diagnostics only. The scored validators in the parent module have separate criteria.
use super::*;
use std::sync::LazyLock;

static TYPES: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    include_str!("../../../../assets/audit/schema-types.txt")
        .lines()
        .collect()
});
static PROPERTIES: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    include_str!("../../../../assets/audit/schema-properties.txt")
        .lines()
        .collect()
});

fn term(s: &str) -> Option<&str> {
    s.strip_prefix("https://schema.org/")
        .or_else(|| s.strip_prefix("http://schema.org/"))
}
fn schema(s: &str) -> bool {
    matches!(
        s.trim_end_matches('/'),
        "https://schema.org" | "http://schema.org"
    )
}
fn text_value(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}
fn link(v: &Value) -> bool {
    v.as_str()
        .and_then(|s| url::Url::parse(s).ok())
        .is_some_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn positive(v: &Value) -> bool {
    number(v).is_some_and(|n| n > 0. && n.fract() == 0.)
}
fn named(v: &Value) -> bool {
    text_value(&v["name"])
}
fn item_type(v: &Value) -> Option<&str> {
    if v.get("@context")
        .is_some_and(|c| !c.as_str().is_some_and(schema))
    {
        return None;
    }
    let kind = v["@type"].as_str()?;
    Some(term(kind).unwrap_or(kind))
}
fn offer(v: &Value) -> bool {
    let price = |n: &Value| number(n).is_some_and(|p| p >= 0.);
    match item_type(v) {
        Some("Offer") => price(&v["price"]) || price(&v["priceSpecification"]["price"]),
        Some("AggregateOffer") => price(&v["lowPrice"]) && text_value(&v["priceCurrency"]),
        _ => false,
    }
}
fn rating(v: &Value) -> bool {
    item_type(v) == Some("AggregateRating")
        && number(&v["ratingValue"]).is_some()
        && (positive(&v["ratingCount"]) || positive(&v["reviewCount"]))
}
fn review(v: &Value) -> bool {
    item_type(v) == Some("Review")
        && named(&v["author"])
        && number(&v["reviewRating"]["ratingValue"]).is_some()
}
fn breadcrumb(v: &Value) -> bool {
    let items = one_or_many(v);
    items.len() >= 2
        && items.iter().enumerate().all(|(i, e)| {
            item_type(e) == Some("ListItem")
                && positive(&e["position"])
                && (named(e) || named(&e["item"]))
                && ((i + 1 == items.len() && e.get("item").is_none())
                    || link(&e["item"])
                    || link(&e["item"]["@id"]))
        })
}

fn feature(kind: &str, v: &Value) -> Value {
    let mut missing = Vec::new();
    let mut require = |field, valid: bool| {
        if !valid {
            missing.push(field)
        }
    };
    let (page, recommended): (&str, &[&str]) = match kind {
        "Article" | "NewsArticle" | "BlogPosting" => (
            "article",
            &[
                "headline",
                "author",
                "image",
                "datePublished",
                "dateModified",
            ],
        ),
        "VideoObject" => {
            require("name", named(v));
            require(
                "thumbnailUrl",
                one_or_many(&v["thumbnailUrl"]).iter().any(link),
            );
            require(
                "uploadDate",
                v["uploadDate"]
                    .as_str()
                    .and_then(crate::sitemap::parse_lastmod)
                    .is_some(),
            );
            (
                "video",
                &["description", "duration", "contentUrl", "embedUrl"],
            )
        }
        "BreadcrumbList" => {
            require("itemListElement", breadcrumb(&v["itemListElement"]));
            ("breadcrumb", &[])
        }
        "Product" => {
            require("name", named(v));
            require(
                "offers | aggregateRating | review",
                one_or_many(&v["offers"]).iter().any(offer)
                    || one_or_many(&v["aggregateRating"]).iter().any(rating)
                    || one_or_many(&v["review"]).iter().any(review),
            );
            ("product-snippet", &["offers", "aggregateRating", "review"])
        }
        _ => return json!({"eligibility":"unsupported"}),
    };
    let mut absent: Vec<_> = recommended
        .iter()
        .copied()
        .filter(|&key| {
            !one_or_many(&v[key])
                .iter()
                .any(|e| text_value(e) || e.as_object().is_some_and(|m| !m.is_empty()))
        })
        .collect();
    if kind == "Product"
        && one_or_many(&v["offers"]).iter().any(|o| {
            item_type(o) == Some("Offer")
                && !text_value(&o["priceCurrency"])
                && !text_value(&o["priceSpecification"]["priceCurrency"])
        })
    {
        absent.push("offers.priceCurrency");
    }
    json!({"feature":page,"eligibility":if missing.is_empty(){"meets-checked-requirements"}else{"missing-or-invalid"},
        "requiredIssues":missing,"missingRecommended":absent,
        "reference":format!("https://developers.google.com/search/docs/appearance/structured-data/{page}")})
}

#[derive(Default)]
struct Evidence {
    rows: Vec<Value>,
    unsupported: std::collections::BTreeSet<&'static str>,
    truncated: bool,
}

impl Evidence {
    fn entity(&mut self, format: &str, kind: &str, node: &Value) {
        if self.rows.len() >= 32 || kind.len() > 128 {
            self.truncated = true;
            return;
        }
        let mut unknown = Vec::new();
        let mut fields = Vec::new();
        for key in node
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| !k.starts_with('@'))
        {
            if fields.len() + unknown.len() >= 64 || key.len() > 128 {
                self.truncated = true;
                break;
            }
            if PROPERTIES.contains(key.as_str()) {
                fields.push(key)
            } else {
                unknown.push(key)
            }
        }
        self.rows.push(
            json!({"format":format,"type":kind,"knownType":TYPES.contains(kind),"properties":fields,
            "unknownProperties":unknown,"search":feature(kind,node)}),
        );
    }
    fn json(&mut self, v: &Value, inherited: bool) {
        if self.rows.len() >= 32 {
            self.truncated = true;
            return;
        }
        if let Some(items) = v.as_array() {
            for item in items {
                self.json(item, inherited)
            }
        } else if let Some(obj) = v.as_object() {
            let local = obj
                .get("@context")
                .map_or(inherited, |c| c.as_str().is_some_and(schema));
            if let Some(types) = obj.get("@type") {
                for t in one_or_many(types) {
                    let Some(kind) = t
                        .as_str()
                        .and_then(|s| term(s).or_else(|| (local && !s.contains(':')).then_some(s)))
                    else {
                        self.unsupported.insert("unresolved type or context");
                        continue;
                    };
                    if !local && obj.keys().any(|k| !k.starts_with('@')) {
                        self.unsupported.insert("unresolved property context");
                        continue;
                    }
                    self.entity("JSON-LD", kind, v);
                    if self.rows.len() == 32 && one_or_many(types).len() > 1 {
                        self.truncated = true;
                        break;
                    }
                }
            } else if obj.contains_key("@id") {
                self.unsupported.insert("untyped or referenced nodes");
            }
            for child in obj
                .iter()
                .filter(|(k, _)| k.as_str() != "@context")
                .map(|(_, v)| v)
                .filter(|v| v.is_object() || v.is_array())
            {
                self.json(child, local)
            }
        }
    }
}

// Read only properties owned by this scope. Stop at nested items and never
// resolve itemref, remote contexts or resources over the network.
fn markup(el: ElementRef<'_>, micro: bool, depth: usize, budget: &mut usize) -> Option<Value> {
    if depth > 32 || *budget == 0 {
        return None;
    }
    *budget -= 1;
    if !micro && el.attr("vocab").is_some_and(|s| !schema(s)) {
        return None;
    }
    let (scope, ty, prop) = if micro {
        ("itemscope", "itemtype", "itemprop")
    } else {
        ("typeof", "typeof", "property")
    };
    let mut out = json!({});
    if el.attr(scope).is_some() {
        let name = el.attr(ty)?;
        if name.len() > 128 || name.split_whitespace().count() != 1 || el.attr("itemref").is_some()
        {
            return None;
        }
        let vocab = || {
            std::iter::once(el)
                .chain(el.ancestors().filter_map(ElementRef::wrap))
                .find_map(|e| e.attr("vocab"))
                .is_some_and(schema)
        };
        let kind =
            term(name).or_else(|| (!micro && vocab() && !name.contains(':')).then_some(name))?;
        out["@type"] = json!(kind);
    }
    for child in el.child_elements() {
        let nested = child.attr(scope).is_some();
        let mut data = markup(child, micro, depth + 1, budget)?;
        if !nested {
            for (key, value) in data.as_object_mut()?.iter_mut() {
                add(&mut out, key, value.take())
            }
        }
        if let Some(p) = child.attr(prop) {
            if p.len() > 128 || p.split_whitespace().count() != 1 {
                return None;
            }
            let key = term(p).unwrap_or(p);
            if key.starts_with('@') {
                return None;
            }
            if !nested {
                let s = ["content", "datetime", "href", "src", "resource", "value"]
                    .iter()
                    .find_map(|k| child.attr(k))
                    .map(|s| s.chars().take(2049).collect::<String>())
                    .unwrap_or_else(|| child.text().flat_map(str::chars).take(2049).collect());
                if s.len() > 2048 {
                    return None;
                }
                data = json!(s.trim());
            }
            add(&mut out, key, data);
        }
    }
    Some(out)
}

fn add(node: &mut Value, key: &str, v: Value) {
    let slot = &mut node[key];
    if slot.is_null() {
        *slot = v;
        return;
    }
    if !slot.is_array() {
        *slot = Value::Array(vec![slot.take()])
    }
    slot.as_array_mut()
        .unwrap()
        .extend(one_or_many(&v).iter().cloned());
}

pub(crate) fn inspect(ctx: &Context, details: &Value) -> Value {
    let scripts = json_scripts(ctx);
    let micro = details["microdataCount"].as_u64().unwrap_or(0);
    let rdfa = details["rdfaCount"].as_u64().unwrap_or(0);
    let mut evidence = Evidence::default();
    for script in scripts.iter().flatten() {
        evidence.json(script, false)
    }
    let mut budget = 4096;
    for (count, selector, format) in [
        (micro, "[itemscope]", "Microdata"),
        (rdfa, "[typeof]", "RDFa"),
    ] {
        if count == 0 {
            continue;
        }
        for el in ctx.document.select(&Selector::parse(selector).unwrap()) {
            if evidence.rows.len() >= 32 || budget == 0 {
                evidence.truncated = true;
                break;
            }
            if let Some(node) = markup(el, format == "Microdata", 0, &mut budget) {
                evidence.entity(format, node["@type"].as_str().unwrap(), &node);
            } else {
                evidence
                    .unsupported
                    .insert("unsupported HTML scope or extraction limit");
            }
        }
    }
    let errors = scripts.iter().filter(|s| s.is_err()).count();
    json!({"schemaOrg":"30.1","googleSearchCentral":"2026-09-24","syntax":{"jsonParsed":scripts.len()-errors,"jsonErrors":errors,
        "html":"not-validated"},"entities":evidence.rows,"unsupported":evidence.unsupported,
        "truncated":evidence.truncated,"searchAppearance":"not-observed"})
}
