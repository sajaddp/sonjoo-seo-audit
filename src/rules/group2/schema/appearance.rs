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
fn serving_count(v: &Value) -> bool {
    positive(v)
        || v.as_str().is_some_and(|s| {
            s.trim()
                .split_once(char::is_whitespace)
                .is_some_and(|(count, unit)| {
                    count.parse::<u32>().is_ok_and(|n| n > 0)
                        && ["serving", "servings"]
                            .iter()
                            .any(|label| unit.trim().eq_ignore_ascii_case(label))
                })
        })
}
fn named(v: &Value) -> bool {
    text_value(&v["name"])
}
fn foreign_context(v: &Value) -> bool {
    v.get("@context")
        .is_some_and(|c| !c.as_str().is_some_and(schema))
}

fn has_type(v: &Value, expected: &str) -> bool {
    if foreign_context(v) {
        return false;
    }
    one_or_many(&v["@type"])
        .iter()
        .take(32)
        .filter_map(Value::as_str)
        .any(|s| {
            let kind = term(s).unwrap_or(s);
            kind == expected
                || match expected {
                    "Thing" => {
                        TYPES.contains(kind)
                            && !matches!(
                                kind,
                                "DataType"
                                    | "Boolean"
                                    | "Date"
                                    | "DateTime"
                                    | "Time"
                                    | "Text"
                                    | "Number"
                                    | "Float"
                                    | "Integer"
                                    | "URL"
                                    | "CssSelectorType"
                                    | "XPathType"
                                    | "PronounceableText"
                            )
                    }
                    "CreativeWork" => matches!(
                        kind,
                        "Article"
                            | "NewsArticle"
                            | "BlogPosting"
                            | "TechArticle"
                            | "WebPage"
                            | "ProfilePage"
                            | "HowTo"
                            | "Recipe"
                            | "MediaObject"
                            | "ImageObject"
                            | "VideoObject"
                            | "Review"
                            | "Book"
                            | "WebSite"
                    ),
                    "Rating" => kind == "AggregateRating",
                    "Organization" => !kind.contains(':') && organization_type(kind),
                    "ItemList" => kind == "BreadcrumbList",
                    _ => false,
                }
        })
}

fn offer(v: &Value, refs: &References<'_>) -> bool {
    let price = |n: &Value| number(n).is_some_and(|p| p >= 0.);
    let spec = resolve(&v["priceSpecification"], refs);
    (has_type(v, "Offer")
        && (price(&v["price"]) || (!foreign_context(spec) && price(&spec["price"]))))
        || (has_type(v, "AggregateOffer")
            && price(&v["lowPrice"])
            && text_value(&v["priceCurrency"]))
}
fn rating(v: &Value) -> bool {
    has_type(v, "AggregateRating")
        && number(&v["ratingValue"]).is_some()
        && (positive(&v["ratingCount"]) || positive(&v["reviewCount"]))
}
fn review(v: &Value, refs: &References<'_>) -> bool {
    let author = resolve(&v["author"], refs);
    let rating = resolve(&v["reviewRating"], refs);
    has_type(v, "Review")
        && !foreign_context(author)
        && named(author)
        && !foreign_context(rating)
        && number(&rating["ratingValue"]).is_some()
}
fn breadcrumb(v: &Value, refs: &References<'_>) -> bool {
    let items = one_or_many(v);
    items.len() >= 2
        && items.iter().enumerate().all(|(i, e)| {
            let e = resolve(e, refs);
            let item = resolve(&e["item"], refs);
            has_type(e, "ListItem")
                && positive(&e["position"])
                && (named(e) || (!foreign_context(item) && named(item)))
                && ((i + 1 == items.len() && e.get("item").is_none())
                    || link(&e["item"])
                    || link(&e["item"]["@id"]))
        })
}

type References<'a> = std::collections::BTreeMap<&'a str, Option<&'a Value>>;

fn resolve<'a>(v: &'a Value, refs: &References<'a>) -> &'a Value {
    if v.get("@type").is_none()
        && v.get("@context").is_none()
        && let Some(id) = v["@id"].as_str()
        && let Some(Some(target)) = refs.get(id)
    {
        return target;
    }
    v
}

fn feature(kind: &str, v: &Value, refs: &References<'_>) -> Value {
    let unknown = |item: &Value| {
        let value = resolve(item, refs);
        (value.get("@id").is_some() && value.get("@type").is_none()) || foreign_context(value)
    };
    let pending = |key: &str| one_or_many(&v[key]).iter().any(unknown);
    let mut incomplete = Vec::new();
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
        "Recipe" => {
            require("name", named(v));
            require(
                "image",
                one_or_many(&v["image"]).iter().any(|item| {
                    let image = resolve(item, refs);
                    link(image)
                        || (has_type(image, "ImageObject")
                            && (link(&image["url"]) || link(&image["contentUrl"])))
                }),
            );
            if one_or_many(&v["nutrition"])
                .iter()
                .any(|n| !unknown(n) && resolve(n, refs).get("calories").is_some())
            {
                require(
                    "recipeYield",
                    one_or_many(&v["recipeYield"]).iter().any(serving_count),
                );
            } else if pending("nutrition")
                && !one_or_many(&v["recipeYield"]).iter().any(serving_count)
            {
                incomplete.push("nutrition.calories");
            }
            (
                "recipe",
                &["author", "recipeIngredient", "recipeInstructions"],
            )
        }
        "ProfilePage" => {
            require(
                "mainEntity.name",
                one_or_many(&v["mainEntity"]).iter().any(|item| {
                    let entity = resolve(item, refs);
                    (has_type(entity, "Person") || has_type(entity, "Organization"))
                        && named(entity)
                }),
            );
            ("profile-page", &["dateCreated", "dateModified"])
        }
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
            require("itemListElement", breadcrumb(&v["itemListElement"], refs));
            ("breadcrumb", &[])
        }
        "Product" => {
            require("name", named(v));
            require(
                "offers | aggregateRating | review",
                one_or_many(&v["offers"])
                    .iter()
                    .any(|o| offer(resolve(o, refs), refs))
                    || one_or_many(&v["aggregateRating"])
                        .iter()
                        .any(|r| rating(resolve(r, refs)))
                    || one_or_many(&v["review"])
                        .iter()
                        .any(|r| review(resolve(r, refs), refs)),
            );
            ("product-snippet", &["offers", "aggregateRating", "review"])
        }
        _ => return json!({"eligibility":"unsupported"}),
    };
    missing.retain(|&field| {
        let unresolved = match field {
            "mainEntity.name" => pending("mainEntity"),
            "itemListElement" => {
                pending(field)
                    || one_or_many(&v[field])
                        .iter()
                        .any(|e| unknown(&resolve(e, refs)["item"]))
            }
            "offers | aggregateRating | review" => {
                pending("offers")
                    || pending("aggregateRating")
                    || pending("review")
                    || one_or_many(&v["offers"])
                        .iter()
                        .any(|o| unknown(&resolve(o, refs)["priceSpecification"]))
                    || one_or_many(&v["review"]).iter().any(|r| {
                        let review = resolve(r, refs);
                        unknown(&review["author"]) || unknown(&review["reviewRating"])
                    })
            }
            _ => pending(field),
        };
        if unresolved {
            incomplete.push(field);
        }
        !unresolved
    });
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
            let o = resolve(o, refs);
            let spec = resolve(&o["priceSpecification"], refs);
            has_type(o, "Offer")
                && !text_value(&o["priceCurrency"])
                && (foreign_context(spec) || !text_value(&spec["priceCurrency"]))
        })
    {
        absent.push("offers.priceCurrency");
    }
    if kind == "Recipe" {
        for (one, other) in [("cookTime", "prepTime"), ("prepTime", "cookTime")] {
            if text_value(&v[one]) && !text_value(&v[other]) {
                absent.push(other);
            }
        }
    }
    let eligibility = if !missing.is_empty() {
        "missing-or-invalid"
    } else if !incomplete.is_empty() {
        "incomplete"
    } else {
        "meets-checked-requirements"
    };
    json!({"feature":page,"eligibility":eligibility,"unresolved":incomplete,
        "requiredIssues":missing,"missingRecommended":absent,
        "reference":format!("https://developers.google.com/search/docs/appearance/structured-data/{page}")})
}

// The supported domain and range sets are advisory, not a closed-world schema.
fn guidance(node: &Value, key: &str, value: &Value, path: String) -> Option<Value> {
    let (domains, ranges): (&[&str], &[&str]) = match key {
        "headline" => (&["CreativeWork"], &["Text"]),
        "author" => (&["CreativeWork", "Rating"], &["Organization", "Person"]),
        "mainEntity" => (&["CreativeWork"], &["Thing"]),
        "image" => (&["Thing"], &["ImageObject", "URL"]),
        "recipeIngredient" => (&["Recipe"], &["Text", "ItemList", "PropertyValue"]),
        "datePublished" => (&["CreativeWork", "Certification"], &["Date", "DateTime"]),
        _ => return None,
    };
    let domain = domains.iter().any(|d| has_type(node, d));
    let range = ranges.iter().any(|ty| match *ty {
        "Text" => text_value(value),
        "URL" => link(value),
        "Date" | "DateTime" => value
            .as_str()
            .and_then(crate::sitemap::parse_lastmod)
            .is_some(),
        other => has_type(value, other),
    });
    let observed = match value {
        Value::String(_) => "string",
        Value::Number(_) => "number",
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    let unresolved = value.is_object() && (value.get("@type").is_none() || foreign_context(value));
    Some(json!({
        "path":path,"observed":observed,
        "types":one_or_many(&value["@type"]).iter().filter_map(Value::as_str)
            .filter(|s|s.len()<=128).take(4).collect::<Vec<_>>(),
        "domain":if domain {"supported"} else {"outside supported domains"},
        "range":if unresolved {"unresolved"} else if range {"supported"} else {"outside supported ranges"},
        "expectedDomains":domains,"expectedRanges":ranges,
        "reference":format!("https://schema.org/{key}")
    }))
}

#[derive(Default)]
struct Evidence<'a> {
    refs: References<'a>,
    rows: Vec<Value>,
    unsupported: std::collections::BTreeSet<&'static str>,
    truncated: bool,
}

impl<'a> Evidence<'a> {
    // Index local typed definitions only. Duplicate identifiers are ambiguous.
    fn index(&mut self, node: &'a Value, inherited: bool) {
        if let Some(items) = node.as_array() {
            for item in items {
                self.index(item, inherited);
            }
        } else if let Some(obj) = node.as_object() {
            let local = obj
                .get("@context")
                .map_or(inherited, |c| c.as_str().is_some_and(schema));
            if local
                && obj.contains_key("@type")
                && let Some(id) = node["@id"].as_str().filter(|s| !s.is_empty())
            {
                if let Some(previous) = self.refs.get_mut(id) {
                    *previous = None;
                } else if self.refs.len() >= 128 || id.len() > 2048 {
                    self.truncated = true;
                } else {
                    self.refs.insert(id, Some(node));
                }
            }
            for (key, child) in obj {
                if key != "@context" && (child.is_object() || child.is_array()) {
                    self.index(child, local);
                }
            }
        }
    }

    fn entity(&mut self, format: &str, kind: &str, node: &Value) {
        if self.rows.len() >= 32 || kind.len() > 128 {
            self.truncated = true;
            return;
        }
        let mut unknown = Vec::new();
        let mut advisory = Vec::new();
        let mut unresolved = false;
        let mut fields = Vec::new();
        let mut limited = one_or_many(&node["@type"]).len() > 32;
        for key in node
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| !k.starts_with('@'))
        {
            if fields.len() + unknown.len() >= 64 || key.len() > 128 {
                self.truncated = true;
                limited = true;
                break;
            }
            if PROPERTIES.contains(key.as_str()) {
                fields.push(key);
                limited |= one_or_many(&node[key]).len() > 32;
                for (i, item) in one_or_many(&node[key]).iter().enumerate() {
                    if i >= 32 || advisory.len() >= 32 {
                        self.truncated = true;
                        break;
                    }
                    let value = resolve(item, &self.refs);
                    limited |= one_or_many(&value["@type"]).len() > 32;
                    if (value.get("@id").is_some() && value.get("@type").is_none())
                        || foreign_context(value)
                    {
                        unresolved = true;
                    }
                    let path = if node[key].is_array() {
                        format!("{key}[{i}]")
                    } else {
                        key.clone()
                    };
                    if let Some(check) = guidance(node, key, value, path) {
                        advisory.push(check);
                    }
                }
            } else {
                unknown.push(key)
            }
        }
        let search = if limited {
            self.truncated = true;
            json!({"eligibility":"incomplete","unresolved":["extraction limit"]})
        } else {
            feature(kind, node, &self.refs)
        };
        if unresolved {
            self.unsupported
                .insert("unresolved property value or reference");
        }
        self.rows.push(
            json!({"id":node["@id"].as_str().filter(|s|s.len()<=2048),"advisory":advisory,"format":format,"type":kind,"knownType":TYPES.contains(kind),"properties":fields,
            "unknownProperties":unknown,"search":search}),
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
            } else if obj.contains_key("@id") && resolve(v, &self.refs).get("@type").is_none() {
                self.unsupported.insert("unresolved or ambiguous reference");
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
        if name.len() > 128 || name.trim().is_empty() || el.attr("itemref").is_some() {
            return None;
        }
        let vocab = || {
            std::iter::once(el)
                .chain(el.ancestors().filter_map(ElementRef::wrap))
                .find_map(|e| e.attr("vocab"))
                .is_some_and(schema)
        };
        let types = name
            .split_whitespace()
            .map(|s| term(s).or_else(|| (!micro && vocab() && !s.contains(':')).then_some(s)))
            .collect::<Option<Vec<_>>>()?;
        out["@type"] = json!(types);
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
        evidence.index(script, false);
    }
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
                for kind in one_or_many(&node["@type"]).iter().filter_map(Value::as_str) {
                    evidence.entity(format, kind, &node);
                }
            } else {
                evidence
                    .unsupported
                    .insert("unsupported HTML scope or extraction limit");
            }
        }
    }
    let errors = scripts.iter().filter(|s| s.is_err()).count();
    json!({"schemaOrg":"30.1","googleSearchCentral":"2026-12-27","coverageVersion":2,"syntax":{"jsonParsed":scripts.len()-errors,"jsonErrors":errors,
        "html":"not-validated"},"entities":evidence.rows,"unsupported":evidence.unsupported,
        "truncated":evidence.truncated,"searchAppearance":"not-observed"})
}
