//! Read the recorded head only. No requests are made for image previews.
use super::*;
use crate::context::Context;

const TAGS: [&str; 9] = [
    "og:title",
    "og:description",
    "og:image",
    "og:type",
    "og:url",
    "twitter:card",
    "twitter:title",
    "twitter:description",
    "twitter:image",
];

pub(crate) fn capture(page: &Context) -> Value {
    let mut tags = json!({});
    let base = page.original_document_base();
    for meta in page.select("head meta[property], head meta[name]") {
        for attr in ["property", "name"] {
            let Some(raw) = meta.value().attr(attr).filter(|v| v.len() <= 24) else {
                continue;
            };
            if attr == "name"
                && meta
                    .value()
                    .attr("property")
                    .is_some_and(|property| raw.eq_ignore_ascii_case(property))
            {
                continue;
            }
            let name = raw.to_ascii_lowercase();
            let key = if name == "twitter:image:src" {
                "twitter:image"
            } else {
                &name
            };
            if !TAGS.contains(&key) {
                continue;
            }
            let value = meta.value().attr("content").unwrap_or("").trim();
            let item = &mut tags[key];
            if !item.is_null() {
                item["duplicate"] = json!(true);
                if item["value"] != value && item["other"].is_null() && item["clipped"] != true {
                    item["other"] = json!(super::super::compact_text(value, 1024));
                    item["otherSource"] = json!(format!("{attr}={raw}"));
                }
                continue;
            }
            *item = json!({"source":format!("{attr}={raw}"),"value":value.chars().take(1024).collect::<String>()});
            if item["value"] != value {
                item["clipped"] = json!(true);
            }
            if (key.ends_with(":image") || key == "og:url") && !value.is_empty() {
                match base.join(value) {
                    Ok(url) if matches!(url.scheme(), "http" | "https") => {
                        if url::Url::parse(value).is_err() {
                            item["relative"] =
                                json!(super::super::compact_text(url.as_str(), 1024));
                        }
                    }
                    _ => item["invalid"] = json!(true),
                }
            }
        }
    }
    tags
}

fn cell(tags: &Value, key: &str, problem: Option<&str>) -> (String, bool) {
    let mut matches = problem.is_none();
    let mut flag = |value| {
        matches |= problem == Some(value);
    };
    if !tags.is_object() {
        flag("unmeasured");
        return ("Not measured".into(), matches);
    }
    let mut item = &tags[key];
    let fallback = match key {
        "twitter:title" => "og:title",
        "twitter:description" => "og:description",
        "twitter:image" => "og:image",
        _ => "",
    };
    let mut label = "Explicit";
    if item.is_null() && !text(&tags[fallback], "value").is_empty() {
        item = &tags[fallback];
        label = "Fallback";
        flag("fallback");
    }
    let value = text(item, "value");
    if value.is_empty() {
        flag("missing");
        if item.is_null() {
            return ("Missing".into(), matches);
        }
        label = "Empty";
    }
    let mut display = format!("{label} · {}\n{value}", text(item, "source"));
    if item["clipped"] == true {
        display.push_str("… (clipped)");
    }
    if item["duplicate"] == true {
        flag("duplicate");
        if let Some(other) = item["other"].as_str() {
            // OG images are an ordered list, not conflicting singleton tags.
            let kind = if key == "og:image" || (label == "Fallback" && fallback == "og:image") {
                "Additional image"
            } else {
                flag("conflict");
                "Conflict"
            };
            display.push_str(&format!(
                "\n{kind} · {}\n{other}",
                text(item, "otherSource")
            ));
        } else {
            display.push_str("\nRepeated tag");
        }
    }
    if let Some(url) = item["relative"].as_str() {
        flag("relative");
        display.push_str(&format!("\nRelative URL → {url}"));
    }
    if item["invalid"] == true {
        flag("invalid");
        display.push_str("\nInvalid HTTP URL");
    }
    (display, matches)
}

pub(super) fn analyze(
    source: &Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
) -> Result<Insights> {
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE social (cells TEXT NOT NULL)")?;
    let mut population = 0usize;
    let mut members = 0usize;
    {
        let mut insert = db.prepare("INSERT INTO social VALUES (?)")?;
        source.visit("rows", |row| {
            population += 1;
            if !selection.matches(row) {
                return Ok(());
            }
            members += 1;
            let mut cells = vec![text(row, "url").to_owned()];
            let mut matched = false;
            for key in TAGS {
                if filters.platform.is_some_and(|p| !key.starts_with(p)) {
                    continue;
                }
                let (display, hit) = cell(&row["socialMeta"], key, filters.problem);
                matched |= hit;
                cells.push(display);
            }
            if matched {
                insert.execute([serde_json::to_string(&cells)?])?;
            }
            Ok(())
        })?;
    }
    Ok(Insights {
        db,
        budget: source.budget(),
        sql: "SELECT cells FROM social ORDER BY rowid",
        columns: match filters.platform {
            Some("og") => &[
                "URL",
                "og:title",
                "og:description",
                "og:image",
                "og:type",
                "og:url",
            ],
            Some("twitter") => &[
                "URL",
                "twitter:card",
                "twitter:title",
                "twitter:description",
                "twitter:image",
            ],
            _ => &[
                "URL",
                "og:title",
                "og:description",
                "og:image",
                "og:type",
                "og:url",
                "twitter:card",
                "twitter:title",
                "twitter:description",
                "twitter:image",
            ],
        },
        coverage: json!({"population":population,"members":members}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_meta_distinguishes_duplicates_fallbacks_and_unavailable_evidence() -> Result<()> {
        let page = Context::from_html(
            "https://example.org/",
            r#"<head><base href="/media/">
          <meta property="og:title" content="سلام"><meta property="og:title" content="سلام">
          <meta name="twitter:card" content="summary"><meta name="twitter:card" content="player">
          <meta property="og:image" content="image.png"><meta property="og:image" content="/other.png">
          <meta property="og:type" name="og:type" content="website"><meta property="og:url" content="https://example.org/">
          <meta property="og:description" content="世界"></head>"#,
        );
        let tags = capture(&page);
        assert!(!cell(&tags, "og:type", Some("duplicate")).1);
        assert!(
            cell(&tags, "twitter:title", Some("fallback"))
                .0
                .contains("سلام")
        );
        assert!(cell(&tags, "twitter:card", Some("conflict")).1);
        assert!(!cell(&tags, "og:title", Some("conflict")).1);
        assert!(cell(&tags, "og:title", Some("duplicate")).1);
        assert!(!cell(&tags, "og:image", Some("conflict")).1);
        assert!(
            cell(&tags, "og:image", Some("relative"))
                .0
                .contains("https://example.org/media/image.png")
        );
        let index = json!({"rows":[{"url":"https://example.org/","socialMeta":tags},
            {"url":"https://legacy.test/"},{"url":"https://blank.test/","socialMeta":{}}]});
        let source = Source::borrowed(&index).unwrap();
        let query = InventoryQuery::parse(|_| None)?;
        for (platform, problem, expected) in [
            ("twitter", "conflict", 1),
            ("og", "conflict", 0),
            ("og", "missing", 1),
            ("og", "unmeasured", 1),
            ("twitter", "fallback", 1),
        ] {
            let filters = Filters::parse("social", |k| match k {
                "platform" => Some(platform),
                "problem" => Some(problem),
                _ => None,
            })?;
            let data = analyze(&source, &query, &filters)?;
            assert_eq!(data.page(0, 1)?["total"], expected);
            let mut csv = Vec::new();
            data.csv(&mut csv)?;
            assert_eq!(
                csv::Reader::from_reader(csv.as_slice()).records().count(),
                expected
            );
        }
        Ok(())
    }
}
