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
            let Some(raw) = meta.value().attr(attr).filter(|v| v.len() <= 32) else {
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
            if name.starts_with("og:") {
                tags["hasOpenGraph"] = json!(true);
            }
            let key = if name == "og:image:url" {
                "og:image"
            } else if name == "twitter:image:src" {
                "twitter:image"
            } else {
                &name
            };
            if !TAGS.contains(&key)
                && !matches!(
                    key,
                    "viewport"
                        | "theme-color"
                        | "robots"
                        | "mobile-web-app-capable"
                        | "apple-mobile-web-app-capable"
                        | "apple-mobile-web-app-title"
                )
            {
                continue;
            }
            let value = meta.value().attr("content").unwrap_or("").trim();
            let item = &mut tags[key];
            let http = key.ends_with(":image") || key == "og:url";
            let invalid = http && !value.is_empty() && !valid_url(value);
            if !item.is_null() {
                item["duplicate"] = json!(true);
                if key == "og:image" {
                    if invalid || value.is_empty() || attr != "property" {
                        item["invalidAlternative"] = json!(true);
                    }
                    if let Some(images) = item["alternatives"].as_array_mut()
                        && images.len() < 7
                        && value.chars().nth(1024).is_none()
                    {
                        images.push(json!(value));
                    } else {
                        item["clipped"] = json!(true);
                    }
                    continue;
                }
                if item["value"] != value && item["other"].is_null() && item["clipped"] != true {
                    item["other"] = json!(super::super::compact_text(value, 1024));
                    item["otherSource"] = json!(format!("{attr}={raw}"));
                }
                continue;
            }
            *item = json!({"source":format!("{attr}={raw}"),"value":value.chars().take(1024).collect::<String>()});
            if key == "og:image" {
                item["alternatives"] = json!([]);
            }
            if item["value"] != value {
                item["clipped"] = json!(true);
            }
            if invalid {
                item["invalid"] = json!(true);
                if url::Url::parse(value).is_err()
                    && let Ok(url) = base.join(value)
                    && matches!(url.scheme(), "http" | "https")
                {
                    item["relative"] = json!(super::super::compact_text(url.as_str(), 1024));
                }
            }
        }
    }
    let canonicals = page.select("head link[rel~=canonical i]");
    if canonicals.len() > 1 || page.header("link").is_some() {
        let declarations: Vec<_> = canonicals
            .iter()
            .filter_map(|link| link.value().attr("href"))
            .map(|href| ("HTML", href))
            .chain(crate::rules::group1::header_canonicals(page).map(|href| ("HTTP Link", href)))
            .take(8)
            .map(|(source, href)| {
                let base = if source == "HTML" {
                    &base
                } else {
                    &page.document_url()
                };
                let safe = base.join(href).is_ok_and(|url| {
                    url.username().is_empty()
                        && url.password().is_none()
                        && matches!(url.scheme(), "http" | "https")
                });
                let path = if safe {
                    href.split(['?', '#']).next().unwrap_or("")
                } else {
                    "Invalid"
                };
                format!("{source} · {}", super::super::compact_text(path, 1024))
            })
            .collect();
        if !declarations.is_empty() {
            tags["canonicalSources"] = json!(declarations);
        }
    }
    tags
}

fn valid_url(value: &str) -> bool {
    !value.chars().any(char::is_whitespace)
        && value.split_once("://").is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
        })
        && url::Url::parse(value).is_ok_and(|url| {
            url.has_host() && url.username().is_empty() && url.password().is_none()
        })
}

pub(crate) fn assessment(tags: &Value) -> String {
    if !tags.is_object() {
        return "Not measured".into();
    }
    let mut problems = Vec::new();
    let mut state =
        if tags["hasOpenGraph"] != true && TAGS[..5].iter().all(|key| tags[*key].is_null()) {
            "Absent"
        } else {
            "Incomplete"
        };
    for key in ["og:title", "og:type", "og:image", "og:url"] {
        let item = &tags[key];
        let issue = if item.is_null() {
            "missing"
        } else if key != "og:image" && item["other"].is_string() {
            state = "Invalid";
            "conflicting"
        } else if text(item, "value").is_empty() {
            "empty"
        } else if item["clipped"] == true {
            if state != "Invalid" {
                state = "Insufficient evidence";
            }
            "clipped"
        } else if !text(item, "source").starts_with("property=")
            || item["invalidAlternative"] == true
            || matches!(key, "og:url" | "og:image") && !valid_url(text(item, "value"))
        {
            state = "Invalid";
            "invalid"
        } else {
            continue;
        };
        problems.push(format!("{key} {issue}"));
    }
    let mut summary = if problems.is_empty() {
        "Complete".to_owned()
    } else {
        format!("{state} · {}", problems.join(", "))
    };
    let description = &tags["og:description"];
    if description["other"].is_string() {
        summary.push_str("\nog:description conflicting (optional)");
    } else if text(description, "value").is_empty()
        || !text(description, "source").starts_with("property=")
    {
        summary.push_str("\nog:description recommended");
    }
    summary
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
        if let Some(images) = item["alternatives"].as_array() {
            for image in images.iter().filter_map(Value::as_str) {
                display.push_str(&format!("\nAdditional image · {image}"));
            }
        } else if let Some(other) = item["other"].as_str() {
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
    if key.starts_with("og:") && !text(item, "source").starts_with("property=") {
        flag("invalid");
        display.push_str("\nUse property= for Open Graph");
    }
    if item["invalid"] == true || item["relative"].is_string() {
        flag("invalid");
        display.push_str("\nExpected an absolute HTTP(S) URL");
    }
    if item["invalidAlternative"] == true {
        flag("invalid");
        display.push_str("\nInvalid additional image declaration");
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
            if filters.platform != Some("twitter") {
                cells.push(assessment(&row["socialMeta"]));
            }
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
                "Open Graph markup",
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
                "Open Graph markup",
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
    fn open_graph_assesses_only_recorded_markup() {
        let read = |head: &str| {
            capture(&Context::from_html(
                "https://example.org/",
                &format!("<head>{head}</head>"),
            ))
        };
        let summary = |head: &str| assessment(&read(head));
        assert!(summary("<meta property='og:site_name' content='Site'>").starts_with("Incomplete"));
        assert_eq!(
            read("<meta property='og:image:url' content='https://example.org/i'>")["og:image"]["value"],
            "https://example.org/i"
        );
        assert_eq!(assessment(&Value::Null), "Not measured");
        assert!(summary("<meta name='twitter:title' content='Hi'>").starts_with("Absent"));
        let head = "<meta property='og:title' content='سلام'><meta property='og:url' content='https://example.org/'>
          <meta property='og:image' content='https://example.org/1'><meta property='og:image' content='https://example.org/2'>
          <meta property='og:image' content='https://example.org/3'>";
        assert!(summary(head).starts_with("Incomplete · og:type missing"));
        let with_type = |value: &str| format!("{head}<meta property='og:type' content='{value}'>");
        assert!(summary(&with_type(" ")).contains("og:type empty"));
        let complete = with_type("custom:book");
        let tags = read(&complete);
        assert_eq!(assessment(&tags), "Complete\nog:description recommended");
        assert_eq!(
            tags["og:image"]["alternatives"].as_array().unwrap().len(),
            2
        );
        assert!(
            summary(&format!(
                "{complete}<meta property='og:title' content='Other'>"
            ))
            .contains("og:title conflicting")
        );
        assert!(
            summary(&complete.replace("https://example.org/3", "example.png"))
                .contains("og:image invalid")
        );
        assert!(
            summary(&complete.replace("property='og:type'", "name='og:type'"))
                .contains("og:type invalid")
        );
    }

    #[test]
    fn draft_evidence_keeps_competing_canonicals_and_marks_image_limits() {
        let images = "<meta property='og:image' content='https://example.org/a'>".repeat(9);
        let mut page = Context::from_html(
            "https://example.org/",
            &format!("<head><link rel='canonical' href='/a'>{images}</head>"),
        );
        page.headers.insert(
            "link".into(),
            "</b>; rel=canonical, </c>; rel=canonical".into(),
        );
        let tags = capture(&page);
        assert_eq!(
            tags["canonicalSources"],
            json!(["HTML · /a", "HTTP Link · /b", "HTTP Link · /c"])
        );
        assert!(assessment(&tags).contains("og:image clipped"));
        page.headers.insert(
            "link".into(),
            "</b?token=private>; rel=canonical, <https://u:private@site.test/>; rel=canonical"
                .into(),
        );
        assert!(
            !capture(&page)["canonicalSources"]
                .to_string()
                .contains("private")
        );
    }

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
