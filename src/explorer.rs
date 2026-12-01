//! Crawl inventory shared by saved reports, the dashboard and CSV exports.
use crate::{context::Context, engine::AuditOptions};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

pub(crate) fn parse_seeds(input: &str, csv: bool) -> Result<(Vec<String>, Vec<Value>)> {
    let mut entries = Vec::new();
    if csv {
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(input.as_bytes());
        let mut column = 0;
        for (index, record) in reader.records().enumerate() {
            let record = record?;
            if index == 0 {
                if let Some(url_column) = record
                    .iter()
                    .position(|name| name.trim().eq_ignore_ascii_case("url"))
                {
                    column = url_column;
                    continue;
                }
            }
            entries.push((index + 1, record.get(column).unwrap_or("").to_owned()));
        }
    } else {
        entries.extend(
            input
                .lines()
                .enumerate()
                .filter(|(_, line)| !line.trim().is_empty())
                .map(|(index, line)| (index + 1, line.to_owned())),
        );
    }
    if entries.len() > 1000 {
        bail!("Enter at most 1,000 URL rows.");
    }
    let mut seen = BTreeSet::new();
    let mut valid = Vec::new();
    let mut invalid = Vec::new();
    for (line, raw) in entries {
        let raw = raw.trim().trim_start_matches('\u{feff}');
        match crate::context::validate_url(raw) {
            Ok(mut url) => {
                url.set_fragment(None);
                let url = url.to_string();
                if seen.insert(url.clone()) {
                    valid.push(url);
                }
            }
            Err(error) => invalid.push(json!({"row":line,"value":crate::storage::scrub_url(raw),"reason":error.to_string()})),
        }
    }
    Ok((valid, invalid))
}

pub(crate) fn capture(
    opts: &AuditOptions,
    pages: &[Context],
    excluded_pages: &[Context],
    records: &[Value],
    snapshot: &Value,
    coverage: &Value,
) -> Value {
    let normalize = |url: &str| {
        pages
            .first()
            .map_or_else(|| url.to_owned(), |page| page.normalize_site_url(url))
    };
    let pages_by_url: HashMap<_, _> = pages
        .iter()
        .chain(excluded_pages)
        .map(|page| (page.url.as_str(), page))
        .collect();
    let mut inventory = BTreeMap::new();
    let mut links = Vec::new();
    let mut inbound: HashMap<String, BTreeSet<&str>> = HashMap::new();
    let mut candidates = BTreeMap::<String, BTreeSet<&str>>::new();
    let mut sitemap_inventories = BTreeSet::new();
    let discover_sitemaps = coverage["discovery"]["sitemap"]["enabled"] == true;
    let discover_javascript = coverage["discovery"]["javascript"]["enabled"] == true;
    let discovery_measurements = &snapshot["_discoveryMeasurement"];
    for page in pages {
        let source = page.url.as_str();
        let source_key = normalize(source);
        let final_key = normalize(page.document_url().as_str());
        if !discover_sitemaps
            && sitemap_inventories.insert(std::sync::Arc::as_ptr(&page.sitemap_urls))
        {
            for url in page.sitemap_urls.iter() {
                candidates
                    .entry(normalize(url))
                    .or_default()
                    .insert("sitemap");
            }
        }
        let mut add_link = |target: String, anchor: &str, nofollow: bool, rendered: bool| {
            // Self and fragment links do not establish discovery by another page.
            if target != source_key && target != final_key {
                inbound.entry(target.clone()).or_default().insert(source);
            }
            let mut edge = json!({"sourceUrl":source,"targetUrl":target,"anchor":anchor,"linkType":if nofollow{"nofollow"}else{"follow"}});
            if rendered {
                edge["source"] = json!("javascript");
            }
            links.push(edge);
        };
        if discover_javascript {
            for link in page.raw_discovery_anchors() {
                if crate::context::validate_url(&link.href).is_ok() {
                    add_link(normalize(&link.href), &link.text, link.is_no_follow, false);
                }
            }
            for link in page.crawl_rendered_links.iter().flatten() {
                add_link(link.href.clone(), &link.text, link.is_no_follow, true);
            }
        } else {
            for link in page.links.iter().filter(|link| link.is_internal) {
                if let Ok(url) = crate::context::validate_url(&link.href) {
                    add_link(
                        normalize(url.as_str()),
                        &link.text,
                        link.is_no_follow,
                        false,
                    );
                }
            }
        }
    }
    for url in &opts.seed_urls {
        candidates
            .entry(normalize(url))
            .or_default()
            .insert("import");
    }
    let entry = normalize(&opts.url);
    let mut measured_aliases = HashMap::new();
    for record in records {
        let url = text(record, "url");
        if url.is_empty() {
            continue;
        }
        let page = pages_by_url.get(url).copied();
        let final_url = page.map(Context::document_url);
        let canonical = page
            .and_then(crate::site::canonical)
            .filter(|url| crate::context::validate_url(url).is_ok());
        let final_status = record["statusCode"].as_u64().filter(|code| *code > 0);
        let status = page
            .and_then(|p| p.redirect_chain.first())
            .and_then(|hop| {
                hop["status"]
                    .as_u64()
                    .or_else(|| hop["statusCode"].as_u64())
            })
            .or(final_status);
        let disallowed = record["blocked"] == true
            || page.is_some_and(|page| {
                !crate::engine::robots_allowed(
                    page.robots_txt.as_deref().unwrap_or(""),
                    &page.url,
                    "Googlebot",
                )
            });
        let reason = if disallowed {
            "robots-blocked"
        } else if final_status.is_none() {
            "not-fetched"
        } else if status != final_status
            || final_url
                .as_ref()
                .is_some_and(|dest| normalize(dest.as_str()) != normalize(url))
        {
            "redirect"
        } else {
            page_indexability(final_status, page, canonical.as_deref(), url, &normalize)
        };
        if let Some(final_url) = final_url
            .as_ref()
            .map(|url| normalize(url.as_str()))
            .filter(|final_url| final_url != url && discovery_measurements[final_url] == "measured")
        {
            let indexability = page_indexability(
                final_status,
                page,
                canonical.as_deref(),
                &final_url,
                &normalize,
            );
            measured_aliases.insert(
                final_url.clone(),
                json!({
                    "url":final_url,"status":final_status,"finalStatus":final_status,
                    "finalUrl":final_url,"canonical":canonical,"indexability":indexability,
                    "depth":snapshot["_depthByUrl"][&final_url]
                }),
            );
        }
        let mut sources: BTreeSet<_> = rows(&record["discoverySources"])
            .iter()
            .filter_map(Value::as_str)
            .collect();
        sources.extend(
            rows(&snapshot["_discoverySources"][url])
                .iter()
                .filter_map(Value::as_str),
        );
        sources.extend(
            candidates
                .get(&normalize(url))
                .into_iter()
                .flatten()
                .copied(),
        );
        if sources.is_empty() && normalize(url) == entry {
            sources.insert("entry");
        }
        inventory.insert(url.to_owned(), json!({
            "url":url, "status":status, "finalStatus":final_status,
            "finalUrl":final_url.as_ref().map(|u|u.as_str()).or_else(|| record["finalUrl"].as_str()),
            "canonical":canonical, "indexability":reason, "sources":sources, "depth":record["depth"],
            "error":record["error"]
        }));
    }
    for (url, sources) in &candidates {
        inventory
            .entry(url.clone())
            .or_insert_with(|| json!({"url":url,"indexability":"not-fetched","sources":sources}));
    }
    if let Some(discovery) = snapshot["_discoverySources"].as_object() {
        let from = pages.iter().find(|p| p.url.as_str() == entry);
        let matcher = from
            .and_then(|page| page.robots_txt.as_deref())
            .map(|body| crate::crawler::RobotsMatcher::for_product(body, "Googlebot"));
        for (url, sources) in discovery {
            if !inventory.contains_key(url)
                && rows(sources).iter().all(|source| source == "redirect")
            {
                continue;
            }
            let row = inventory.entry(url.clone()).or_insert_with(|| {
                if let Some(alias) = measured_aliases.remove(url) {
                    return alias;
                }
                let blocked = matcher.as_ref().is_some_and(|robots| !robots.is_allowed(url));
                json!({"url":url,"indexability":if blocked{"robots-blocked"}else{"not-fetched"},"depth":snapshot["_depthByUrl"][url]})
            });
            let known: BTreeSet<_> = rows(&row["sources"])
                .iter()
                .chain(rows(sources))
                .filter_map(Value::as_str)
                .collect();
            row["sources"] = json!(known);
            if let Some(state) = discovery_measurements[url].as_str() {
                row["measurement"] = json!(state);
                if row["status"].is_null() && state == "robots-blocked" {
                    row["indexability"] = json!("robots-blocked");
                }
            }
        }
    }
    for row in inventory.values_mut() {
        let url = normalize(text(row, "url"));
        let parents = inbound.get(&url);
        row["inlinkCount"] = json!(parents.map_or(0, BTreeSet::len));
        row["orphanCandidate"] = json!(
            (url != entry || !opts.seed_urls.is_empty())
                && (candidates.contains_key(&url)
                    || rows(&snapshot["_discoverySources"][&url])
                        .iter()
                        .any(|source| source == "sitemap")
                        && matches!(
                            discovery_measurements[&url].as_str(),
                            Some("measured" | "not-fetched" | "fetch-failed")
                        ))
                && parents.is_none()
                && coverage["measured"].as_u64().unwrap_or(0) > 0
        );
    }
    let mut result = json!({
        "rows":inventory.into_values().collect::<Vec<_>>(), "links":links, "invalidRows":opts.invalid_seeds,
        "scope":{"entry":opts.url,"seeds":opts.seed_urls,"mode":if opts.seed_urls.is_empty(){"linked"}else{"list"}},
        "coverage":{"attempted":coverage["attempted"],"measured":coverage["measured"],"notFetched":coverage["notFetched"]}
    });
    if let Some(discovery) = coverage.get("discovery") {
        result["coverage"]["discovery"] = discovery.clone();
    }
    result
}

fn page_indexability(
    status: Option<u64>,
    page: Option<&Context>,
    canonical: Option<&str>,
    url: &str,
    normalize: &impl Fn(&str) -> String,
) -> &'static str {
    if !status.is_some_and(|code| (200..300).contains(&code)) {
        "http-status"
    } else if page.is_some_and(|page| {
        crate::engine::google_directives(page)
            .iter()
            .any(|directive| directive == "noindex" || directive == "none")
    }) {
        "noindex"
    } else if canonical.is_some_and(|target| normalize(target) != normalize(url)) {
        "canonical-elsewhere"
    } else if page.is_none_or(|page| {
        page.html.trim().is_empty()
            || page.header("content-type").is_some_and(|value| {
                !matches!(
                    value
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "text/html" | "application/xhtml+xml" | ""
                )
            })
    }) {
        "non-html"
    } else {
        "indexable"
    }
}

pub(crate) fn filtered<'a>(
    inventory: &'a Value,
    mut param: impl FnMut(&str) -> Option<&'a str>,
) -> Vec<&'a Value> {
    let status = param("status").unwrap_or_default();
    let indexability = param("indexability").unwrap_or_default();
    let canonical = param("canonical").unwrap_or_default().to_lowercase();
    let path = param("path").unwrap_or_default();
    let source = param("source").unwrap_or_default();
    let orphans = param("orphans") == Some("true");
    rows(&inventory["rows"])
        .iter()
        .filter(|row| {
            (status.is_empty()
                || row["status"]
                    .as_u64()
                    .is_some_and(|code| code.to_string() == status))
                && (indexability.is_empty() || row["indexability"] == indexability)
                && (canonical.is_empty()
                    || text(row, "canonical").to_lowercase().contains(&canonical))
                && (path.is_empty()
                    || url::Url::parse(text(row, "url")).is_ok_and(|url| url.path().contains(path)))
                && (source.is_empty() || rows(&row["sources"]).iter().any(|value| value == source))
                && (!orphans || row["orphanCandidate"] == true)
        })
        .collect()
}

pub(crate) fn page(inventory: &Value, url: &str) -> Option<Value> {
    let row = rows(&inventory["rows"])
        .iter()
        .find(|row| row["url"] == url)?;
    let inlinks = rows(&inventory["links"])
        .iter()
        .filter(|link| link["targetUrl"] == url)
        .collect::<Vec<_>>();
    let outlinks = rows(&inventory["links"])
        .iter()
        .filter(|link| link["sourceUrl"] == url)
        .collect::<Vec<_>>();
    Some(json!({"row":row,"inlinks":inlinks,"outlinks":outlinks}))
}

const COLUMNS: [&str; 10] = [
    "url",
    "status",
    "finalUrl",
    "finalStatus",
    "canonical",
    "indexability",
    "sources",
    "depth",
    "inlinkCount",
    "orphanCandidate",
];

pub(crate) fn csv(inventory: &Value, selected: &[&Value], broken: bool) -> Result<Vec<u8>> {
    fn field(value: &Value) -> String {
        let value = match value {
            Value::Null => String::new(),
            Value::String(value) => value.clone(),
            Value::Array(values) => values
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            _ => value.to_string(),
        };
        if value.starts_with(['\t', '\r', '\n'])
            || value
                .trim_start()
                .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        {
            return format!("'{value}");
        }
        value
    }
    let mut writer = csv::Writer::from_writer(vec![]);
    if broken {
        let columns = ["sourceUrl", "targetUrl", "anchor", "linkType"];
        writer.write_record(columns)?;
        let targets: BTreeSet<_> = selected
            .iter()
            .filter(|row| {
                row["finalStatus"]
                    .as_u64()
                    .and_then(|status| u16::try_from(status).ok())
                    .is_some_and(crate::rules::group3::is_broken_internal_status)
            })
            .map(|row| text(row, "url"))
            .collect();
        for link in rows(&inventory["links"])
            .iter()
            .filter(|link| targets.contains(text(link, "targetUrl")))
        {
            writer.write_record(columns.map(|key| field(&link[key])))?;
        }
    } else {
        writer.write_record(COLUMNS)?;
        for row in selected {
            writer.write_record(COLUMNS.map(|key| field(&row[key])))?;
        }
    }
    Ok(writer.into_inner()?)
}

pub(crate) fn comparison(before: &Value, after: &Value, prior_run: &Value, run: &Value) -> Value {
    let index = |inventory: &Value| {
        rows(&inventory["rows"])
            .iter()
            .map(|row| (text(row, "url").to_owned(), row.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let previous = index(before);
    let current = index(after);
    let inbound = |inventory: &Value| {
        let mut index = BTreeMap::<String, BTreeSet<(String, String, String)>>::new();
        for link in rows(&inventory["links"]) {
            index
                .entry(text(link, "targetUrl").to_owned())
                .or_default()
                .insert((
                    text(link, "sourceUrl").to_owned(),
                    text(link, "anchor").to_owned(),
                    text(link, "linkType").to_owned(),
                ));
        }
        index
    };
    let old_inbound = inbound(before);
    let new_inbound = inbound(after);
    let added = current
        .keys()
        .filter(|url| !previous.contains_key(*url))
        .collect::<Vec<_>>();
    let removed = previous
        .keys()
        .filter(|url| !current.contains_key(*url))
        .collect::<Vec<_>>();
    let changed = current.iter().filter_map(|(url, now)| {
        let old = previous.get(url)?;
        let mut fields = serde_json::Map::new();
        for key in ["status","finalStatus","finalUrl","canonical","indexability"] {
            if old[key] != now[key] {
                fields.insert(key.into(),json!({"before":old[key],"after":now[key]}));
            }
        }
        let a = old_inbound.get(url);
        let b = new_inbound.get(url);
        if a != b {
            let evidence = |links: Option<&BTreeSet<(String,String,String)>>| {
                links.into_iter().flatten().map(|(source,anchor,kind)| json!({"sourceUrl":source,"anchor":anchor,"linkType":kind})).collect::<Vec<_>>()
            };
            fields.insert("inlinks".into(), json!({"before":evidence(a),"after":evidence(b)}));
        }
        (!fields.is_empty()).then(|| json!({"url":url,"fields":fields}))
    }).collect::<Vec<_>>();
    let settings = crate::storage::compare_run_profiles(prior_run, run);
    json!({"added":added,"removed":removed,"changed":changed,"scopeChanged":before["scope"]!=after["scope"],"settings":settings,
        "coverage":{"before":before["coverage"],"after":after["coverage"]}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_urls_deduplicate_fragments_and_report_bad_rows() {
        let (urls, invalid) = parse_seeds(
            "Label,URL\r\n\"With a, comma\",https://example.com/page\r\nDuplicate,https://example.com/page#anchor\r\nBad,javascript:void(0)\r\nMissing,\r\n",
            true,
        ).unwrap();
        assert_eq!(urls, ["https://example.com/page"]);
        let numbers: Vec<_> = invalid
            .iter()
            .map(|row| row["row"].as_u64().unwrap())
            .collect();
        assert_eq!(numbers, [4, 5]);
    }

    #[test]
    fn pasted_urls_keep_order_and_remove_credentials_from_invalid_evidence() {
        let (urls, invalid) = parse_seeds(
            " https://example.com/b\nhttps://example.com/b#anchor\nhttps://example.com/a\nhttps://user:password@example.com/\n",
            false,
        ).unwrap();
        assert_eq!(urls, ["https://example.com/b", "https://example.com/a"]);
        assert_eq!(invalid[0]["row"], 4);
        assert_eq!(invalid[0]["value"], "https://example.com/");
    }

    #[test]
    fn broken_link_csv_preserves_quoted_unicode_and_defuses_formulas() {
        let source = "https://example.com/a";
        let target = "https://example.com/missing";
        let anchors = [
            "فارسی, \"نقل قول\"\nСтрока",
            "=SUM(1,2)",
            " +1",
            "-1",
            "@command",
            "\tplain",
        ];
        let inventory = json!({
            "rows":[{"url":target,"status":404,"finalStatus":404},{"url":"https://example.com/healthy","status":200,"finalStatus":200}],
            "links":anchors.map(|anchor| json!({"sourceUrl":source,"targetUrl":target,"anchor":anchor,"linkType":"follow"}))
        });
        let selected = filtered(&inventory, |key| (key == "status").then_some("404"));
        assert_eq!(selected.len(), 1);
        let bytes = csv(&inventory, &selected, true).unwrap();
        let mut reader = csv::Reader::from_reader(bytes.as_slice());
        let actual: Vec<_> = reader
            .records()
            .map(|row| row.unwrap().get(2).unwrap().to_owned())
            .collect();
        assert_eq!(
            actual,
            [
                anchors[0],
                "'=SUM(1,2)",
                "' +1",
                "'-1",
                "'@command",
                "'\tplain"
            ]
        );
    }

    #[test]
    fn broken_link_csv_matches_internal_link_rule_statuses() {
        let statuses = [200, 403, 404, 410, 429, 500, 503];
        let rows = statuses.map(|status| {
            json!({"url":format!("https://example.com/{status}"),"status":status,"finalStatus":status})
        });
        let links = rows.each_ref().map(|row| {
            json!({"sourceUrl":"https://example.com/","targetUrl":row["url"],"anchor":"Reference","linkType":"follow"})
        });
        let inventory = json!({"rows":rows,"links":links});
        let read_targets = |selected: Vec<&Value>| {
            let bytes = csv(&inventory, &selected, true).unwrap();
            csv::Reader::from_reader(bytes.as_slice())
                .records()
                .map(|row| row.unwrap().get(1).unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            read_targets(filtered(&inventory, |_| None)),
            [
                "https://example.com/404",
                "https://example.com/410",
                "https://example.com/500"
            ]
        );
        assert_eq!(
            read_targets(filtered(&inventory, |key| (key == "status").then_some("410"))),
            ["https://example.com/410"]
        );
    }

    #[test]
    fn comparison_reports_canonical_status_indexability_and_changed_inbound_edges() {
        let a = "https://example.com/a";
        let b = "https://example.com/b";
        let before = json!({"rows":[{"url":a,"status":404,"finalStatus":404,"canonical":null,"indexability":"http-status"},{"url":b}],
            "links":[{"sourceUrl":b,"targetUrl":a,"anchor":"Open","linkType":"nofollow"}],
            "scope":{"mode":"linked"}});
        let after = json!({"rows":[{"url":a,"status":200,"finalStatus":200,"canonical":b,"indexability":"canonical-elsewhere"}],
            "links":[],"scope":{"mode":"list","seeds":[a]}});
        let report = comparison(
            &before,
            &after,
            &json!({"maxPages":2}),
            &json!({"maxPages":1}),
        );
        assert_eq!(report["scopeChanged"], true);
        assert_eq!(report["removed"], json!([b]));
        assert_eq!(
            report["changed"][0]["fields"]["status"],
            json!({"before":404,"after":200})
        );
        assert_eq!(report["changed"][0]["fields"]["canonical"]["after"], b);
        assert_eq!(
            report["changed"][0]["fields"]["indexability"]["after"],
            "canonical-elsewhere"
        );
        assert_eq!(
            report["changed"][0]["fields"]["inlinks"]["before"][0]["sourceUrl"],
            b
        );
        assert_eq!(
            report["changed"][0]["fields"]["inlinks"]["after"],
            json!([])
        );
        assert_eq!(report["settings"][0]["option"], "page limit");
    }
}
