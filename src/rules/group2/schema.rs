pub(crate) mod appearance;
use super::*;
const PRODUCT_TYPES: &[&str] = &["Product", "ProductGroup"];
const COMMON: &[&str] = &[
    "Article",
    "NewsArticle",
    "BlogPosting",
    "Product",
    "Organization",
    "Person",
    "LocalBusiness",
    "WebPage",
    "WebSite",
    "BreadcrumbList",
    "FAQPage",
    "HowTo",
    "Recipe",
    "Event",
    "Review",
    "VideoObject",
    "ImageObject",
    "Course",
    "Book",
    "SoftwareApplication",
    "JobPosting",
];
fn schema_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
fn schema_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Number(n) => jsonld::javascript_number(n.as_f64().expect("finite JSON number")),
        Value::Array(v) => v
            .iter()
            .map(|v| {
                if v.is_null() {
                    String::new()
                } else {
                    schema_string(v)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
        _ => value.to_string(),
    }
}
struct FieldItem<'a> {
    kind: &'a Value,
    data: &'a Value,
}

fn one_or_many(value: &Value) -> &[Value] {
    value
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(value))
}
fn shallow_items<'a>(v: &'a Value, out: &mut Vec<FieldItem<'a>>) {
    if let Some(items) = v.as_array() {
        for item in items {
            shallow_items(item, out);
        }
        return;
    }
    if !v.is_object() {
        return;
    }
    if schema_truthy(&v["@type"]) {
        for kind in one_or_many(&v["@type"]) {
            out.push(FieldItem { kind, data: v });
        }
    }
    for item in v["@graph"].as_array().into_iter().flatten() {
        shallow_items(item, out);
    }
}
fn type_values<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    if let Some(items) = v.as_array() {
        for item in items {
            type_values(item, out);
        }
        return;
    }
    if !v.is_object() {
        return;
    }
    match &v["@type"] {
        Value::Array(types) => out.extend(types),
        Value::String(kind) if !kind.is_empty() => out.push(&v["@type"]),
        _ => {}
    }
    for item in v["@graph"].as_array().into_iter().flatten() {
        type_values(item, out);
    }
}
fn typed_items<'a>(v: &'a Value, out: &mut Vec<FieldItem<'a>>, object_graphs: &mut Vec<&'a Value>) {
    match v {
        Value::Array(values) => {
            for v in values {
                typed_items(v, out, object_graphs);
            }
        }
        Value::Object(object) => {
            match object.get("@graph") {
                Some(graph @ Value::Object(_)) => object_graphs.push(graph),
                Some(graph @ Value::Array(_)) => typed_items(graph, out, object_graphs),
                _ => {}
            }
            if schema_truthy(&v["@type"]) {
                for kind in one_or_many(&v["@type"]) {
                    out.push(FieldItem { kind, data: v });
                }
            }
            for (k, v) in object {
                if k != "@graph" && (v.is_array() || v.is_object()) {
                    typed_items(v, out, object_graphs);
                }
            }
        }
        _ => {}
    }
}
// Type-specific output can legitimately repeat evidence. Charge those copies
// separately from the parsed tree, before building any validation rows.
fn evidence_bytes(raw: &[FieldItem]) -> anyhow::Result<usize> {
    let mut total = 0u128;
    for group in raw.chunk_by(|a, b| std::ptr::eq(a.data, b.data)) {
        let data = group[0].data;
        let count = |kind: &str| group.iter().filter(|i| i.kind == kind).count() as u128;
        // Allow independent issue lists, validation slots and message copies.
        total += 4096 * group.len() as u128;
        if let Some(id) = data["@id"].as_str().map(str::trim)
            && !re("(?i)^https?://").is_match(id)
        {
            total += 6 * id.len() as u128 * group.len() as u128;
        }
        let fields = data
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| !k.starts_with('@'))
            .map(|k| k.len() as u128 + 96)
            .sum::<u128>();
        let checked = group
            .iter()
            .filter(|i| required_spec(&schema_string(i.kind)).is_some())
            .count() as u128;
        total += 4 * checked * fields;
        let products = PRODUCT_TYPES.iter().map(|kind| count(kind)).sum::<u128>();
        total += 1024 * products * one_or_many(&data["offers"]).len() as u128;
        total += 1024 * count("WebSite") * one_or_many(&data["potentialAction"]).len() as u128;
        let faq = count("FAQPage");
        if faq != 0 {
            for q in data["mainEntity"].as_array().into_iter().flatten() {
                let text = q["@type"].as_str().map_or(0, str::len) as u128
                    + q["acceptedAnswer"]["@type"].as_str().map_or(0, str::len) as u128;
                total += faq * (1024 + 6 * text);
            }
        }
        let ratings = count("AggregateRating");
        if ratings != 0 {
            total += ratings * 6 * value_string(&data["ratingValue"]).len() as u128;
        }
    }
    usize::try_from(total)
        .map_err(|_| anyhow::anyhow!("resource-exhausted: JSON-LD evidence size overflow"))
}

pub(super) fn run(ctx: &Context) -> Vec<Value> {
    let scripts = json_scripts(ctx);
    let mut raw = vec![];
    let mut object_graphs = vec![];
    for script in scripts.iter().flatten() {
        typed_items(script, &mut raw, &mut object_graphs);
    }
    // Type validators also expand object graphs. Include them in admission
    // without changing the array-only graph semantics of schema-entity-id.
    let entity_count = raw.len();
    while let Some(graph) = object_graphs.pop() {
        typed_items(graph, &mut raw, &mut object_graphs);
    }
    if !raw.is_empty() {
        let cache = ctx.json_ld.get().expect("parsed JSON-LD");
        cache.evidence.get_or_init(|| {
            ctx.reserve_tree("JSON-LD evidence", || evidence_bytes(&raw))
                .ok()
                .flatten()
        });
        if ctx.check_parser_memory().is_err() {
            return vec![];
        }
    }
    raw.truncate(entity_count);
    let all = items(ctx);
    let micro = ctx.count("[itemscope]");
    let rdfa = ctx.count("[typeof]");
    let mut formats = vec![];
    if !scripts.is_empty() {
        formats.push("JSON-LD")
    }
    if micro > 0 {
        formats.push("Microdata")
    }
    if rdfa > 0 {
        formats.push("RDFa")
    }
    let mut d = json!({"jsonLdCount":scripts.len(),"microdataCount":micro,"rdfaCount":rdfa});
    let presence = if formats.is_empty() {
        fail(
            "schema-present",
            "No structured data found on the page (JSON-LD, microdata, or RDFa)",
            d,
        )
    } else {
        d["formats"] = json!(formats);
        if scripts.is_empty() {
            d["recommendation"] = json!("JSON-LD is recommended over microdata and RDFa");
            warn(
                "schema-present",
                format!(
                    "Structured data found ({}), but consider using JSON-LD for better compatibility",
                    formats.join(", ")
                ),
                d,
            )
        } else {
            pass(
                "schema-present",
                format!("Structured data found: {}", formats.join(", ")),
                d,
            )
        }
    };
    let mut out = vec![presence];
    if scripts.is_empty() {
        for id in ["schema-valid", "schema-type", "schema-required-fields"] {
            out.push(not_measured(
                id,
                "No JSON-LD to check (schema-present reports its absence)",
                json!({"found":false}),
                "not-applicable",
            ));
        }
    } else {
        let valid = scripts.iter().filter(|v| v.is_ok()).count();
        let invalid = scripts.len() - valid;
        let mut d = json!({"totalScripts":scripts.len(),"validCount":valid,"invalidCount":invalid});
        if invalid > 0 {
            d["invalidScripts"] = json!(
                scripts
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| v
                        .as_ref()
                        .err()
                        .map(|e| json!({"scriptIndex":i,"error":e})))
                    .collect::<Vec<_>>()
            )
        }
        out.push(if invalid == 0 {
            pass(
                "schema-valid",
                format!("All {valid} JSON-LD script(s) contain valid JSON"),
                d,
            )
        } else if valid == 0 {
            fail(
                "schema-valid",
                format!("All {invalid} JSON-LD script(s) contain invalid JSON"),
                d,
            )
        } else {
            warn(
                "schema-valid",
                format!(
                    "{invalid} of {} JSON-LD script(s) contain invalid JSON",
                    scripts.len()
                ),
                d,
            )
        });
        let mut types = vec![];
        let mut with = 0;
        let mut without = 0;
        let mut shallow = vec![];
        for script in scripts.iter().flatten() {
            let mut found = vec![];
            type_values(script, &mut found);
            if found.is_empty() {
                without += 1
            } else {
                with += 1;
                types.extend(found)
            }
        }
        for script in scripts.iter().flatten() {
            shallow_items(script, &mut shallow);
        }
        let recognized: Vec<_> = types
            .iter()
            .filter(|value| value.as_str().is_some_and(|kind| COMMON.contains(&kind)))
            .cloned()
            .collect();
        let mut seen = HashSet::new();
        let mut seen_numbers = HashSet::new();
        let unique: Vec<_> = types
            .into_iter()
            .filter(|&t| {
                // Preserve first occurrence order and JS reference identity for
                // objects. JSON-LD parsing already normalizes negative zero.
                match t {
                    Value::Array(_) | Value::Object(_) => true,
                    Value::Number(n) => seen_numbers.insert(n.as_f64().map(f64::to_bits)),
                    _ => seen.insert(t),
                }
            })
            .collect();
        let mut d = json!({"totalScripts":scripts.len(),"scriptsWithType":with});
        if with == 0 || without > 0 || invalid > 0 {
            d["scriptsWithoutType"] = json!(without);
            d["parseErrors"] = json!(invalid)
        }
        if with > 0 {
            d["types"] = json!(unique);
            d["recognizedTypes"] = json!(recognized)
        }
        out.push(if with == 0 {
            fail(
                "schema-type",
                if invalid > 0 {
                    "Could not check @type - all JSON-LD scripts have parse errors"
                } else {
                    "No JSON-LD scripts contain a @type field"
                },
                d,
            )
        } else if without > 0 || invalid > 0 {
            warn(
                "schema-type",
                format!(
                    "{with} of {} JSON-LD script(s) have @type, found: {}",
                    scripts.len(),
                    unique
                        .iter()
                        .map(|v| if v.is_null() {
                            String::new()
                        } else {
                            schema_string(v)
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                d,
            )
        } else {
            pass(
                "schema-type",
                format!(
                    "All {with} JSON-LD script(s) have @type: {}",
                    unique
                        .iter()
                        .map(|v| if v.is_null() {
                            String::new()
                        } else {
                            schema_string(v)
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                d,
            )
        });
        out.push(required_fields(&shallow));
    }
    out.push(article(&all));
    out.push(breadcrumb(ctx, &all));
    out.push(faq(&all));
    out.push(local_business(&all));
    out.push(organization(&all));
    out.push(product(&all));
    out.push(review(&all));
    out.push(video(&all));
    out.push(website(ctx, &all));
    let mut identity = entity_id(ctx, raw);
    if ctx.rule_enabled("schema-entity-id") {
        let declarations = ctx.external_link_check["sameAs"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| same_as(ctx));
        let comparisons = evidence_comparisons(ctx, &all);
        let broken = declarations.iter().any(crate::external::broken_reference);
        let conflicts = identity_conflicts(ctx, &all);
        let name_conflict = conflicts.iter().any(|r| r["relationship"] == "same-entity");
        if !conflicts.is_empty() {
            identity["details"]["identityConflicts"] = Value::Array(conflicts);
        }
        let difference = name_conflict
            || comparisons
                .iter()
                .any(|pair| pair["relationship"] == "possible-difference");
        if !declarations.is_empty() {
            identity["details"]["sameAs"] = Value::Array(declarations);
        }
        if !comparisons.is_empty() {
            identity["details"]["comparisons"] = Value::Array(comparisons);
            identity["details"]["qualification"] = json!(
                "Visible candidates may describe a different office or entity. Confirm the relationship before editing."
            );
        }
        if broken || difference {
            identity["advisory"] = json!(true);
            identity["status"] = json!("warn");
            identity["message"] = json!(match (broken, difference) {
                (true, true) => "Review broken sameAs references and conflicting business details.",
                _ if name_conflict =>
                    "The same organization has different names in structured data. Check the recorded nodes.",
                (true, false) => "Review invalid or broken sameAs references.",
                _ =>
                    "Check whether the differing visible and structured details describe the same entity.",
            });
        } else if identity["status"] == "pass" && scripts.iter().any(Result::is_err) {
            identity = not_measured(
                "schema-entity-id",
                "Could not verify all entity identifiers because JSON-LD could not be parsed.",
                identity["details"].take(),
                "could-not-verify",
            );
        }
    }
    out.push(identity);
    let mut rating = rating_scope(ctx, &all);
    if ctx.rule_enabled("schema-rating-scope") {
        review_policy(ctx, &all, &mut rating);
    }
    out.push(rating);
    out.extend(entity_crawl(ctx));
    if let Some(diagnostic) = scripts
        .iter()
        .filter_map(|r| r.as_ref().err())
        .find(|e| e.starts_with(jsonld::SAFETY_PREFIX))
    {
        for row in &mut out {
            let id = row["ruleId"].as_str().unwrap_or("").to_owned();
            if id != "schema-present" {
                *row = not_measured(
                    &id,
                    diagnostic.clone(),
                    json!({"diagnostic":diagnostic,"pageUrl":ctx.url}),
                    "rule-error",
                );
            }
        }
    }
    out
}
fn required_spec(kind: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    Some(match kind {
        "Article" | "NewsArticle" | "BlogPosting" => (
            &["headline", "author", "datePublished"],
            &["image", "publisher", "dateModified", "description"],
        ),
        "Product" => (
            &["name"],
            &["image", "description", "offers", "aggregateRating", "brand"],
        ),
        "Organization" => (
            &["name"],
            &["url", "logo", "contactPoint", "sameAs", "address"],
        ),
        "LocalBusiness" => (
            &["name", "address"],
            &["telephone", "openingHours", "priceRange", "image", "geo"],
        ),
        "Person" => (&["name"], &["image", "jobTitle", "sameAs", "url"]),
        "WebSite" => (&["name", "url"], &["potentialAction", "publisher"]),
        "WebPage" => (&["name"], &["description", "breadcrumb", "mainEntity"]),
        "BreadcrumbList" => (&["itemListElement"], &[]),
        "FAQPage" => (&["mainEntity"], &[]),
        "HowTo" => (
            &["name", "step"],
            &["image", "totalTime", "estimatedCost", "supply", "tool"],
        ),
        "Recipe" => (
            &["name", "recipeIngredient", "recipeInstructions"],
            &["image", "author", "prepTime", "cookTime", "nutrition"],
        ),
        "Event" => (
            &["name", "startDate", "location"],
            &["endDate", "image", "description", "offers", "performer"],
        ),
        "Review" => (
            &["itemReviewed", "reviewRating", "author"],
            &["reviewBody", "datePublished"],
        ),
        "VideoObject" => (
            &["name", "thumbnailUrl", "uploadDate"],
            &["description", "contentUrl", "duration", "embedUrl"],
        ),
        "Course" => (&["name", "provider"], &["description", "offers"]),
        "JobPosting" => (
            &["title", "description", "datePosted", "hiringOrganization"],
            &[
                "validThrough",
                "employmentType",
                "jobLocation",
                "baseSalary",
            ],
        ),
        "SoftwareApplication" => (
            &["name"],
            &[
                "offers",
                "aggregateRating",
                "operatingSystem",
                "applicationCategory",
            ],
        ),
        _ => return None,
    })
}
pub(crate) fn check_markup(value: &Value) -> Result<Value, &'static str> {
    let kind = value["@type"].as_str().ok_or("Expected a single @type.")?;
    let (required, recommended) = required_spec(kind).ok_or("Unsupported schema type.")?;
    if value["@context"] != "https://schema.org" {
        return Err("Use https://schema.org as @context.");
    }
    if kind == "BreadcrumbList"
        && present(&value["itemListElement"])
        && value["itemListElement"].as_array().is_none_or(|items| {
            items.len() < 2
                || items.iter().enumerate().any(|(i, v)| {
                    v["@type"] != "ListItem" || v["position"] != i + 1 || !present(&v["name"])
                })
        })
    {
        return Err("Provide at least two named ListItems with positions starting at 1.");
    }
    Ok(json!({"missing":missing(value,required),"recommended":missing(value,recommended)}))
}

fn required_fields(all: &[FieldItem]) -> Value {
    let mut validations = vec![];
    let mut unknown = 0;
    let mut req = 0;
    let mut rec = 0;
    for i in all {
        if let Some((r, c)) = required_spec(&schema_string(i.kind)) {
            let fields: Vec<_> = i
                .data
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(key, value)| !key.starts_with('@') && present(value))
                        .map(|(key, _)| key.clone())
                        .collect()
                })
                .unwrap_or_default();
            let mr: Vec<_> = r
                .iter()
                .filter(|f| !fields.iter().any(|s| s == **f))
                .map(|s| s.to_string())
                .collect();
            let mc: Vec<_> = c
                .iter()
                .filter(|f| !fields.iter().any(|s| s == **f))
                .map(|s| s.to_string())
                .collect();
            req += mr.len();
            rec += mc.len();
            validations.push(json!({"type":i.kind,"missingRequired":mr,"missingRecommended":mc,"presentFields":fields}));
        } else {
            unknown += 1
        }
    }
    let n = validations.len();
    if n == 0 {
        return if unknown > 0 {
            warn(
                "schema-required-fields",
                format!("Found {unknown} schema type(s) that are not in the validation list"),
                json!({"typesChecked":0,"unknownTypes":unknown}),
            )
        } else {
            warn(
                "schema-required-fields",
                "No recognized schema.org types found to validate",
                json!({"typesChecked":0}),
            )
        };
    }
    let mut d = json!({"typesChecked":n,"totalMissingRequired":req,"totalMissingRecommended":rec});
    if req > 0 || rec > 0 {
        d["validations"]=json!(validations.iter().map(|v|json!({"type":v["type"],"missingRequired":v["missingRequired"],"missingRecommended":v["missingRecommended"]})).collect::<Vec<_>>());
    } else {
        d["validations"] = json!(
            validations
                .iter()
                .map(|v| json!({"type":v["type"],"presentFields":v["presentFields"]}))
                .collect::<Vec<_>>()
        );
    }
    if req > 0 {
        let issues: Vec<_> = validations
            .iter()
            .filter(|v| !v["missingRequired"].as_array().unwrap().is_empty())
            .map(|v| {
                format!(
                    "{}: missing {}",
                    schema_string(&v["type"]),
                    strings(&v["missingRequired"]).join(", ")
                )
            })
            .collect();
        fail(
            "schema-required-fields",
            format!(
                "{} type(s) missing required fields: {}",
                issues.len(),
                issues.join("; ")
            ),
            d,
        )
    } else if rec > 0 {
        d["recommendations"] = json!(
            validations
                .iter()
                .filter(|v| !v["missingRecommended"].as_array().unwrap().is_empty())
                .map(|v| format!(
                    "{}: consider adding {}",
                    schema_string(&v["type"]),
                    strings(&v["missingRecommended"]).join(", ")
                ))
                .collect::<Vec<_>>()
        );
        warn(
            "schema-required-fields",
            format!("All required fields present, but {rec} recommended field(s) missing"),
            d,
        )
    } else {
        pass(
            "schema-required-fields",
            format!("All {n} schema type(s) have required fields"),
            d,
        )
    }
}
fn article(all: &[Item]) -> Value {
    let a = by_type(
        all,
        &[
            "Article",
            "NewsArticle",
            "BlogPosting",
            "TechArticle",
            "ScholarlyArticle",
        ],
    );
    if a.is_empty() {
        return pass(
            "schema-article",
            "No Article schema found (not required)",
            json!({"articlesFound":0}),
        );
    }
    let mut issues = vec![];
    let mut warnings = vec![];
    for i in &a {
        let m = missing(i.data, &["headline", "author", "datePublished"]);
        if !m.is_empty() {
            issues.push(format!(
                "{}: missing required fields: {}",
                i.kind,
                m.join(", ")
            ))
        }
        if i.data["author"].is_string() {
            warnings.push(format!(
                "{}: author should be a Person or Organization object, not a plain string",
                i.kind
            ))
        }
        let m = missing(
            i.data,
            &[
                "image",
                "publisher",
                "dateModified",
                "description",
                "mainEntityOfPage",
            ],
        );
        if !m.is_empty() {
            warnings.push(format!(
                "{}: missing recommended fields: {}",
                i.kind,
                m.join(", ")
            ))
        }
    }
    if !issues.is_empty() {
        fail(
            "schema-article",
            format!("Article schema validation failed: {}", issues.join("; ")),
            json!({"articlesFound":a.len(),"issues":issues,"warnings":warnings}),
        )
    } else if !warnings.is_empty() {
        warn(
            "schema-article",
            format!("Article schema has warnings: {}", warnings.join("; ")),
            json!({"articlesFound":a.len(),"warnings":warnings}),
        )
    } else {
        pass(
            "schema-article",
            format!("All {} Article schema(s) have required fields", a.len()),
            json!({"articlesFound":a.len(),"articleTypes":a.iter().map(|i|i.kind.clone()).collect::<Vec<_>>()}),
        )
    }
}
fn breadcrumb(ctx: &Context, all: &[Item]) -> Value {
    let mut crumbs: Vec<(String, usize, Option<String>)> = by_type(all, &["BreadcrumbList"])
        .into_iter()
        .map(|i| {
            if !present(&i.data["itemListElement"]) {
                (
                    "JSON-LD".to_owned(),
                    0,
                    Some("BreadcrumbList missing itemListElement".to_owned()),
                )
            } else if let Some(a) = i.data["itemListElement"].as_array() {
                ("JSON-LD".to_owned(), a.len(), None)
            } else {
                (
                    "JSON-LD".to_owned(),
                    0,
                    Some("itemListElement should be an array".to_owned()),
                )
            }
        })
        .collect();
    for (syntax, selector, children) in [
        (
            "RDFa",
            "[typeof~=BreadcrumbList]",
            "[property~=itemListElement]",
        ),
        (
            "microdata",
            "[itemscope][itemtype$='/BreadcrumbList']",
            "[itemprop~=itemListElement]",
        ),
    ] {
        for e in ctx.select(selector) {
            let n = select_in(e, children).len();
            crumbs.push((
                syntax.to_owned(),
                n,
                if n == 0 {
                    Some(format!("BreadcrumbList ({syntax}) missing itemListElement"))
                } else {
                    None
                },
            ));
        }
    }
    let home = ctx.url.path() == "/" || ctx.url.path().is_empty();
    if crumbs.is_empty() {
        return if home {
            pass(
                "schema-breadcrumb",
                "Homepage - breadcrumb not required",
                json!({"isHomepage":true,"breadcrumbsFound":0}),
            )
        } else {
            warn(
                "schema-breadcrumb",
                "Non-homepage missing BreadcrumbList schema",
                json!({"isHomepage":false,"breadcrumbsFound":0,"pathname":ctx.url.path()}),
            )
        };
    }
    let mut syntax = vec![];
    let mut issues = vec![];
    for (s, n, p) in &crumbs {
        if !syntax.contains(s) {
            syntax.push(s.clone())
        }
        if let Some(p) = p {
            issues.push(p.clone())
        } else if *n < 2 {
            issues.push(format!(
                "BreadcrumbList should have at least 2 items, found {n}"
            ))
        }
    }
    let d = json!({"breadcrumbsFound":crumbs.len(),"syntax":syntax,"isHomepage":home});
    if issues.is_empty() {
        pass(
            "schema-breadcrumb",
            format!(
                "Valid BreadcrumbList schema found with proper structure ({})",
                syntax.join(", ")
            ),
            d,
        )
    } else {
        let mut d = d;
        d["issues"] = json!(issues);
        warn(
            "schema-breadcrumb",
            format!("BreadcrumbList validation issues: {}", issues.join("; ")),
            d,
        )
    }
}
fn faq(all: &[Item]) -> Value {
    let a = by_type(all, &["FAQPage"]);
    if a.is_empty() {
        return pass(
            "schema-faq",
            "No FAQPage schema found (not required)",
            json!({"faqPagesFound":0}),
        );
    }
    let mut issues = vec![];
    let mut total = 0;
    for i in &a {
        if !present(&i.data["mainEntity"]) {
            issues.push("FAQPage: missing mainEntity property".to_owned());
            continue;
        }
        let Some(qs) = i.data["mainEntity"].as_array() else {
            issues.push("FAQPage: mainEntity must be an array of Questions".to_owned());
            continue;
        };
        if qs.is_empty() {
            issues.push("FAQPage: mainEntity array is empty".to_owned());
            continue;
        }
        for (n, q) in qs.iter().enumerate() {
            let n = n + 1;
            if q["@type"] != "Question" {
                issues.push(format!(
                    "FAQPage Question #{n}: @type must be \"Question\", found \"{}\"",
                    q["@type"].as_str().unwrap_or("missing")
                ));
                continue;
            }
            if !q["name"].is_string() || !present(&q["name"]) {
                issues.push(format!(
                    "FAQPage Question #{n}: missing or empty \"name\" property (the question text)"
                ))
            }
            if !present(&q["acceptedAnswer"]) {
                issues.push(format!(
                    "FAQPage Question #{n}: missing \"acceptedAnswer\" property"
                ));
                continue;
            }
            let answer = &q["acceptedAnswer"];
            if answer["@type"] != "Answer" {
                issues.push(format!(
                    "FAQPage Question #{n}: acceptedAnswer @type must be \"Answer\", found \"{}\"",
                    answer["@type"].as_str().unwrap_or("missing")
                ))
            }
            if !answer["text"].is_string() || !present(&answer["text"]) {
                issues.push(format!(
                    "FAQPage Question #{n}: acceptedAnswer missing or empty \"text\" property"
                ))
            }
            total += 1
        }
    }
    if issues.is_empty() {
        pass(
            "schema-faq",
            format!("Valid FAQPage schema found with {total} question(s)"),
            json!({"faqPagesFound":a.len(),"questionsFound":total}),
        )
    } else {
        fail(
            "schema-faq",
            format!("FAQPage schema validation failed: {}", issues.join("; ")),
            json!({"faqPagesFound":a.len(),"issues":issues}),
        )
    }
}
fn local_business(all: &[Item]) -> Value {
    let a = by_type(
        all,
        &[
            "LocalBusiness",
            "Restaurant",
            "Store",
            "MedicalBusiness",
            "LegalService",
            "FinancialService",
            "RealEstateAgent",
            "Dentist",
            "Physician",
            "Attorney",
        ],
    );
    if a.is_empty() {
        return pass(
            "schema-local-business",
            "No LocalBusiness schema found (not required)",
            json!({"businessesFound":0}),
        );
    }
    let mut issues = vec![];
    let mut warnings = vec![];
    for i in &a {
        let m = missing(i.data, &["name", "address"]);
        if !m.is_empty() {
            issues.push(format!(
                "{}: missing required fields: {}",
                i.kind,
                m.join(", ")
            ))
        }
        if i.data["address"].is_string() {
            warnings.push(format!(
                "{}: address should be PostalAddress object, not string",
                i.kind
            ))
        } else if i.data["address"].is_object() {
            let m = missing(&i.data["address"], &["streetAddress", "addressLocality"]);
            if !m.is_empty() {
                warnings.push(format!(
                    "{}: address missing fields: {}",
                    i.kind,
                    m.join(", ")
                ))
            }
        }
        if i.data["geo"].is_object() {
            let m = missing(&i.data["geo"], &["latitude", "longitude"]);
            if !m.is_empty() {
                warnings.push(format!("{}: geo missing fields: {}", i.kind, m.join(", ")))
            }
        }
        let m = missing(
            i.data,
            &[
                "telephone",
                "openingHours",
                "geo",
                "priceRange",
                "image",
                "url",
            ],
        );
        if !m.is_empty() {
            warnings.push(format!(
                "{}: missing recommended fields: {}",
                i.kind,
                m.join(", ")
            ))
        }
    }
    let mut d = json!({"businessesFound":a.len()});
    if !issues.is_empty() {
        d["issues"] = json!(issues);
        d["warnings"] = json!(warnings);
        fail(
            "schema-local-business",
            format!(
                "LocalBusiness schema validation failed: {}",
                issues.join("; ")
            ),
            d,
        )
    } else if !warnings.is_empty() {
        d["warnings"] = json!(warnings);
        warn(
            "schema-local-business",
            format!("LocalBusiness schema has warnings: {}", warnings.join("; ")),
            d,
        )
    } else {
        d["businessTypes"] = json!(a.iter().map(|i| i.kind.clone()).collect::<Vec<_>>());
        pass(
            "schema-local-business",
            format!(
                "All {} LocalBusiness schema(s) have required fields",
                a.len()
            ),
            d,
        )
    }
}
fn organization(all: &[Item]) -> Value {
    let a = by_type(
        all,
        &[
            "Organization",
            "Corporation",
            "NGO",
            "GovernmentOrganization",
        ],
    );
    if a.is_empty() {
        return pass(
            "schema-organization",
            "No Organization schema found (not required)",
            json!({"found":false}),
        );
    }
    let mut warnings = vec![];
    for i in &a {
        let m = missing(i.data, &["name"]);
        if !m.is_empty() {
            return warn(
                "schema-organization",
                format!("Organization missing: {}", m.join(", ")),
                json!({"orgCount":a.len(),"missing":m}),
            );
        }
        if !present(&i.data["logo"]) {
            warnings.push("consider adding logo for brand visibility".to_owned())
        } else if i.data["logo"]
            .as_str()
            .is_some_and(|s| !s.starts_with("http"))
        {
            warnings.push("logo should be absolute URL".to_owned())
        }
        if !present(&i.data["sameAs"]) {
            warnings.push("consider adding sameAs with social media profiles".to_owned())
        }
        let m = missing(
            i.data,
            &["url", "logo", "sameAs", "contactPoint", "address"],
        );
        if !m.is_empty() {
            warnings.push(format!("consider adding {}", m.join(", ")))
        }
    }
    if warnings.is_empty() {
        pass(
            "schema-organization",
            format!("{} Organization schema(s) properly configured", a.len()),
            json!({"orgCount":a.len()}),
        )
    } else {
        warn(
            "schema-organization",
            "Organization schema valid with suggestions",
            json!({"orgCount":a.len(),"warnings":warnings}),
        )
    }
}
fn product(all: &[Item]) -> Value {
    let a = by_type(all, PRODUCT_TYPES);
    if a.is_empty() {
        return pass(
            "schema-product",
            "No Product schema found (not required)",
            json!({"found":false}),
        );
    }
    let mut issues = vec![];
    let mut warnings = vec![];
    for i in &a {
        let m = missing(i.data, &["name", "image"]);
        if !m.is_empty() {
            issues.push(format!("Product missing: {}", m.join(", ")))
        }
        if present(&i.data["offers"]) {
            let offers = one_or_many(&i.data["offers"]);
            for o in offers {
                if !o.is_object() {
                    continue;
                }
                for f in ["price", "priceCurrency", "availability"] {
                    if !present(&o[f]) || o[f] == 0 {
                        issues.push(format!("Offer missing {f}"))
                    }
                }
                if let Some(av) = o["availability"].as_str()
                    && !["InStock", "OutOfStock", "PreOrder", "BackOrder"]
                        .iter()
                        .any(|v| av.contains(v))
                {
                    warnings.push(
                        "availability should use schema.org ItemAvailability values".to_owned(),
                    )
                }
            }
        } else {
            issues.push("Product missing offers for the merchant listing profile".to_owned())
        }
        let m = missing(
            i.data,
            &[
                "description",
                "brand",
                "sku",
                "gtin",
                "aggregateRating",
                "review",
            ],
        );
        if !m.is_empty() {
            warnings.push(format!("consider adding {}", m.join(", ")))
        }
    }
    if !issues.is_empty() {
        fail(
            "schema-product",
            issues
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("; "),
            json!({"productCount":a.len(),"issues":issues,"warnings":warnings}),
        )
    } else if !warnings.is_empty() {
        warn(
            "schema-product",
            "Product schema valid with suggestions",
            json!({"productCount":a.len(),"warnings":warnings}),
        )
    } else {
        pass(
            "schema-product",
            format!("{} Product schema(s) properly configured", a.len()),
            json!({"productCount":a.len()}),
        )
    }
}
fn review(all: &[Item]) -> Value {
    let a = by_type(all, &["Review"]);
    let ratings = by_type(all, &["AggregateRating"]);
    if a.is_empty() && ratings.is_empty() {
        return pass(
            "schema-review",
            "No Review/AggregateRating schema found (not required)",
            json!({"found":false}),
        );
    }
    let mut issues = vec![];
    let mut warnings = vec![];
    for i in &a {
        for f in ["itemReviewed", "author"] {
            if !present(&i.data[f]) {
                issues.push(format!("Review missing {f}"))
            }
        }
        if !present(&i.data["reviewRating"]) {
            warnings.push("Review should include reviewRating".to_owned())
        } else if i.data["reviewRating"].is_object()
            && !present(&i.data["reviewRating"]["ratingValue"])
        {
            issues.push("reviewRating missing ratingValue".to_owned())
        }
    }
    for i in &ratings {
        if !present(&i.data["ratingValue"]) {
            issues.push("AggregateRating missing ratingValue".to_owned())
        }
        if !present(&i.data["reviewCount"]) && !present(&i.data["ratingCount"]) {
            issues.push("AggregateRating should have reviewCount or ratingCount".to_owned())
        }
        if !present(&i.data["bestRating"]) {
            warnings.push("AggregateRating should specify bestRating (default 5)".to_owned())
        }
    }
    let mut d = json!({"reviewCount":a.len(),"aggregateRatingCount":ratings.len()});
    if !issues.is_empty() {
        d["issues"] = json!(issues);
        d["warnings"] = json!(warnings);
        fail(
            "schema-review",
            issues
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("; "),
            d,
        )
    } else if !warnings.is_empty() {
        d["warnings"] = json!(warnings);
        warn("schema-review", "Review schema valid with suggestions", d)
    } else {
        pass(
            "schema-review",
            "Review/Rating schema properly configured",
            d,
        )
    }
}
fn video(all: &[Item]) -> Value {
    let a = by_type(all, &["VideoObject"]);
    if a.is_empty() {
        return pass(
            "schema-video",
            "No VideoObject schema found (not required)",
            json!({"found":false}),
        );
    }
    let mut issues = vec![];
    let mut warnings = vec![];
    for i in &a {
        let m = missing(i.data, &["name", "thumbnailUrl", "uploadDate"]);
        if !m.is_empty() {
            issues.push(format!("VideoObject missing: {}", m.join(", ")))
        }
        if i.data["thumbnailUrl"]
            .as_str()
            .is_some_and(|s| !s.starts_with("http"))
        {
            warnings.push("thumbnailUrl should be absolute URL".to_owned())
        }
        if i.data["duration"]
            .as_str()
            .is_some_and(|s| !s.starts_with("PT"))
        {
            warnings.push("duration should be ISO 8601 format (e.g., PT1M30S)".to_owned())
        }
        if i.data["uploadDate"]
            .as_str()
            .is_some_and(|s| !re(r"^\d{4}-\d{2}-\d{2}").is_match(s))
        {
            warnings.push("uploadDate should be ISO 8601 date format".to_owned())
        }
        let m = missing(
            i.data,
            &[
                "description",
                "contentUrl",
                "duration",
                "embedUrl",
                "interactionStatistic",
            ],
        );
        if !m.is_empty() {
            warnings.push(format!("consider adding {}", m.join(", ")))
        }
    }
    if !issues.is_empty() {
        fail(
            "schema-video",
            issues.join("; "),
            json!({"videoCount":a.len(),"issues":issues,"warnings":warnings}),
        )
    } else if !warnings.is_empty() {
        warn(
            "schema-video",
            "VideoObject valid with suggestions",
            json!({"videoCount":a.len(),"warnings":warnings}),
        )
    } else {
        pass(
            "schema-video",
            format!("{} VideoObject schema(s) properly configured", a.len()),
            json!({"videoCount":a.len()}),
        )
    }
}
fn website(ctx: &Context, all: &[Item]) -> Value {
    let a = by_type(all, &["WebSite"]);
    let home = ctx.url.path() == "/";
    if a.is_empty() {
        return if home {
            warn(
                "schema-website-search",
                "Homepage missing WebSite schema",
                json!({"isHomepage":true,"suggestion":"Add WebSite schema to identify your site name and canonical homepage."}),
            )
        } else {
            pass(
                "schema-website-search",
                "Non-homepage - WebSite schema not required here",
                json!({"isHomepage":false}),
            )
        };
    }
    let mut issues = vec![];
    let mut search = false;
    for i in &a {
        for f in ["name", "url"] {
            if !present(&i.data[f]) {
                issues.push(format!("WebSite missing {f}"))
            }
        }
        let acts = one_or_many(&i.data["potentialAction"]);
        for act in acts {
            if act["@type"] != "SearchAction" {
                continue;
            }
            search = true;
            if !present(&act["target"]) {
                issues.push("SearchAction missing target".to_owned())
            } else if let Some(t) = act["target"].as_str() {
                if !t.contains("{search_term_string}") {
                    issues
                        .push("SearchAction target should include {search_term_string}".to_owned())
                }
            } else if act["target"]["urlTemplate"]
                .as_str()
                .is_some_and(|s| !s.contains("{search_term_string}"))
            {
                issues
                    .push("SearchAction urlTemplate should include {search_term_string}".to_owned())
            }
            if !present(&act["query-input"]) && !present(&act["query"]) {
                issues.push("SearchAction missing query-input".to_owned())
            }
        }
    }
    if !issues.is_empty() {
        warn(
            "schema-website-search",
            issues.join("; "),
            json!({"websiteCount":a.len(),"hasSearchAction":search,"issues":issues}),
        )
    } else if !search {
        pass(
            "schema-website-search",
            "WebSite schema is present; SearchAction is optional",
            json!({"websiteCount":a.len(),"hasSearchAction":false}),
        )
    } else {
        pass(
            "schema-website-search",
            "WebSite schema with SearchAction properly configured",
            json!({"websiteCount":a.len(),"hasSearchAction":true}),
        )
    }
}
fn entity_id(ctx: &Context, raw: Vec<FieldItem>) -> Value {
    let mut all = vec![];
    for i in raw {
        if let Some(kind) = i.kind.as_str() {
            all.push(Item {
                kind: kind.into(),
                data: i.data,
            });
        } else if i.data["@id"].as_str().is_some_and(|s| !s.trim().is_empty()) {
            all.push(Item {
                kind: schema_string(i.kind),
                data: i.data,
            });
        } else {
            return not_measured(
                "schema-entity-id",
                "The check failed to run: type.endsWith is not a function",
                json!({"pageUrl":ctx.url}),
                "rule-error",
            );
        }
    }

    let mut missing = vec![];
    let mut relative = vec![];
    let mut seen = HashSet::new();
    for i in &all {
        let id = i.data["@id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(s) = id {
            if !seen.insert((i.kind.as_str(), s)) {
                continue;
            }
            if !re("(?i)^https?://").is_match(s) {
                relative.push(format!("{} @id {s}", i.kind))
            }
        } else if [
            "Organization",
            "Corporation",
            "NGO",
            "GovernmentOrganization",
            "NewsMediaOrganization",
            "OnlineStore",
            "LocalBusiness",
            "WebSite",
            "Person",
        ]
        .contains(&i.kind.as_str())
            || i.kind.ends_with("Organization")
            || i.kind.ends_with("Business")
        {
            missing.push(i.kind.clone())
        }
    }
    if missing.is_empty() && relative.is_empty() {
        pass(
            "schema-entity-id",
            "Schema entity identifiers are absolute, or no identity schema is present",
            json!({"missing":[],"relative":[]}),
        )
    } else {
        let mut parts = vec![];
        if !missing.is_empty() {
            parts.push(format!("{} missing @id", missing.join(", ")))
        }
        if !relative.is_empty() {
            parts.push(format!(
                "relative @id: {}",
                relative
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        }
        warn(
            "schema-entity-id",
            parts.join(". "),
            json!({"missing":missing,"relative":relative,"recommendation":"Give each Organization, WebSite, and Person one absolute @id, such as https://example.com/#organization, and reuse that URL on every page."}),
        )
    }
}
fn organization_type(kind: &str) -> bool {
    matches!(
        kind.rsplit(['/', ':']).next().unwrap_or(kind),
        "Organization"
            | "Corporation"
            | "LocalBusiness"
            | "Restaurant"
            | "Store"
            | "Hotel"
            | "MedicalBusiness"
            | "Dentist"
            | "ProfessionalService"
    )
}

fn phone_digits(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| match c {
            '0'..='9' => Some(c),
            '۰'..='۹' => char::from_digit(c as u32 - '۰' as u32, 10),
            '٠'..='٩' => char::from_digit(c as u32 - '٠' as u32, 10),
            _ => None,
        })
        .collect()
}

fn identity_conflicts(ctx: &Context, all: &[Item]) -> Vec<Value> {
    let mut sources = Vec::new();
    let mut conflicts = Vec::new();
    for (index, item) in all
        .iter()
        .enumerate()
        .filter(|(_, i)| organization_type(&i.kind))
        .take(32)
    {
        let Some(name) = item.data["name"]
            .as_str()
            .filter(|v| !v.trim().is_empty() && v.len() <= 512)
        else {
            continue;
        };
        let address = |key: &str| {
            item.data[key]
                .as_str()
                .filter(|v| !v.trim().is_empty() && v.len() <= 2048)
                .and_then(|v| ctx.document_url().join(v).ok())
                .filter(|url| matches!(url.scheme(), "http" | "https"))
        };
        let id = address("@id");
        let url = address("url");
        let folded = crate::context::fold_text(&crate::context::normalize_whitespace(name));
        let location = json!({"entity":index+1,"type":item.kind,"name":name,"id":id,"url":url});
        for (other_id, other_url, other_name, other) in &sources {
            if other_name == &folded || matches!((&id, other_id), (Some(a), Some(b)) if a != b) {
                continue;
            }
            let same = id.is_some() && other_id == &id;
            conflicts.push(json!({"field":"name","first":other,"second":location,
                "relationship":if same {"same-entity"} else {"ambiguous"},
                "reason":if same {"Both nodes use the same @id."} else if url.is_some() && other_url == &url {
                    "Shared URL without a matching @id. Check whether these names identify separate departments."
                } else {"No shared identifier. These names may belong to different organizations."}}));
            if conflicts.len() == 16 {
                return conflicts;
            }
        }
        sources.push((id, url, folded, location));
    }
    conflicts
}

fn evidence_comparisons(ctx: &Context, all: &[Item]) -> Vec<Value> {
    let mut rows = Vec::new();
    if !all.iter().any(|i| organization_type(&i.kind)) {
        return rows;
    }
    let hidden =
        Selector::parse("script,style,noscript,template,[hidden],[aria-hidden=true i]").unwrap();
    for (field, selector) in [
        (
            "telephone",
            "a[href^='tel:' i],[itemprop~=telephone],.tel,.p-tel,address,p,li",
        ),
        (
            "name",
            "[itemtype$='/Organization'] [itemprop~=name],[itemtype$='/LocalBusiness'] [itemprop~=name],header .brand,header .site-name,header [itemprop~=name],.org,.p-org",
        ),
    ] {
        let mut visible = Vec::new();
        for (index, e) in ctx.select(selector).into_iter().enumerate() {
            if hidden.matches(&e) || inside(e, &hidden) || e.select(&hidden).next().is_some() {
                continue;
            }
            let value = text(e);
            if value.is_empty() || value.chars().count() > 180 {
                continue;
            }
            if field == "telephone" {
                if matches!(e.value().name(), "p" | "li" | "address")
                    && !e
                        .attr("class")
                        .is_some_and(|v| v.split_whitespace().any(|c| matches!(c, "tel" | "p-tel")))
                    && e.attr("itemprop") != Some("telephone")
                    && !re(
                        r"(?i)^(?:\s*\+|.*(?:\b(?:tel(?:ephone)?|phone|call|mobile)\b|تلفن|تماس))",
                    )
                    .is_match(&value)
                {
                    continue;
                }
                let phones = re(r"(?u)\+?[0-9۰-۹٠-٩(][0-9۰-۹٠-٩. ()–-]{4,}[0-9۰-۹٠-٩]");
                visible.extend(
                    phones
                        .find_iter(&value)
                        .take(8 - visible.len())
                        .map(|phone| (index + 1, phone.as_str().to_owned())),
                );
            } else {
                visible.push((index + 1, value));
            }
            if visible.len() == 8 {
                break;
            }
        }
        if visible.is_empty() {
            continue;
        }
        let normalize = |s: &str| {
            if field == "telephone" {
                phone_digits(s)
            } else {
                crate::context::fold_text(s.split_whitespace().collect::<Vec<_>>().join(" ").trim())
            }
        };
        let ambiguous = all
            .iter()
            .filter(|i| organization_type(&i.kind) && !i.data[field].is_null())
            .count()
            > 1
            || visible
                .iter()
                .skip(1)
                .any(|(_, v)| normalize(v) != normalize(&visible[0].1));
        for (index, entity) in all
            .iter()
            .enumerate()
            .filter(|(_, i)| organization_type(&i.kind))
            .take(8)
        {
            for raw in one_or_many(&entity.data[field])
                .iter()
                .filter_map(Value::as_str)
                .take(4)
            {
                if raw.is_empty() || raw.len() > 512 {
                    continue;
                }
                let value = normalize(raw);
                let matched = visible
                    .iter()
                    .any(|(_, observed)| normalize(observed) == value);
                for (ordinal, observed) in &visible {
                    let other = normalize(observed);
                    if matched && other != value {
                        continue;
                    }
                    if field == "telephone" && (other.len() < 6 || value.len() < 6) {
                        continue;
                    }
                    rows.push(json!({"field":field,"schemaValue":raw,"schemaLocation":{"format":"JSON-LD","entity":index+1,"type":entity.kind,"id":entity.data["@id"].as_str().filter(|s|s.len()<=2048),"property":field},
                        "visibleValue":observed,"visibleLocation":{"selector":selector,"match":ordinal},
                        "relationship":if value==other{"match"}else if ambiguous{"ambiguous"}else{"possible-difference"}}));
                    if rows.len() == 16 {
                        return rows;
                    }
                }
            }
        }
    }
    rows
}

fn review_policy(ctx: &Context, all: &[Item], row: &mut Value) {
    let origin = ctx.document_url().origin();
    let mut evidence = Vec::new();
    for (index, entity) in all
        .iter()
        .enumerate()
        .filter(|(_, i)| organization_type(&i.kind))
        .take(32)
    {
        let Some(address) = entity.data["url"]
            .as_str()
            .or_else(|| entity.data["@id"].as_str())
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| ctx.document_url().join(s).ok())
            .filter(|u| u.origin() == origin)
        else {
            continue;
        };
        let property = if entity.data["aggregateRating"].is_object()
            || entity.data["aggregateRating"].is_array()
        {
            "aggregateRating"
        } else if entity.data["review"].is_object() || entity.data["review"].is_array() {
            "review"
        } else if all
            .iter()
            .filter(|i| matches!(i.kind.as_str(), "Review" | "AggregateRating"))
            .take(32)
            .any(|i| {
                let item = &i.data["itemReviewed"];
                std::ptr::eq(item, entity.data)
                    || entity.data["@id"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty() && (item == id || item["@id"] == id))
            })
        {
            "itemReviewed"
        } else {
            continue;
        };
        evidence.push(
            json!({"entity":index+1,"type":entity.kind,"address":address,"property":property}),
        );
        if evidence.len() == 8 {
            break;
        }
    }
    if !evidence.is_empty() {
        row["details"]["possibleSelfServing"] = Value::Array(evidence);
        row["details"]["policy"] = json!(
            "https://developers.google.com/search/docs/appearance/structured-data/review-snippet"
        );
        row["details"]["qualification"] = json!(
            "Google may exclude reviews about the site owner from review snippets. Same-origin identity suggests a relationship but does not prove editorial control."
        );
        row["message"] = json!(
            "Potential self-serving review markup. Check ownership and eligibility for review snippets."
        );
        row["status"] = json!("warn");
        row["advisory"] = json!(true);
    }
}

fn rating_scope(ctx: &Context, all: &[Item]) -> Value {
    let a = by_type(all, &["AggregateRating"]);
    if a.is_empty() {
        return pass(
            "schema-rating-scope",
            "No AggregateRating schema",
            json!({"ratings":0}),
        );
    }
    let mut issues = vec![];
    if re("(?i)/(privacy|terms|tos|legal|cookie|login|signin|cart|checkout|account)(/|$)")
        .is_match(ctx.url.path())
    {
        issues.push(format!("AggregateRating on {}", ctx.url.path()))
    }
    let text = visible(ctx, "");
    let invisible: Vec<_> = a
        .iter()
        .filter_map(|i| {
            let v = &i.data["ratingValue"];
            if v.is_null() {
                None
            } else {
                Some(value_string(v).trim().to_owned())
            }
        })
        .filter(|s| !s.is_empty() && !text.contains(s))
        .collect();
    if !invisible.is_empty() {
        issues.push(format!(
            "ratingValue {} is not in the visible text",
            invisible.join(", ")
        ))
    }
    if issues.is_empty() {
        pass(
            "schema-rating-scope",
            "AggregateRating is on-topic and visible",
            json!({"ratings":a.len()}),
        )
    } else {
        warn(
            "schema-rating-scope",
            issues.join("; "),
            json!({"ratings":a.len(),"recommendation":"Put AggregateRating only on the page the rating is about, and show the same ratingValue in the visible text."}),
        )
    }
}
fn absolute_identity(id: &str) -> bool {
    url::Url::parse(id).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
}

fn collect_defined_ids(value: &Value, defined: &mut HashSet<String>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_defined_ids(value, defined);
            }
        }
        Value::Object(object) => {
            // A bare node reference contains only @id. A node with an
            // ordinary property can define an identity without an @type.
            if let Some(id) = value["@id"].as_str().filter(|id| absolute_identity(id))
                && (present(&value["@type"]) || object.keys().any(|key| !key.starts_with('@')))
            {
                defined.insert(id.to_owned());
            }
            for (key, value) in object {
                if key != "@context" {
                    collect_defined_ids(value, defined);
                }
            }
        }
        _ => {}
    }
}

fn entity_crawl(ctx: &Context) -> Vec<Value> {
    let key = if ctx.rule_enabled("schema-entity-dangling") {
        "schema-entity-crawl-with-declarations"
    } else {
        "schema-entity-crawl"
    };
    match ctx.crawl_result(key, || Value::Array(entity_crawl_site(ctx))) {
        Value::Array(results) => results,
        _ => unreachable!("crawl entity results are an array"),
    }
}

fn entity_crawl_site(ctx: &Context) -> Vec<Value> {
    let ids = [
        "schema-entity-conflict",
        "schema-entity-dangling",
        "schema-entity-type-drift",
        "schema-entity-split",
    ];
    if ctx.peer_count() < 2 {
        return ids.iter().map(|id|not_measured(id,"Schema identity across pages needs a crawl of at least two pages — run with --crawl",Value::Null,"needs-crawl")).collect();
    }
    let (any, conflicts, missing_count, missing, drifts, splits) = site_query(ctx, |db| {
        db.execute_batch(
            "CREATE TABLE declared(id TEXT PRIMARY KEY) WITHOUT ROWID;
            CREATE TABLE refs(id TEXT UNIQUE);
            CREATE TABLE facts(kind TEXT,entity TEXT,datum TEXT,UNIQUE(kind,entity,datum));",
        )?;
        let mut fact = db.prepare("INSERT OR IGNORE INTO facts VALUES(?1,?2,?3)")?;
        let mut declare = db.prepare("INSERT OR IGNORE INTO declared VALUES(?1)")?;
        let mut refer = db.prepare("INSERT OR IGNORE INTO refs VALUES(?1)")?;
        let mut any = false;
        for p in ctx.peer_rows() {
            let c = ctx
                .peer_html(&p)
                .unwrap_or_default()
                .into_context(p["url"].as_str().unwrap_or(ctx.url.as_str()));
            let items = summary_items(&c);
            c.check_parser_memory()?;
            any |= !items.is_empty();
            if ctx.rule_enabled(ids[1]) {
                let mut declared = HashSet::new();
                for value in json_scripts(&c).iter().flatten() {
                    collect_defined_ids(value, &mut declared);
                }
                for id in declared {
                    declare.execute([id])?;
                }
            }
            let mut profiles = std::collections::BTreeMap::<&str, Vec<String>>::new();
            for item in &items {
                for key in [
                    "publisher",
                    "author",
                    "isPartOf",
                    "mainEntityOfPage",
                    "about",
                    "brand",
                    "provider",
                ] {
                    let v = &item.data[key];
                    for value in v
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or(std::slice::from_ref(v))
                    {
                        if let Some(id) = value
                            .as_str()
                            .or(value["@id"].as_str())
                            .filter(|id| absolute_identity(id))
                        {
                            refer.execute([id])?;
                        }
                    }
                }
                let Some(id) = item.data["@id"].as_str().filter(|id| absolute_identity(id)) else {
                    continue;
                };
                declare.execute([id])?;
                profiles.entry(id).or_default().push(item.kind.clone());
                if let Some(logo) = item.data["logo"]
                    .as_str()
                    .or(item.data["logo"]["url"].as_str())
                {
                    fact.execute(["logo", id, logo])?;
                }
                if let Some(phone) = item.data["telephone"].as_str() {
                    let phone = phone_digits(phone);
                    if phone.len() >= 6 {
                        fact.execute(["phone", id, &phone])?;
                    }
                }
                if (item.kind == "Person"
                    || item.kind.ends_with("Organization")
                    || item.kind.ends_with("Business"))
                    && let Some(name) = item.data["name"].as_str()
                {
                    let name = re(r"[^\p{L}\p{N}\p{M}\u{200c}\u{200d}]+")
                        .replace_all(&name.to_lowercase(), " ")
                        .trim()
                        .to_owned();
                    if !name.is_empty() {
                        fact.execute(["name", &name, id])?;
                    }
                }
            }
            for (id, mut profile) in profiles {
                profile.sort();
                profile.dedup();
                fact.execute(["type", id, &serde_json::to_string(&profile)?])?;
            }
        }
        let mut conflicts = crate::peers::evidence::Evidence::new(ctx);
        let mut drifts = crate::peers::evidence::Evidence::new(ctx);
        let mut splits = crate::peers::evidence::Evidence::new(ctx);
        let mut groups=db.prepare("SELECT entity,count(*) FROM facts WHERE kind=?1 GROUP BY entity HAVING count(*)>1 ORDER BY min(rowid)")?;
        let mut values =
            db.prepare("SELECT datum FROM facts WHERE kind=?1 AND entity=?2 ORDER BY rowid")?;
        for kind in ["logo", "phone", "type", "name"] {
            let mut rows = groups.query([kind])?;
            while let Some(row) = rows.next()? {
                let entity = row.get_ref(0)?.as_str()?;
                let count: usize = row.get(1)?;
                match kind {
                    "logo" => conflicts.push(&format!("{entity} has {count} logos"))?,
                    "phone" => conflicts.push(&format!("{entity} has {count} phone numbers"))?,
                    _ => {
                        let labels = if kind == "type" {
                            &mut drifts
                        } else {
                            &mut splits
                        };
                        labels.push(entity)?;
                        labels.extend(": ")?;
                        let mut entries = values.query([kind, entity])?;
                        let mut first = true;
                        while let Some(entry) = entries.next()? {
                            let value = entry.get_ref(0)?.as_str()?;
                            if !first {
                                labels.extend(if kind == "type" { " vs " } else { ", " })?;
                            }
                            first = false;
                            if kind == "type" {
                                labels.extend(
                                    &serde_json::from_str::<Vec<String>>(value)?.join(" + "),
                                )?;
                            } else {
                                labels.extend(value)?;
                            }
                        }
                    }
                }
            }
        }
        let conflicts = conflicts.finish(ids[0], "", 5)?;
        let drifts = drifts.finish(ids[2], "", 3)?;
        let splits = splits.finish(ids[3], "One name is published under more than one @id: ", 1)?;
        let mut missing = Vec::new();
        let mut missing_count = 0usize;
        let mut refs=db.prepare("SELECT id FROM refs WHERE NOT EXISTS(SELECT 1 FROM declared WHERE declared.id=refs.id) ORDER BY rowid")?;
        let mut rows = refs.query([])?;
        while let Some(row) = rows.next()? {
            missing_count += 1;
            if missing.len() < 10 {
                missing.push(row.get::<_, String>(0)?);
            }
        }
        Ok((any, conflicts, missing_count, missing, drifts, splits))
    });
    if !any {
        return ids
            .iter()
            .map(|id| {
                not_measured(
                    id,
                    "No structured data on the crawled pages to compare",
                    Value::Null,
                    "not-applicable",
                )
            })
            .collect();
    }
    let conflict = if conflicts.count == 0 {
        pass(
            ids[0],
            "Absolute @ids do not disagree on logo or telephone",
            json!({"conflicts":[]}),
        )
    } else {
        warn(
            ids[0],
            conflicts.message,
            json!({"conflicts":conflicts.data,"recommendation":"Use one logo and one telephone for each @id. Pages that describe the same entity should repeat the same values."}),
        )
    };
    let dangling = if missing.is_empty() {
        pass(
            ids[1],
            "Schema @id references resolve inside the crawl",
            json!({"missing":[]}),
        )
    } else {
        warn(
            ids[1],
            format!(
                "{} schema @id reference(s) are never declared: {}",
                missing_count,
                missing
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            json!({"missing":missing.iter().take(10).collect::<Vec<_>>(),"recommendation":"Declare the referenced entity on at least one crawled page, or point the reference at an @id that page already publishes."}),
        )
    };
    let drift = if drifts.count == 0 {
        pass(
            ids[2],
            "Absolute @ids keep a consistent @type",
            json!({"drifts":[]}),
        )
    } else {
        warn(
            ids[2],
            drifts.message,
            json!({"drifts":drifts.data,"recommendation":"Use a consistent set of types on pages that declare the same @id."}),
        )
    };
    let split = if splits.count == 0 {
        pass(
            ids[3],
            "Each named identity uses one absolute @id",
            json!({"splits":[]}),
        )
    } else {
        warn(
            ids[3],
            splits.message,
            json!({"splits":splits.data,"recommendation":"Pick one absolute @id for that name and reuse it everywhere."}),
        )
    };
    vec![conflict, dangling, drift, split]
}

#[cfg(test)]
mod evidence_tests {
    use super::*;
    #[test]
    fn business_evidence_qualifies_differences_and_review_ownership() {
        let ctx = Context::from_html(
            "https://example.org/",
            r#"<header><span class="brand">Acme Ltd</span></header>
          <a href="tel:1234567">123-4567</a><a href="tel:9876543">9876543</a>
          <script type="application/ld+json">[
            {"@type":"Organization","name":"Acme","url":"/","telephone":"1234567","aggregateRating":{"@type":"AggregateRating","ratingValue":5}},
            {"@type":"Product","url":"/p","review":{"@type":"Review"}},
            {"@type":"LocalBusiness","url":"https://other.example/","review":{"@type":"Review"}}
          ]</script>"#,
        );
        let rows = run(&ctx);
        let find = |id: &str| rows.iter().find(|r| r["ruleId"] == id).unwrap();
        let comparisons = &find("schema-entity-id")["details"]["comparisons"];
        assert_eq!(comparisons.as_array().unwrap().len(), 2);
        assert_eq!(comparisons[0]["relationship"], "match");
        assert_eq!(comparisons[1]["relationship"], "possible-difference");
        assert_eq!(comparisons[1]["visibleValue"], "Acme Ltd");
        let rating = find("schema-rating-scope");
        assert_eq!(rating["advisory"], true);
        let reviews = &rating["details"]["possibleSelfServing"];
        assert_eq!(reviews.as_array().unwrap().len(), 1);
        assert_eq!(reviews[0]["type"], "Organization");
    }
}

#[test]
fn authoring_uses_audit_requirements() {
    let data =
        json!({"@context":"https://schema.org","@type":"Article","author":"A","headline":"Title"});
    let checked = check_markup(&data).unwrap();
    assert_eq!(checked["missing"], json!(["datePublished"]));
    assert!(check_markup(&json!({"@type":"Product"})).is_err());
}
