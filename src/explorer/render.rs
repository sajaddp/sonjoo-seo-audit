use super::*;
use crate::context::{discovery_base, discovery_links};
use scraper::{Html, Selector};

fn snapshots(doc: &Html, url: &url::Url) -> Option<[Vec<String>; 6]> {
    let base = discovery_base(doc, url);
    let mut groups = [const { Vec::new() }; 6];
    for (i, (selector, attr)) in [
        ("meta[name=robots i]", "content"),
        ("link[rel~=canonical i]", "href"),
        ("title", ""),
        ("meta[name=description i]", "content"),
    ]
    .into_iter()
    .enumerate()
    {
        for node in doc.select(&Selector::parse(selector).ok()?) {
            if groups[i].len() == 32 {
                return None;
            }
            let text = if attr.is_empty() {
                crate::context::trimmed_text(node).into_owned()
            } else {
                node.value()
                    .attr(attr)
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            let text = match i {
                0 => {
                    let mut tokens = text
                        .split([',', ' '])
                        .filter(|t| !t.is_empty())
                        .map(str::to_ascii_lowercase)
                        .collect::<Vec<_>>();
                    tokens.sort();
                    tokens.join(", ")
                }
                1 => base.join(&text).map(String::from).unwrap_or(text),
                _ => text.split_whitespace().collect::<Vec<_>>().join(" "),
            };
            groups[i].push(text);
        }
    }
    let mut bytes = 0;
    for (mut target, _) in discovery_links(doc, base) {
        bytes += target.as_str().len();
        if bytes > 256 * 1024 {
            return None;
        }
        target.set_fragment(None);
        let i = if target.host_str() == url.host_str() {
            4
        } else {
            5
        };
        groups[i].push(target.into());
    }
    for items in &mut groups {
        items.sort();
    }
    Some(groups)
}

fn preview(group: &[String], urls: bool) -> Value {
    let values: Vec<_> = group
        .iter()
        .take(3)
        .map(|v| {
            if urls {
                url::Url::parse(v)
                    .ok()
                    .and_then(detail::evidence_url)
                    .map(|(s, _)| compact_text(&s, 120))
                    .unwrap_or_else(|| "Invalid URL".into())
            } else {
                compact_text(v, 120)
            }
        })
        .collect();
    json!({"count":group.len(),"examples":values})
}

pub(super) fn compare(page: &Context) -> Value {
    let diagnostics = page.render_diagnostics.as_ref().unwrap_or(&Value::Null);
    if diagnostics["renderError"].is_string() || diagnostics["captureState"] == "timeout" {
        return json!("Failed");
    }
    let Some(html) = &page.rendered_html else {
        return json!("Missing");
    };
    let url = page.document_url();
    if page.status != 200
        || page.rendered_document_url().as_ref() != Some(&url)
        || html.trim().is_empty()
        || diagnostics["documentStatus"]
            .as_u64()
            .is_some_and(|s| s != 200)
    {
        return json!("Incomplete");
    }
    let (Some(before), Some(after)) = (
        snapshots(&page.document, &url),
        snapshots(&Html::parse_document(html), &url),
    ) else {
        return json!("Incomplete");
    };
    Value::Array(before.iter().zip(after).enumerate().map(|(i,(old,new))|{
        let state=if old==&new{"Unchanged"} else if old.is_empty(){"Added"} else if new.is_empty(){"Removed"}else{"Modified"};
        let mut row=json!({"state":state,"duplicate":i<4 && (old.len()>1||new.len()>1),"before":preview(old,i==1||i>=4),"after":preview(&new,i==1||i>=4)});
        if i>=4 {
            let removed:Vec<_>=old.iter().filter(|v|new.binary_search(v).is_err()).take(3).cloned().collect();
            let added:Vec<_>=new.iter().filter(|v|old.binary_search(v).is_err()).take(3).cloned().collect();
            row["removed"]=preview(&removed,true)["examples"].take();
            row["added"]=preview(&added,true)["examples"].take();
        }
        row
    }).collect())
}

#[test]
fn same_document_only() {
    let mut page = Context::from_html(
        "https://a.com/",
        r#"<link rel="canonical" href="/"><title>A</title><a href="/old">x</a>"#,
    );
    page.rendered_html=Some(r#"<meta name="robots" content="noindex"><title>A</title><title>B</title><a href="/new">x</a>"#.into());
    let changes = compare(&page);
    assert_eq!(changes[0]["state"], "Added");
    assert_eq!(changes[1]["state"], "Removed");
    assert_eq!(changes[2]["duplicate"], true);
    assert_eq!(changes[4]["state"], "Modified");
    assert_eq!(changes[5]["state"], "Unchanged");
    page.render_diagnostics = Some(json!({"captureState":"timeout"}));
    assert_eq!(compare(&page), "Failed");
}
